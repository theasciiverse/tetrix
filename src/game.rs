//! A match of up to six players: routes specials and classic lines between
//! fields, averages levels, and decides who won.
//!
//! Each slot is either owned (simulated on this machine: you, or a bot on
//! the host) or a mirror of a player simulated elsewhere, updated from
//! `proto::Msg::State`. Everything an owned player does that others must
//! see goes to `outbox` as wire messages; `apply_remote` takes the other
//! direction. Offline, every slot is owned and the outbox is ignored.

use crate::bot::{Bot, BotSpecial};
use crate::engine::field::{HEIGHT, WIDTH};
use crate::engine::piece::PieceKind;
use crate::engine::duo::Pair;
use crate::engine::player::{Active, Event, Player};
use crate::engine::settings::{Mode, Settings};
use crate::engine::special::{self, Attack, Special};
use crate::proto::{Msg, PairWire, PieceWire, StateWire};
use rand::{rngs::SmallRng, Rng, SeedableRng};
use std::collections::VecDeque;

pub const MAX_PLAYERS: usize = 6;
/// How often an owned player's falling piece is re-sent while it moves.
const PIECE_SYNC_MS: i64 = 100;

/// Teams are numbered 1 to 4 and shown as letters; 0 is no team.
pub const TEAMS: u8 = 4;

pub fn team_letter(team: u8) -> char {
    (b'A' + team.saturating_sub(1)) as char
}

pub struct Slot {
    pub name: String,
    /// 0 plays alone, 1 to 4 are teams A to D.
    pub team: u8,
    pub player: Player,
    pub bot: Option<Bot>,
    pub owned: bool,
    sent_piece: (Option<Active>, Option<Pair>),
}

pub struct SlotSpec {
    pub name: String,
    pub team: u8,
    pub bot: Option<Bot>,
    pub owned: bool,
}

/// Something the renderer should know about.
#[derive(Clone, Debug)]
pub enum Notice {
    Player(usize, Event),
    Attack { from: usize, to: Option<usize>, attack: Attack },
    /// Sudden death has begun (`first`) or raised another line.
    SuddenDeath { first: bool },
}

pub struct Outcome {
    pub winner: Option<usize>,
    /// The winning team, 0 when a lone player won (or nobody did).
    pub team: u8,
    /// Slots in the order they were eliminated.
    pub eliminated: Vec<usize>,
}

pub struct Match {
    pub slots: Vec<Slot>,
    pub log: VecDeque<String>,
    pub notices: Vec<Notice>,
    pub outcome: Option<Outcome>,
    pub elapsed_ms: i64,
    /// Wire messages for the other machines (drained by the app).
    pub outbox: Vec<Msg>,
    /// Decides when the round is over (offline, or the host).
    authority: bool,
    settings: Settings,
    eliminated: Vec<usize>,
    sync_timer: i64,
    /// When the next sudden-death line rises, in match time.
    sudden_next: i64,
}

impl Match {
    pub fn new(settings: Settings, players: Vec<SlotSpec>, seed: u64, authority: bool) -> Self {
        let mut rng = SmallRng::seed_from_u64(seed);
        let piece_seed = rng.gen();
        let mut players: Vec<SlotSpec> = players.into_iter().take(MAX_PLAYERS).collect();
        // Teams only count when they leave at least two sides to play.
        if sides(players.iter().map(|p| p.team)) < 2 {
            for p in &mut players {
                p.team = 0;
            }
        }
        let sudden_next = settings.sudden_death_ms;
        let slots = players
            .into_iter()
            .map(|s| Slot {
                name: s.name,
                team: s.team.min(TEAMS),
                player: Player::new(settings.clone(), piece_seed, rng.gen()),
                bot: s.bot,
                owned: s.owned,
                sent_piece: (None, None),
            })
            .collect();
        Match {
            slots,
            log: VecDeque::new(),
            notices: Vec::new(),
            outcome: None,
            elapsed_ms: 0,
            outbox: Vec::new(),
            authority,
            settings,
            eliminated: Vec::new(),
            sync_timer: 0,
            sudden_next,
        }
    }

    fn say(&mut self, msg: String) {
        log::info!("match: {msg}");
        self.log.push_back(msg);
        while self.log.len() > 50 {
            self.log.pop_front();
        }
    }

    /// Whether two slots are on the same side (the same slot, or one team).
    pub fn allies(&self, a: usize, b: usize) -> bool {
        a == b || (self.slots[a].team != 0 && self.slots[a].team == self.slots[b].team)
    }

    /// What the winlist calls this slot's side: the team, or the player.
    pub fn side_name(&self, i: usize) -> String {
        match self.slots[i].team {
            0 => self.slots[i].name.clone(),
            t => format!("Team {}", team_letter(t)),
        }
    }

    pub fn alive(&self) -> impl Iterator<Item = usize> + '_ {
        self.slots.iter().enumerate().filter(|(_, s)| s.player.alive).map(|(i, _)| i)
    }

    pub fn tick(&mut self, dt_ms: i64) {
        if self.outcome.is_some() {
            return;
        }
        self.elapsed_ms += dt_ms;

        if self.settings.average_levels {
            let alive: Vec<u32> = self.slots.iter().filter(|s| s.player.alive).map(|s| s.player.level).collect();
            if !alive.is_empty() {
                let avg = alive.iter().sum::<u32>() / alive.len() as u32;
                for s in &mut self.slots {
                    s.player.speed_level = avg;
                }
            }
        }

        self.sudden_death();

        for i in 0..self.slots.len() {
            if !self.slots[i].owned {
                continue;
            }
            self.slots[i].player.tick(dt_ms);
            if let Some(mut bot) = self.slots[i].bot.take() {
                let action = bot.update(dt_ms, i, &mut self.slots);
                self.slots[i].bot = Some(bot);
                match action {
                    Some(BotSpecial::Use(to)) => self.use_special(i, to),
                    Some(BotSpecial::Discard) => {
                        self.slots[i].player.discard_special();
                    }
                    None => {}
                }
            }
        }
        self.route_events();

        self.sync_timer -= dt_ms;
        if self.sync_timer <= 0 {
            self.sync_timer = PIECE_SYNC_MS;
            for i in 0..self.slots.len() {
                let s = &self.slots[i];
                if s.owned && s.player.alive && (s.player.piece, s.player.pair) != s.sent_piece {
                    self.send_state(i);
                }
            }
        }
    }

    /// Milliseconds until sudden death, `Some(0)` once it is on, `None` when
    /// it is off for this match.
    pub fn sudden_death_in(&self) -> Option<i64> {
        (self.settings.sudden_death_ms > 0 && self.slots.len() > 1)
            .then(|| (self.settings.sudden_death_ms - self.elapsed_ms).max(0))
    }

    /// Past the sudden-death time, every field gets a junk line at each
    /// interval. Each machine raises lines in the fields it owns by its own
    /// clock, the way classic lines are applied by the target's owner.
    fn sudden_death(&mut self) {
        if self.sudden_death_in().is_none() || self.elapsed_ms < self.sudden_next {
            return;
        }
        let first = self.sudden_next == self.settings.sudden_death_ms;
        self.sudden_next += self.settings.sudden_death_every_ms.max(1000);
        if first {
            self.say("Sudden death! A line rises every few seconds".into());
        }
        self.notices.push(Notice::SuddenDeath { first });
        for s in self.slots.iter_mut().filter(|s| s.owned && s.player.alive) {
            s.player.sudden_line();
        }
    }

    /// Every field as it stands, for someone who starts watching mid-round.
    pub fn snapshot(&self) -> Vec<Msg> {
        (0..self.slots.len()).map(|i| self.state_msg(i)).collect()
    }

    fn state_msg(&self, i: usize) -> Msg {
        let p = &self.slots[i].player;
        Msg::State(StateWire {
            slot: i as u8,
            field: p.field.rows().iter().flatten().copied().collect(),
            piece: p.piece.map(|a| PieceWire { kind: a.kind.index() as u8, rot: a.rot as u8, x: a.x as i8, y: a.y as i8 }),
            pair: p.pair.map(|q| PairWire { a: q.a, b: q.b, rot: q.rot, x: q.x as i8, y: q.y as i8 }),
            level: p.level as u16,
            lines: p.lines as u16,
            alive: p.alive,
        })
    }

    fn send_state(&mut self, i: usize) {
        self.slots[i].sent_piece = (self.slots[i].player.piece, self.slots[i].player.pair);
        let m = self.state_msg(i);
        self.outbox.push(m);
    }

    /// Fire the front special of `from`'s inventory at `to`.
    pub fn use_special(&mut self, from: usize, to: usize) {
        if self.outcome.is_some() || to >= self.slots.len() || !self.slots[from].owned {
            return;
        }
        if !self.slots[from].player.alive || !self.slots[to].player.alive {
            return;
        }
        let Some(sp) = self.slots[from].player.inventory.pop_front() else { return };
        self.outbox.push(Msg::Special { from: from as u8, to: to as u8, special: sp.index() as u8 });
        self.special_landed(from, to, sp);
        self.route_events();
    }

    /// Log a special and apply whatever part of it lands on players this
    /// machine owns.
    fn special_landed(&mut self, from: usize, to: usize, sp: Special) {
        let (fname, tname) = (self.slots[from].name.clone(), self.slots[to].name.clone());
        if from == to {
            self.say(format!("{fname} used {} on self", sp.name()));
        } else {
            self.say(format!("{fname} used {} on {tname}", sp.name()));
        }
        self.notices.push(Notice::Attack { from, to: Some(to), attack: Attack::Special(sp) });

        if sp == Special::Switch {
            if from == to {
                return;
            }
            // Each owner takes the other's field as last seen here; that is
            // exactly how TetriNET clients resolved a switch.
            let (from_field, to_field) = (self.slots[from].player.field.clone(), self.slots[to].player.field.clone());
            for (i, field) in [(from, to_field), (to, from_field)] {
                let s = &mut self.slots[i];
                if s.owned && s.player.alive {
                    s.player.field = field;
                    special::lower_after_switch(&mut s.player.field);
                    s.player.after_field_change();
                }
            }
        } else if self.slots[to].owned {
            self.slots[to].player.receive(Attack::Special(sp));
        }
    }

    fn lines_landed(&mut self, from: usize, n: u8) {
        let name = self.slots[from].name.clone();
        let s = if n == 1 { "" } else { "s" };
        let to = if self.slots[from].team != 0 { "the other side" } else { "all" };
        self.say(match self.settings.mode {
            Mode::Tetrix => format!("{name} adds {n} line{s} to {to}"),
            Mode::Bugfix => format!("{name} sends {n} junk half{} to {to}", if n == 1 { "" } else { "ves" }),
            Mode::Gloop => format!("{name} sends {n} gunk to {to}"),
        });
        self.notices.push(Notice::Attack { from, to: None, attack: Attack::ClassicLines(n) });
        for j in 0..self.slots.len() {
            if !self.allies(from, j) && self.slots[j].owned {
                self.slots[j].player.receive(Attack::ClassicLines(n));
            }
        }
    }

    fn player_out(&mut self, i: usize) {
        if self.eliminated.contains(&i) {
            return;
        }
        let name = self.slots[i].name.clone();
        self.say(format!("{name} is out"));
        self.eliminated.push(i);
    }

    fn route_events(&mut self) {
        loop {
            let mut pending = Vec::new();
            for (i, s) in self.slots.iter_mut().enumerate() {
                pending.extend(s.player.events.drain(..).map(|e| (i, e)));
            }
            if pending.is_empty() {
                break;
            }
            for (i, e) in pending {
                match &e {
                    Event::SendLines(n) => {
                        self.outbox.push(Msg::Lines { from: i as u8, n: *n });
                        self.lines_landed(i, *n);
                    }
                    Event::FieldChanged => self.send_state(i),
                    Event::Lost => {
                        self.send_state(i);
                        self.outbox.push(Msg::Lost { slot: i as u8 });
                        self.player_out(i);
                    }
                    Event::StageClear(stage) => {
                        if self.slots.len() > 1 {
                            self.outbox.push(Msg::Cleared { slot: i as u8 });
                            self.cleared(i);
                        } else {
                            self.say(format!("Stage {stage} fixed!"));
                        }
                    }
                    Event::Popped { chain, .. } if *chain >= 2 => {
                        let name = self.slots[i].name.clone();
                        self.say(format!("{name}: {chain} chain!"));
                    }
                    _ => {}
                }
                self.notices.push(Notice::Player(i, e));
            }
        }
        self.check_over();
    }

    /// Apply a gameplay message that came from another machine.
    pub fn apply_remote(&mut self, msg: &Msg) {
        let n = self.slots.len();
        match msg {
            Msg::State(s) => {
                let i = s.slot as usize;
                if i >= n || self.slots[i].owned || s.field.len() != WIDTH * HEIGHT {
                    return;
                }
                let p = &mut self.slots[i].player;
                for (k, &c) in s.field.iter().enumerate() {
                    p.field.set(k % WIDTH, k / WIDTH, c);
                }
                p.pair = s.pair.as_ref().map(|w| Pair { a: w.a, b: w.b, rot: w.rot % 4, x: w.x as i32, y: w.y as i32 });
                p.piece = s.piece.as_ref().and_then(|w| {
                    PieceKind::ALL.get(w.kind as usize).map(|&kind| Active {
                        kind,
                        rot: w.rot as usize % 4,
                        x: w.x as i32,
                        y: w.y as i32,
                    })
                });
                p.level = s.level as u32;
                p.lines = s.lines as u32;
                let died = p.alive && !s.alive;
                p.alive = s.alive;
                // The final State can arrive before its Lost: count the
                // player out here so the elimination order stays right.
                if died {
                    self.player_out(i);
                }
            }
            Msg::Special { from, to, special } => {
                let (f, t) = (*from as usize, *to as usize);
                let Some(&sp) = Special::ALL.get(*special as usize) else { return };
                if f < n && t < n && !self.slots[f].owned && self.outcome.is_none() {
                    self.special_landed(f, t, sp);
                }
            }
            Msg::Lines { from, n: lines } => {
                let f = *from as usize;
                if f < n && !self.slots[f].owned && self.outcome.is_none() {
                    self.lines_landed(f, *lines);
                }
            }
            Msg::Cleared { slot } => {
                let i = *slot as usize;
                if i < n && !self.slots[i].owned {
                    self.cleared(i);
                }
            }
            Msg::Lost { slot } => {
                let i = *slot as usize;
                if i < n && !self.slots[i].owned {
                    self.slots[i].player.alive = false;
                    self.slots[i].player.piece = None;
                    self.player_out(i);
                }
            }
            Msg::Over { winner, team, eliminated } => {
                if !self.authority {
                    let winner = winner.map(|w| w as usize).filter(|&w| w < n);
                    if let Some(w) = winner {
                        let name = if *team != 0 { self.side_name(w) } else { self.slots[w].name.clone() };
                        self.say(format!("{name} wins!"));
                    }
                    self.outcome = Some(Outcome {
                        winner,
                        team: *team,
                        eliminated: eliminated.iter().map(|&e| e as usize).collect(),
                    });
                }
            }
            _ => {}
        }
        self.route_events();
    }

    /// Bugfix: a player fixed every bug, so their side wins (the host or
    /// offline decides; everyone else hears it in `Over`).
    fn cleared(&mut self, i: usize) {
        if self.outcome.is_some() {
            return;
        }
        let name = self.slots[i].name.clone();
        self.say(format!("{name} fixed every bug!"));
        if !self.authority {
            return;
        }
        let team = self.slots[i].team;
        self.say(format!("{} wins!", self.side_name(i)));
        self.outbox.push(Msg::Over {
            winner: Some(i as u8),
            team,
            eliminated: self.eliminated.iter().map(|&e| e as u8).collect(),
        });
        self.outcome = Some(Outcome { winner: Some(i), team, eliminated: self.eliminated.clone() });
    }

    /// A remote player disconnected mid-round (host only): they're out.
    pub fn drop_player(&mut self, i: usize) {
        if i < self.slots.len() && self.slots[i].player.alive {
            self.slots[i].player.alive = false;
            self.slots[i].player.piece = None;
            self.outbox.push(Msg::Lost { slot: i as u8 });
            self.player_out(i);
            self.check_over();
        }
    }

    fn check_over(&mut self) {
        if self.outcome.is_some() || !self.authority {
            return;
        }
        let alive: Vec<usize> = self.alive().collect();
        let multi = self.slots.len() > 1;
        // Over when one side is left: a lone player, or a team with any
        // number of its players still standing.
        let left = sides(alive.iter().map(|&i| self.slots[i].team));
        if (multi && left <= 1) || alive.is_empty() {
            let winner = if multi { alive.first().copied() } else { None };
            let team = winner.map_or(0, |w| self.slots[w].team);
            if let Some(w) = winner {
                let name = self.side_name(w);
                self.say(format!("{name} wins!"));
            }
            self.outbox.push(Msg::Over {
                winner: winner.map(|w| w as u8),
                team,
                eliminated: self.eliminated.iter().map(|&e| e as u8).collect(),
            });
            self.outcome = Some(Outcome { winner, team, eliminated: self.eliminated.clone() });
        }
    }
}

/// How many sides these teams make: every 0 is a side of its own, and each
/// team number is one side.
fn sides(teams: impl IntoIterator<Item = u8>) -> usize {
    let mut seen = Vec::new();
    let mut alone = 0;
    for t in teams {
        if t == 0 {
            alone += 1;
        } else if !seen.contains(&t) {
            seen.push(t);
        }
    }
    alone + seen.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bot::Skill;
    use crate::engine::player::Event;

    fn bots(n: usize, seed: u64, owned: impl Fn(usize) -> bool) -> Vec<SlotSpec> {
        (0..n)
            .map(|i| SlotSpec {
                name: format!("b{i}"),
                team: 0,
                bot: owned(i).then(|| Bot::new(Skill::for_level((i % 4) as u8), seed * 10 + i as u64)),
                owned: owned(i),
            })
            .collect()
    }

    fn chaotic() -> Settings {
        let mut s = Settings::default();
        // Every special equally likely, so switch/nuke/gravity get exercised.
        s.special_freq = [12, 11, 11, 11, 11, 11, 11, 11, 11];
        s
    }

    /// Six bots play whole matches headlessly: exercises every special,
    /// switch, classic lines and elimination, and checks a winner emerges.
    #[test]
    fn bot_matches_finish() {
        for seed in 0..6u64 {
            let mut m = Match::new(chaotic(), bots(6, seed, |_| true), seed, true);
            let mut used = std::collections::HashSet::new();
            let mut t = 0;
            while m.outcome.is_none() && t < 30 * 60 * 1000 {
                m.tick(16);
                for n in m.notices.drain(..) {
                    if let Notice::Attack { attack: Attack::Special(s), .. } = n {
                        used.insert(s);
                    }
                }
                m.outbox.clear();
                t += 16;
            }
            let o = m.outcome.as_ref().unwrap_or_else(|| panic!("seed {seed}: no winner after 30 simulated minutes"));
            assert!(o.winner.is_some());
            assert_eq!(o.eliminated.len(), 5);
            assert!(used.len() >= 5, "seed {seed}: only {used:?} were used");
        }
    }

    /// Three teams of two: the round ends when only one team has anyone
    /// standing, classic lines never hit a teammate, and the outcome names
    /// the team.
    #[test]
    fn team_matches_finish() {
        for seed in 0..4u64 {
            let mut specs = bots(6, seed, |_| true);
            for (i, s) in specs.iter_mut().enumerate() {
                s.team = i as u8 / 2 + 1;
            }
            let mut m = Match::new(chaotic(), specs, seed, true);
            let mut t = 0;
            while m.outcome.is_none() && t < 30 * 60 * 1000 {
                m.tick(16);
                for n in m.notices.drain(..) {
                    if let Notice::Attack { from, to: None, .. } = n {
                        assert!(from < 6);
                    }
                }
                m.outbox.clear();
                t += 16;
            }
            let o = m.outcome.as_ref().unwrap_or_else(|| panic!("seed {seed}: no winner"));
            let w = o.winner.expect("a winner");
            assert_eq!(o.team, m.slots[w].team);
            assert_ne!(o.team, 0);
            for i in m.alive() {
                assert_eq!(m.slots[i].team, o.team, "seed {seed}: someone else is still standing");
            }
        }
    }

    /// Classic lines from a team player land on the other side only.
    #[test]
    fn classic_lines_spare_teammates() {
        let mut specs = bots(3, 1, |_| true);
        specs[0].team = 1;
        specs[1].team = 1;
        specs[2].team = 2;
        let mut m = Match::new(Settings::default(), specs, 1, true);
        m.lines_landed(0, 2);
        assert_eq!(m.slots[1].player.field.stack_height(), 0);
        assert_eq!(m.slots[2].player.field.stack_height(), 2);
    }

        /// Sudden death raises a line in every field at the set times, and
    /// only in multi-player rounds.
    #[test]
    fn sudden_death_raises_lines() {
        let mut s = Settings::default();
        s.sudden_death_ms = 2000;
        s.sudden_death_every_ms = 1000;
        let specs = (0..2).map(|i| SlotSpec { name: format!("p{i}"), team: 0, bot: None, owned: true }).collect();
        let mut m = Match::new(s.clone(), specs, 3, true);
        let mut firsts = 0;
        let mut lines = 0;
        for _ in 0..(4500 / 16) {
            m.tick(16);
            for n in m.notices.drain(..) {
                if let Notice::SuddenDeath { first } = n {
                    lines += 1;
                    firsts += first as i32;
                }
            }
        }
        assert_eq!((firsts, lines), (1, 3), "lines at 2 s, 3 s and 4 s");
        assert_eq!(m.sudden_death_in(), Some(0));
        let alone = Match::new(s, vec![SlotSpec { name: "me".into(), team: 0, bot: None, owned: true }], 3, true);
        assert_eq!(alone.sudden_death_in(), None);
    }

    /// Bots play whole Bugfix and Gloop matches: a round always ends with
    /// a winner, by fixing every bug or by being the last one standing,
    /// and junk crosses between fields.
    #[test]
    fn pair_mode_matches_finish() {
        for mode in [Mode::Bugfix, Mode::Gloop] {
            for seed in 0..3u64 {
                let mut st = Settings::default();
                st.mode = mode;
                let mut m = Match::new(st, bots(4, seed, |_| true), seed, true);
                let (mut t, mut junk, mut best_chain, mut cleared) = (0, 0u32, 0u32, false);
                while m.outcome.is_none() && t < 40 * 60 * 1000 {
                    m.tick(16);
                    for n in m.notices.drain(..) {
                        match n {
                            Notice::Attack { attack: Attack::ClassicLines(k), .. } => junk += k as u32,
                            Notice::Player(_, Event::Popped { chain, .. }) => best_chain = best_chain.max(chain),
                            Notice::Player(_, Event::StageClear(_)) => cleared = true,
                            _ => {}
                        }
                    }
                    m.outbox.clear();
                    t += 16;
                }
                let o = m.outcome.as_ref().unwrap_or_else(|| panic!("{mode:?} seed {seed}: no winner"));
                assert!(o.winner.is_some(), "{mode:?} seed {seed}");
                eprintln!("{mode:?} seed {seed}: {} s, junk {junk}, best chain {best_chain}, cleared {cleared}", t / 1000);
                assert!(junk > 0 || cleared, "{mode:?} seed {seed}: nobody sent anything");
            }
        }
    }

    /// A Gloop and a Bugfix match split across two machines stay cell for
    /// cell in step, falling pairs included.
    #[test]
    fn pair_modes_stay_in_sync() {
        for mode in [Mode::Bugfix, Mode::Gloop] {
            let mut st = Settings::default();
            st.mode = mode;
            let owners = [0usize, 0, 1, 1];
            let mut machines: Vec<Match> =
                (0..2).map(|k| Match::new(st.clone(), bots(4, 9, |i| owners[i] == k), 9, k == 0)).collect();
            let mut t = 0;
            while machines.iter().any(|m| m.outcome.is_none()) && t < 40 * 60 * 1000 {
                for m in machines.iter_mut() {
                    m.tick(16);
                    m.notices.clear();
                }
                for src in 0..2 {
                    let out: Vec<Msg> = machines[src].outbox.drain(..).collect();
                    for msg in out {
                        machines[1 - src].apply_remote(&msg);
                    }
                }
                t += 16;
            }
            let w: Vec<_> = machines.iter().map(|m| m.outcome.as_ref().expect("both see the end").winner).collect();
            assert_eq!(w[0], w[1], "{mode:?}");
            for i in 0..4 {
                assert_eq!(machines[0].slots[i].player.field, machines[1].slots[i].player.field, "{mode:?} slot {i}");
            }
        }
    }

    /// Someone who starts watching mid-round gets every field from the
    /// snapshot, then stays in step with the host's traffic to the end.
    #[test]
    fn late_watcher_stays_in_step() {
        let mut host = Match::new(chaotic(), bots(4, 5, |_| true), 5, true);
        for _ in 0..(20_000 / 16) {
            host.tick(16);
            host.notices.clear();
            host.outbox.clear();
        }
        let specs = (0..4).map(|i| SlotSpec { name: format!("b{i}"), team: 0, bot: None, owned: false }).collect();
        let mut watcher = Match::new(Settings::default(), specs, 0, false);
        for m in host.snapshot() {
            watcher.apply_remote(&m);
        }
        for i in 0..4 {
            assert_eq!(watcher.slots[i].player.field, host.slots[i].player.field, "slot {i} after the snapshot");
        }
        let mut t = 0;
        while host.outcome.is_none() && t < 30 * 60 * 1000 {
            host.tick(16);
            host.notices.clear();
            for m in host.outbox.drain(..) {
                watcher.apply_remote(&m);
            }
            watcher.notices.clear();
            t += 16;
        }
        assert_eq!(watcher.outcome.as_ref().map(|o| o.winner), host.outcome.as_ref().map(|o| o.winner));
        for i in 0..4 {
            assert_eq!(watcher.slots[i].player.field, host.slots[i].player.field, "slot {i} at the end");
        }
    }

    /// Everyone on one team is no teams at all.
    #[test]
    fn one_team_is_no_teams() {
        let mut specs = bots(3, 1, |_| true);
        for s in &mut specs {
            s.team = 2;
        }
        let m = Match::new(Settings::default(), specs, 1, true);
        assert!(m.slots.iter().all(|s| s.team == 0));
    }

    /// The same match split across three "machines" (a host owning slots
    /// 0-1 and two joiners owning 2-3 and 4-5), wired together through a
    /// host relay exactly like the real network: every machine must agree
    /// on every field and on the winner.
    #[test]
    fn split_match_stays_in_sync() {
        for seed in 0..4u64 {
            let owners = [0usize, 0, 1, 1, 2, 2];
            let mut machines: Vec<Match> = (0..3)
                .map(|m| Match::new(chaotic(), bots(6, seed, |i| owners[i] == m), seed, m == 0))
                .collect();
            let mut t = 0;
            while machines.iter().any(|m| m.outcome.is_none()) && t < 30 * 60 * 1000 {
                for m in machines.iter_mut() {
                    m.tick(16);
                    m.notices.clear();
                }
                // Joiners -> host -> everyone else; host -> everyone.
                for _ in 0..3 {
                    for src in 0..3 {
                        let out: Vec<Msg> = machines[src].outbox.drain(..).collect();
                        for msg in out {
                            for dst in 0..3 {
                                if dst != src {
                                    machines[dst].apply_remote(&msg);
                                }
                            }
                        }
                    }
                }
                t += 16;
            }
            let winners: Vec<Option<usize>> =
                machines.iter().map(|m| m.outcome.as_ref().expect("every machine sees the end").winner).collect();
            assert!(winners[0].is_some(), "seed {seed}");
            assert!(winners.iter().all(|w| *w == winners[0]), "seed {seed}: {winners:?}");
            for i in 0..6 {
                let f = &machines[owners[i]].slots[i].player.field;
                for m in &machines {
                    assert_eq!(&m.slots[i].player.field, f, "seed {seed}: slot {i} field diverged");
                }
            }
        }
    }
}
