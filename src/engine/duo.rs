//! The two modes played with falling pairs instead of tetrominoes.
//!
//! **Bugfix** (8x16): capsules of two halves, each red, yellow or blue,
//! fall onto a board of bugs. Four or more of one colour in a row or column
//! (bugs and halves alike) clear; halves left without support fall, which
//! can clear again. Fix every bug to clear the stage; in a match the first
//! to do it wins. Two or more lines cleared in one turn send junk halves.
//!
//! **Gloop** (6x12): pairs of blobs in four colours. Once a pair lands, its
//! blobs fall on their own; four or more of a colour touching pop, the
//! blobs above fall, and every pop after the first is a chain step. Chains
//! bury everyone else in gunk, which only goes when blobs pop next to it,
//! and your own chains cancel gunk that is still on its way to you.
//!
//! Both run on the same Player as Tetrix (tick, shift, rotate, drop, events)
//! so the match, network, bots and effects need no mode of their own.
//!
//! Cell encoding, 0 empty in both:
//! - Bugfix: a bug is `BUG | colour`; a capsule half is
//!   `HALF | link << 2 | colour`, where `link` points at its other half.
//! - Gloop: a blob is its colour, 1 to 4; gunk is `GUNK`.

use super::field::{Field, EMPTY};
use super::player::{Event, Player};
use super::settings::Mode;
use rand::{rngs::SmallRng, Rng, SeedableRng};

pub const BUG: u8 = 0x10;
pub const HALF: u8 = 0x40;
pub const GUNK: u8 = 9;
pub const BUG_COLOURS: u8 = 3;
pub const BLOB_COLOURS: u8 = 4;

/// Where a capsule half's other half is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    None = 0,
    Left = 1,
    Right = 2,
    Up = 3,
    Down = 4,
}

impl Link {
    fn from_bits(b: u8) -> Link {
        match b {
            1 => Link::Left,
            2 => Link::Right,
            3 => Link::Up,
            4 => Link::Down,
            _ => Link::None,
        }
    }

    fn offset(self) -> (i32, i32) {
        match self {
            Link::None => (0, 0),
            Link::Left => (-1, 0),
            Link::Right => (1, 0),
            Link::Up => (0, -1),
            Link::Down => (0, 1),
        }
    }
}

pub fn half(colour: u8, link: Link) -> u8 {
    HALF | (link as u8) << 2 | colour
}

pub fn is_bug(c: u8) -> bool {
    c & 0xF0 == BUG
}

pub fn is_half(c: u8) -> bool {
    c & 0xE0 == HALF
}

pub fn link_of(c: u8) -> Link {
    if is_half(c) {
        Link::from_bits((c >> 2) & 7)
    } else {
        Link::None
    }
}

/// The colour a cell matches on (1 and up), 0 for empty cells and gunk.
pub fn colour(mode: Mode, c: u8) -> u8 {
    match mode {
        Mode::Bugfix if is_bug(c) || is_half(c) => c & 3,
        Mode::Gloop if (1..=BLOB_COLOURS).contains(&c) => c,
        _ => 0,
    }
}

/// A falling pair: `a` and `b` are colours. In Bugfix, `rot` turns the
/// capsule about its bottom-left cell; in Gloop, `b` circles `a`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub a: u8,
    pub b: u8,
    pub rot: u8,
    pub x: i32,
    pub y: i32,
}

impl Pair {
    /// Both cells as (x, y, cell value).
    pub fn cells(&self, mode: Mode) -> [(i32, i32, u8); 2] {
        let (x, y) = (self.x, self.y);
        match mode {
            Mode::Bugfix => match self.rot % 4 {
                0 => [(x, y, half(self.a, Link::Right)), (x + 1, y, half(self.b, Link::Left))],
                1 => [(x, y, half(self.a, Link::Up)), (x, y - 1, half(self.b, Link::Down))],
                2 => [(x, y, half(self.b, Link::Right)), (x + 1, y, half(self.a, Link::Left))],
                _ => [(x, y, half(self.b, Link::Up)), (x, y - 1, half(self.a, Link::Down))],
            },
            _ => {
                let (dx, dy) = [(0, -1), (1, 0), (0, 1), (-1, 0)][(self.rot % 4) as usize];
                [(x, y, self.a), (x + dx, y + dy, self.b)]
            }
        }
    }

    pub fn fits(&self, field: &Field, mode: Mode) -> bool {
        self.cells(mode).iter().all(|&(x, y, _)| {
            x >= 0 && (x as usize) < field.width() && y < field.height() as i32 && (y < 0 || field.get(x as usize, y as usize) == EMPTY)
        })
    }

    /// The pair moved straight down as far as it goes.
    pub fn dropped(&self, field: &Field, mode: Mode) -> Pair {
        let mut p = *self;
        while (Pair { y: p.y + 1, ..p }).fits(field, mode) {
            p.y += 1;
        }
        p
    }
}

/// Spawn position of a new pair.
fn spawn_at(mode: Mode) -> (i32, i32) {
    match mode {
        Mode::Bugfix => (3, 0),
        _ => (2, 0),
    }
}

/// Gloop's "X": you lose when this cell is filled once everything settles.
pub const GLOOP_DEATH: (usize, usize) = (2, 0);

/// What one settling of the board did.
#[derive(Clone, Debug, Default)]
pub struct Pop {
    pub cells: Vec<(i32, i32, u8)>,
    /// Bugfix: lines of four or more. Gloop: groups of four or more.
    pub groups: u32,
    pub bugs: u32,
    /// Gloop's attack points for this step (before the chain's power).
    pub sizes: Vec<usize>,
    pub colours: u32,
}

/// Find and remove everything that clears right now.
pub fn pop(field: &mut Field, mode: Mode) -> Pop {
    match mode {
        Mode::Bugfix => pop_lines(field),
        _ => pop_groups(field),
    }
}

/// Bugfix: runs of four or more of one colour, across and down.
fn pop_lines(field: &mut Field) -> Pop {
    let (w, h) = (field.width(), field.height());
    let col = |f: &Field, x: usize, y: usize| colour(Mode::Bugfix, f.get(x, y));
    let mut hit = vec![false; w * h];
    let mut out = Pop::default();
    let mut colours = 0u8;
    for (dx, dy) in [(1usize, 0usize), (0, 1)] {
        for y in 0..h {
            for x in 0..w {
                let c = col(field, x, y);
                if c == 0 {
                    continue;
                }
                // Only start a run at its first cell.
                if x >= dx && y >= dy && col(field, x - dx, y - dy) == c {
                    continue;
                }
                let mut n = 0;
                while x + n * dx < w && y + n * dy < h && col(field, x + n * dx, y + n * dy) == c {
                    n += 1;
                }
                if n >= 4 {
                    out.groups += 1;
                    out.sizes.push(n);
                    colours |= 1 << c;
                    for k in 0..n {
                        hit[(y + k * dy) * w + x + k * dx] = true;
                    }
                }
            }
        }
    }
    out.colours = colours.count_ones();
    // A half losing its other half becomes a single half.
    for y in 0..h {
        for x in 0..w {
            if !hit[y * w + x] {
                continue;
            }
            let c = field.get(x, y);
            let (ox, oy) = link_of(c).offset();
            let (px, py) = (x as i32 + ox, y as i32 + oy);
            if link_of(c) != Link::None && field.inside(px, py) && !hit[py as usize * w + px as usize] {
                let p = field.get(px as usize, py as usize);
                field.set(px as usize, py as usize, half(p & 3, Link::None));
            }
        }
    }
    for y in 0..h {
        for x in 0..w {
            if hit[y * w + x] {
                let c = field.get(x, y);
                out.bugs += is_bug(c) as u32;
                out.cells.push((x as i32, y as i32, c));
                field.set(x, y, EMPTY);
            }
        }
    }
    out
}

/// Gloop: groups of four or more touching blobs of a colour, and the gunk
/// next to them.
fn pop_groups(field: &mut Field) -> Pop {
    let (w, h) = (field.width(), field.height());
    let mut seen = vec![false; w * h];
    let mut hit = vec![false; w * h];
    let mut out = Pop::default();
    let mut colours = 0u8;
    for y0 in 0..h {
        for x0 in 0..w {
            let c = colour(Mode::Gloop, field.get(x0, y0));
            if c == 0 || seen[y0 * w + x0] {
                continue;
            }
            let mut group = vec![(x0, y0)];
            seen[y0 * w + x0] = true;
            let mut k = 0;
            while k < group.len() {
                let (x, y) = group[k];
                k += 1;
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if field.inside(nx, ny) {
                        let (nx, ny) = (nx as usize, ny as usize);
                        if !seen[ny * w + nx] && colour(Mode::Gloop, field.get(nx, ny)) == c {
                            seen[ny * w + nx] = true;
                            group.push((nx, ny));
                        }
                    }
                }
            }
            if group.len() >= 4 {
                out.groups += 1;
                out.sizes.push(group.len());
                colours |= 1 << c;
                for (x, y) in group {
                    hit[y * w + x] = true;
                }
            }
        }
    }
    out.colours = colours.count_ones();
    let mut gunk = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if hit[y * w + x] {
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if field.inside(nx, ny) && field.get(nx as usize, ny as usize) == GUNK {
                        gunk.push((nx as usize, ny as usize));
                    }
                }
            }
        }
    }
    for (x, y) in gunk {
        hit[y * w + x] = true;
    }
    for y in 0..h {
        for x in 0..w {
            if hit[y * w + x] {
                out.cells.push((x as i32, y as i32, field.get(x, y)));
                field.set(x, y, EMPTY);
            }
        }
    }
    out
}

/// Let everything loose fall as far as it goes. Returns whether anything moved.
pub fn settle(field: &mut Field, mode: Mode) -> bool {
    let (w, h) = (field.width(), field.height());
    let mut moved = false;
    match mode {
        Mode::Bugfix => loop {
            let mut any = false;
            for y in (0..h - 1).rev() {
                for x in 0..w {
                    let c = field.get(x, y);
                    if !is_half(c) {
                        continue;
                    }
                    let free = |f: &Field, x: usize, y: usize| f.get(x, y + 1) == EMPTY;
                    match link_of(c) {
                        Link::None | Link::Up if free(field, x, y) => {
                            // A single half, or the bottom of an upright capsule.
                            field.set(x, y + 1, c);
                            field.set(x, y, EMPTY);
                            if link_of(c) == Link::Up && y > 0 {
                                let top = field.get(x, y - 1);
                                field.set(x, y, top);
                                field.set(x, y - 1, EMPTY);
                            }
                            any = true;
                        }
                        Link::Right if x + 1 < w && free(field, x, y) && free(field, x + 1, y) => {
                            let other = field.get(x + 1, y);
                            field.set(x, y + 1, c);
                            field.set(x + 1, y + 1, other);
                            field.set(x, y, EMPTY);
                            field.set(x + 1, y, EMPTY);
                            any = true;
                        }
                        _ => {}
                    }
                }
            }
            if !any {
                break moved;
            }
            moved = true;
        },
        _ => {
            for x in 0..w {
                let mut write = h;
                for y in (0..h).rev() {
                    let c = field.get(x, y);
                    if c != EMPTY {
                        write -= 1;
                        if write != y {
                            field.set(x, write, c);
                            field.set(x, y, EMPTY);
                            moved = true;
                        }
                    }
                }
            }
            moved
        }
    }
}

/// Gloop's attack for one chain step: the chain's power plus bonuses for
/// colours and big groups, times ten per blob popped.
pub fn gloop_points(step: &Pop, chain: u32) -> u32 {
    const CHAIN: [u32; 12] = [0, 8, 16, 32, 64, 96, 128, 160, 192, 224, 256, 288];
    const COLOURS: [u32; 5] = [0, 0, 3, 6, 12];
    let chain_power = CHAIN[(chain.saturating_sub(1) as usize).min(CHAIN.len() - 1)];
    let colour_bonus = COLOURS[(step.colours as usize).min(4)];
    let group_bonus: u32 = step.sizes.iter().map(|&n| [0, 0, 0, 0, 0, 2, 3, 4, 5, 6, 7][n.min(10)] + if n >= 11 { 3 } else { 0 }).sum();
    let blobs: usize = step.sizes.iter().sum();
    10 * blobs as u32 * (chain_power + colour_bonus + group_bonus).max(1)
}

/// Gunk points per gunk blob sent.
pub const GUNK_POINTS: u32 = 70;

/// Count the bugs left.
pub fn bugs_left(field: &Field) -> u32 {
    let mut n = 0;
    for y in 0..field.height() {
        for x in 0..field.width() {
            n += is_bug(field.get(x, y)) as u32;
        }
    }
    n
}

/// A Bugfix stage: bugs in the lower part of the board, never three of a
/// colour in a line, the same for every player who shares `seed`.
pub fn bug_board(seed: u64, stage: u32) -> Field {
    let (w, h) = Mode::Bugfix.size();
    let mut f = Field::sized(w, h);
    let mut rng = SmallRng::seed_from_u64(seed ^ (stage as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let count = 4 * (stage.min(20) + 1) as usize;
    let rows = 10 + (stage.saturating_sub(13) / 2).min(3) as usize;
    let top = h - rows;
    let runs = |f: &Field, x: usize, y: usize, c: u8| {
        // Would `c` at (x, y) make three in a line?
        let same = |dx: i32, dy: i32| {
            let mut n = 0;
            let (mut cx, mut cy) = (x as i32 + dx, y as i32 + dy);
            while f.inside(cx, cy) && colour(Mode::Bugfix, f.get(cx as usize, cy as usize)) == c {
                n += 1;
                cx += dx;
                cy += dy;
            }
            n
        };
        same(-1, 0) + same(1, 0) >= 2 || same(0, -1) + same(0, 1) >= 2
    };
    let mut placed = 0;
    let mut tries = 0;
    while placed < count && tries < 10_000 {
        tries += 1;
        let (x, y) = (rng.gen_range(0..w), rng.gen_range(top..h));
        if f.get(x, y) != EMPTY {
            continue;
        }
        let first = (placed % BUG_COLOURS as usize) as u8 + 1;
        let pick = (0..BUG_COLOURS).map(|k| (first - 1 + k) % BUG_COLOURS + 1).find(|&c| !runs(&f, x, y, c));
        if let Some(c) = pick {
            f.set(x, y, BUG | c);
            placed += 1;
        }
    }
    f
}

/// The result of placing a pair and letting the board settle: used by the
/// bots to judge moves without touching the real board.
pub struct Outcome {
    pub field: Field,
    pub chain: u32,
    pub popped: u32,
    pub bugs: u32,
    pub lines: u32,
}

pub fn simulate(field: &Field, mode: Mode, pair: Pair) -> Outcome {
    let mut f = field.clone();
    place(&mut f, mode, &pair);
    if mode == Mode::Gloop {
        settle(&mut f, mode);
    }
    let mut out = Outcome { field: Field::default(), chain: 0, popped: 0, bugs: 0, lines: 0 };
    loop {
        let p = pop(&mut f, mode);
        if p.cells.is_empty() {
            break;
        }
        out.chain += 1;
        out.popped += p.cells.len() as u32;
        out.bugs += p.bugs;
        out.lines += p.groups;
        settle(&mut f, mode);
    }
    out.field = f;
    out
}

fn place(field: &mut Field, mode: Mode, pair: &Pair) {
    for (x, y, c) in pair.cells(mode) {
        if field.inside(x, y) {
            field.set(x as usize, y as usize, c);
        }
    }
}

/// Where a resolving board is: about to look for pops, or about to fall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Check,
    Fall,
}

#[derive(Clone, Debug)]
pub struct Resolve {
    pub phase: Phase,
    pub chain: u32,
    /// Gloop attack points, Bugfix lines, gathered over this turn.
    pub points: u32,
    pub lines: u32,
}

const POP_MS: i64 = 280;
const FALL_MS: i64 = 110;

impl Player {
    fn duo_delay(&self) -> i64 {
        let level = self.settings.initial_level.saturating_sub(1) as i64;
        match self.mode {
            Mode::Bugfix => (650 - 4 * self.pieces as i64 - 15 * level).max(160),
            _ => (600 - 3 * self.pieces as i64 - 15 * level).max(140),
        }
    }

    pub(crate) fn roll_pair(&mut self) -> (u8, u8) {
        let n = if self.mode == Mode::Bugfix { BUG_COLOURS } else { BLOB_COLOURS };
        (self.piece_rng.gen_range(1..=n), self.piece_rng.gen_range(1..=n))
    }

    /// The board a new duo game starts on.
    pub(crate) fn duo_board(&self) -> Field {
        match self.mode {
            Mode::Bugfix => bug_board(self.board_seed, self.level),
            _ => {
                let (w, h) = self.mode.size();
                Field::sized(w, h)
            }
        }
    }

    pub(crate) fn duo_tick(&mut self) {
        if self.resolve.is_some() {
            self.resolve_step();
        } else if self.waiting {
            self.duo_spawn();
        } else {
            self.duo_step_down();
        }
    }

    fn duo_spawn(&mut self) {
        let (a, b) = self.next_pair;
        self.next_pair = self.roll_pair();
        let (x, y) = spawn_at(self.mode);
        let pair = Pair { a, b, rot: 0, x, y };
        self.waiting = false;
        self.timer = self.duo_delay();
        if pair.fits(&self.field, self.mode) {
            self.pair = Some(pair);
            self.piece_serial += 1;
        } else {
            self.top_out();
        }
    }

    pub(crate) fn duo_shift(&mut self, dx: i32) -> bool {
        let Some(p) = self.pair else { return false };
        let moved = Pair { x: p.x + dx, ..p };
        if moved.fits(&self.field, self.mode) {
            self.pair = Some(moved);
            true
        } else {
            false
        }
    }

    /// Turn the pair; against a wall or a block it steps aside (or up) if
    /// that makes room.
    pub(crate) fn duo_rotate(&mut self, dir: i32) -> bool {
        let Some(p) = self.pair else { return false };
        let rot = (p.rot as i32 + dir).rem_euclid(4) as u8;
        let turned = Pair { rot, ..p };
        for (dx, dy) in [(0, 0), (-1, 0), (1, 0), (0, -1)] {
            let t = Pair { x: turned.x + dx, y: turned.y + dy, ..turned };
            if t.fits(&self.field, self.mode) {
                self.pair = Some(t);
                return true;
            }
        }
        false
    }

    pub(crate) fn duo_step_down(&mut self) {
        let Some(p) = self.pair else { return };
        let lower = Pair { y: p.y + 1, ..p };
        if lower.fits(&self.field, self.mode) {
            self.pair = Some(lower);
            self.timer = self.duo_delay();
        } else {
            self.duo_lock();
        }
    }

    pub(crate) fn duo_hard_drop(&mut self) {
        let Some(p) = self.pair else { return };
        self.pair = Some(p.dropped(&self.field, self.mode));
        self.duo_lock();
    }

    /// Where the pair would come to rest: in Gloop each blob falls on its own.
    pub fn duo_ghost(&self) -> Vec<(i32, i32, u8)> {
        let Some(p) = self.pair else { return Vec::new() };
        let d = p.dropped(&self.field, self.mode);
        let mut cells = d.cells(self.mode).to_vec();
        if self.mode == Mode::Gloop && cells[0].1 == cells[1].1 {
            for c in cells.iter_mut() {
                while self.field.inside(c.0, c.1 + 1) && self.field.get(c.0 as usize, (c.1 + 1) as usize) == EMPTY {
                    c.1 += 1;
                }
            }
        }
        cells
    }

    fn duo_lock(&mut self) {
        let Some(p) = self.pair.take() else { return };
        self.pieces += 1;
        let cells: Vec<(i32, i32)> = p.cells(self.mode).iter().map(|&(x, y, _)| (x, y)).collect();
        place(&mut self.field, self.mode, &p);
        self.events.push(Event::Locked { cells, color: p.a });
        if self.mode == Mode::Gloop {
            settle(&mut self.field, self.mode);
        }
        self.events.push(Event::FieldChanged);
        self.resolve = Some(Resolve { phase: Phase::Check, chain: 0, points: 0, lines: 0 });
        self.timer = 0;
    }

    fn resolve_step(&mut self) {
        let Some(mut r) = self.resolve.take() else { return };
        match r.phase {
            Phase::Check => {
                let p = pop(&mut self.field, self.mode);
                if p.cells.is_empty() {
                    return self.finish_turn(r);
                }
                r.chain += 1;
                r.lines += p.groups;
                if self.mode == Mode::Gloop {
                    r.points += gloop_points(&p, r.chain);
                }
                self.lines += if self.mode == Mode::Bugfix { p.bugs } else { (p.cells.len()) as u32 };
                self.score += 10 * p.cells.len() as u32 * r.chain;
                self.events.push(Event::Popped { cells: p.cells, chain: r.chain });
                self.events.push(Event::FieldChanged);
                r.phase = Phase::Fall;
                self.timer = POP_MS;
            }
            Phase::Fall => {
                let moved = settle(&mut self.field, self.mode);
                if moved {
                    self.events.push(Event::FieldChanged);
                }
                r.phase = Phase::Check;
                self.timer = if moved { FALL_MS } else { 0 };
            }
        }
        self.resolve = Some(r);
    }

    /// The board has settled: send what this turn earned, take what's
    /// waiting, check for a cleared stage or a lost game.
    fn finish_turn(&mut self, r: Resolve) {
        self.best_chain = self.best_chain.max(r.chain);
        let mut send = match self.mode {
            Mode::Gloop => {
                let total = r.points + self.carry;
                self.carry = total % GUNK_POINTS;
                total / GUNK_POINTS
            }
            _ if r.lines >= 2 => r.lines.min(4),
            _ => 0,
        };
        // What you earn first cancels what is on its way to you.
        let cancel = send.min(self.pending);
        self.pending -= cancel;
        send -= cancel;
        if send > 0 {
            self.events.push(Event::SendLines(send.min(255) as u8));
        }
        // Gloop gunk lands on a turn that popped nothing; Bugfix junk always lands.
        if self.pending > 0 && (r.chain == 0 || self.mode == Mode::Bugfix) {
            self.drop_junk();
        }
        if self.mode == Mode::Bugfix && bugs_left(&self.field) == 0 {
            self.events.push(Event::StageClear(self.level));
            self.level += 1;
            self.events.push(Event::LevelUp(self.level));
            self.field = self.duo_board();
        }
        self.events.push(Event::FieldChanged);
        if self.mode == Mode::Gloop && self.field.get(GLOOP_DEATH.0, GLOOP_DEATH.1) != EMPTY {
            self.top_out();
            return;
        }
        self.waiting = true;
        self.timer = self.settings.spawn_delay_ms.max(60);
    }

    /// Junk lands: up to 30 gunk in Gloop (whole rows first, the rest in
    /// random columns), up to four single halves in Bugfix.
    fn drop_junk(&mut self) {
        let (w, h) = (self.field.width(), self.field.height());
        let cap = if self.mode == Mode::Gloop { 30 } else { 4 };
        let n = self.pending.min(cap) as usize;
        self.pending -= n as u32;
        let mut columns = Vec::new();
        for _ in 0..n / w {
            columns.extend(0..w);
        }
        let mut rest: Vec<usize> = (0..w).collect();
        for _ in 0..n % w {
            let k = self.rng.gen_range(0..rest.len());
            columns.push(rest.swap_remove(k));
        }
        for x in columns {
            let c = if self.mode == Mode::Gloop { GUNK } else { half(self.rng.gen_range(1..=BUG_COLOURS), Link::None) };
            // Falls from the top until it lands on something.
            let land = (0..h).find(|&y| self.field.get(x, y) != EMPTY).unwrap_or(h);
            if land > 0 {
                self.field.set(x, land - 1, c);
            }
        }
        log::debug!("junk: {n} dropped, {} still coming", self.pending);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::settings::Settings;

    fn gloop(rows: &[&str]) -> Field {
        let mut f = Field::sized(6, 12);
        let top = 12 - rows.len();
        for (k, r) in rows.iter().enumerate() {
            for (x, ch) in r.chars().enumerate() {
                let c = match ch {
                    'r' => 1,
                    'g' => 2,
                    'b' => 3,
                    'y' => 4,
                    'x' => GUNK,
                    _ => 0,
                };
                f.set(x, top + k, c);
            }
        }
        f
    }

    #[test]
    fn four_blobs_pop_and_take_gunk_with_them() {
        let mut f = gloop(&["rx....", "rr....", "r....."]);
        let p = pop(&mut f, Mode::Gloop);
        assert_eq!(p.groups, 1);
        assert_eq!(p.cells.len(), 5, "four red and the gunk beside them");
        assert_eq!(f.stack_height(), 0);
    }

    #[test]
    fn a_two_chain_resolves_in_two_steps() {
        // A red dropped beside the three reds pops them; the blue above
        // falls onto the three blues and pops as the second step.
        let board = gloop(&["b.....", "r.....", "r.....", "r.....", "bbb..."]);
        let o = simulate(&board, Mode::Gloop, Pair { a: 1, b: 2, rot: 1, x: 1, y: 0 });
        assert_eq!(o.chain, 2);
        assert_eq!(o.popped, 8);
        let o = simulate(&board, Mode::Gloop, Pair { a: 2, b: 2, rot: 1, x: 4, y: 0 });
        assert_eq!(o.chain, 0, "greens far away: nothing pops");
    }

    #[test]
    fn chains_are_worth_more() {
        let step = Pop { sizes: vec![4], colours: 1, ..Default::default() };
        assert_eq!(gloop_points(&step, 1), 40);
        assert!(gloop_points(&step, 2) > 4 * gloop_points(&step, 1));
    }

    #[test]
    fn capsule_lines_clear_bugs_and_loose_halves_fall() {
        let mut f = Field::sized(8, 16);
        // Three red bugs in column 0, a red/blue capsule lying on top of them.
        for y in 13..16 {
            f.set(0, y, BUG | 1);
        }
        f.set(0, 12, half(1, Link::Right));
        f.set(1, 12, half(3, Link::Left));
        let p = pop(&mut f, Mode::Bugfix);
        assert_eq!((p.groups, p.bugs), (1, 3));
        assert_eq!(f.get(1, 12), half(3, Link::None), "the blue half lost its partner");
        assert!(settle(&mut f, Mode::Bugfix));
        assert_eq!(f.get(1, 15), half(3, Link::None), "and fell to the floor");
    }

    #[test]
    fn a_horizontal_capsule_stays_up_on_one_support() {
        let mut f = Field::sized(8, 16);
        f.set(0, 15, BUG | 2);
        f.set(0, 14, half(1, Link::Right));
        f.set(1, 14, half(3, Link::Left));
        assert!(!settle(&mut f, Mode::Bugfix));
    }

    #[test]
    fn bug_boards_are_shared_and_never_start_with_three_in_a_line() {
        for stage in [1, 5, 12, 20] {
            let a = bug_board(42, stage);
            assert_eq!(a, bug_board(42, stage));
            assert_eq!(bugs_left(&a), 4 * (stage + 1));
            let mut copy = a.clone();
            assert!(simulate(&copy, Mode::Bugfix, Pair { a: 1, b: 1, rot: 0, x: 3, y: -3 }).chain == 0);
            assert!(pop(&mut copy, Mode::Bugfix).cells.is_empty());
        }
    }

    #[test]
    fn rotation_kicks_off_the_wall() {
        let mut s = Settings::default();
        s.mode = Mode::Gloop;
        let mut p = Player::new(s, 3, 4);
        p.tick(1200);
        assert!(p.pair.is_some());
        for _ in 0..5 {
            p.shift(1);
        }
        assert_eq!(p.pair.unwrap().x, 5);
        assert!(p.rotate(1), "b to the right of a against the wall: step left");
        assert_eq!(p.pair.unwrap().x, 4);
    }

    /// A whole Gloop game against itself: pairs dropped at random until it
    /// tops out, with junk arriving, never panics and always ends.
    #[test]
    fn random_games_end() {
        for mode in [Mode::Gloop, Mode::Bugfix] {
            for seed in 0..5 {
                let mut s = Settings::default();
                s.mode = mode;
                let mut p = Player::new(s, seed, seed + 1);
                let mut rng = SmallRng::seed_from_u64(seed);
                let mut t = 0;
                while p.alive && t < 2_000_000 {
                    p.tick(16);
                    if p.pair.is_some() && rng.gen_bool(0.3) {
                        match rng.gen_range(0..4) {
                            0 => drop(p.shift(-1)),
                            1 => drop(p.shift(1)),
                            2 => drop(p.rotate(1)),
                            _ => p.hard_drop(),
                        }
                    }
                    if rng.gen_bool(0.002) {
                        p.receive(crate::engine::special::Attack::ClassicLines(rng.gen_range(1..8)));
                    }
                    p.events.clear();
                    t += 16;
                }
                assert!(!p.alive, "{mode:?} seed {seed} still alive after {t} ms");
            }
        }
    }
}
