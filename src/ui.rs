//! Every screen: title menu, LAN browser, lobby, and the game.
//!
//! In game, your field is drawn big on the left, the HUD in the middle and
//! every opponent on the right. Everything scales with the terminal: your
//! field grows to 2x or 3x cells, and opponents switch from half-block
//! minis (one terminal row per two field rows) to full-size boards when
//! there is room.

use crate::engine::duo::{self, Link, Pair, GUNK};
use crate::engine::field::{Field, EMPTY, HEIGHT, SPECIAL_BASE, WIDTH};
use crate::engine::piece::PieceKind;
use crate::engine::player::Player;
use crate::engine::settings::Mode;
use crate::engine::special::Special;
use crate::game::team_letter;
use crate::{App, Game, MenuItem, Screen, ARRANGEMENTS, CUSTOM, MENU, SKILL_NAMES};
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Wrap};
use ratatui::Frame;

const GREEN: Color = Color::Rgb(0, 200, 90);
const DARK_GREEN: Color = Color::Rgb(0, 130, 60);
const AMBER: Color = Color::Rgb(255, 176, 0);
const DIM: Color = Color::Rgb(90, 90, 100);
const TEXT: Color = Color::Rgb(200, 200, 205);
const BG: Color = Color::Rgb(10, 10, 14);
const GRID: Color = Color::Rgb(34, 34, 44);
const RED: Color = Color::Rgb(255, 90, 90);
const CHAT: Color = Color::Rgb(120, 200, 255);

const HUD_W: u16 = 26;

/// Team A to D.
fn team_color(team: u8) -> Color {
    match team {
        1 => Color::Rgb(80, 220, 230),
        2 => Color::Rgb(240, 110, 200),
        3 => Color::Rgb(255, 150, 60),
        _ => Color::Rgb(230, 230, 230),
    }
}

fn team_span(team: u8) -> Span<'static> {
    if team == 0 {
        Span::raw("")
    } else {
        Span::styled(format!("team {} ", team_letter(team)), Style::new().fg(team_color(team)).add_modifier(Modifier::BOLD))
    }
}

pub fn cell_color(c: u8) -> Color {
    match c {
        1 => Color::Rgb(60, 120, 255),
        2 => Color::Rgb(240, 210, 40),
        3 => Color::Rgb(60, 200, 80),
        4 => Color::Rgb(175, 85, 225),
        5 => Color::Rgb(235, 60, 60),
        c if c >= SPECIAL_BASE => Color::Rgb(235, 235, 235),
        _ => BG,
    }
}

const BUG_RED: Color = Color::Rgb(235, 60, 60);
const BUG_YELLOW: Color = Color::Rgb(240, 210, 40);
const BUG_BLUE: Color = Color::Rgb(60, 130, 255);
const BLOB_GREEN: Color = Color::Rgb(60, 205, 90);
const GUNK_GREY: Color = Color::Rgb(125, 125, 138);

/// A cell's colour in any mode.
pub fn color_of(mode: Mode, c: u8) -> Color {
    match mode {
        Mode::Tetrix => cell_color(c),
        Mode::Bugfix => match duo::colour(mode, c) {
            1 => BUG_RED,
            2 => BUG_YELLOW,
            3 => BUG_BLUE,
            _ => BG,
        },
        Mode::Gloop if c == GUNK => GUNK_GREY,
        Mode::Gloop => match c {
            1 => BUG_RED,
            2 => BLOB_GREEN,
            3 => BUG_BLUE,
            4 => BUG_YELLOW,
            _ => BG,
        },
    }
}

fn darker(c: Color) -> Color {
    match c {
        Color::Rgb(r, g, b) => Color::Rgb(r / 4, g / 4, b / 4),
        c => c,
    }
}

fn put(buf: &mut Buffer, x: i32, y: i32, s: &str, style: Style) {
    let area = buf.area;
    if x < area.left() as i32 || y < area.top() as i32 || y >= area.bottom() as i32 {
        return;
    }
    buf.set_stringn(x as u16, y as u16, s, (area.right() as i32 - x).max(0) as usize, style);
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let (w, h) = (w.min(area.width), h.min(area.height));
    Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h)
}

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    f.render_widget(Block::new().style(Style::new().bg(BG)), area);
    match app.screen {
        Screen::Menu => draw_menu(f, app, area),
        Screen::Browse => draw_browse(f, app, area),
        Screen::Lobby => draw_lobby(f, app, area),
        Screen::Game => {
            if let Some(g) = &app.game {
                draw_game(f, app, g, area);
            }
        }
    }
    if app.help {
        draw_help(f, area);
    }
    if let Some((msg, _)) = &app.toast {
        let w = msg.chars().count() as u16 + 4;
        let r = Rect::new(area.x + area.width.saturating_sub(w) / 2, area.bottom().saturating_sub(2), w.min(area.width), 1);
        f.render_widget(Clear, r);
        f.render_widget(Paragraph::new(Span::styled(format!("  {msg}  "), Style::new().fg(Color::Black).bg(AMBER))), r);
    }
}

// ---- title menu -------------------------------------------------------------

const LOGO: [&str; 2] = ["▀█▀ █▀▀ ▀█▀ █▀█ █ ▀▄▀", " █  ██▄  █  █▀▄ █ ▄▀▄"];
/// Column where each of the six letters starts in `LOGO`.
const LOGO_LETTERS: [usize; 6] = [0, 4, 8, 12, 16, 18];

/// The logo with each letter in a TetriNET block colour.
fn logo_lines() -> Vec<Line<'static>> {
    LOGO.iter()
        .map(|row| {
            let chars: Vec<char> = row.chars().collect();
            let spans = LOGO_LETTERS
                .iter()
                .enumerate()
                .map(|(k, &start)| {
                    let end = LOGO_LETTERS.get(k + 1).copied().unwrap_or(chars.len()).min(chars.len());
                    let s: String = chars[start..end].iter().collect();
                    Span::styled(s, Style::new().fg(cell_color((k % 5) as u8 + 1)).add_modifier(Modifier::BOLD))
                })
                .collect::<Vec<_>>();
            Line::from(spans)
        })
        .collect()
}

fn draw_menu(f: &mut Frame, app: &App, area: Rect) {
    let r = centered(area, 52, 25);
    let mut lines = logo_lines();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(mode_blurb(app.settings.mode), Style::new().fg(DIM))));
    lines.push(Line::from(""));
    for (k, item) in MENU.iter().enumerate() {
        let sel = k == app.menu_sel;
        let marker = if sel { "▶ " } else { "  " };
        let style = if sel { Style::new().fg(AMBER).add_modifier(Modifier::BOLD) } else { Style::new().fg(TEXT) };
        let adjust = |label: &str, v: String| {
            let v = if sel { format!("‹ {v} ›") } else { format!("  {v}  ") };
            Line::from(vec![Span::styled(format!("{marker}{label:<10}"), style), Span::styled(v, Style::new().fg(GREEN))])
        };
        let hint = |label: &str, h: String| {
            Line::from(vec![Span::styled(format!("{marker}{label:<13}"), style), Span::styled(h, Style::new().fg(DIM))])
        };
        let line = match item {
            MenuItem::Mode => adjust("Mode", app.settings.mode.name().to_string()),
            MenuItem::Solo => hint("Play solo", format!("vs {} bot{}", app.bots, if app.bots == 1 { "" } else { "s" })),
            MenuItem::Host => hint("Host a game", "others on your network see it".into()),
            MenuItem::Join => hint("Join a game", "find games on your network".into()),
            MenuItem::Name if app.editing_name => Line::from(vec![
                Span::styled(format!("{marker}{:<10}", "Name"), style),
                Span::styled(format!(" {}▏", app.name), Style::new().fg(Color::Black).bg(GREEN)),
            ]),
            MenuItem::Name => adjust("Name", app.name.clone()),
            MenuItem::Bots => adjust("Bots", app.bots.to_string()),
            MenuItem::Skill => adjust("Bot skill", SKILL_NAMES[app.skill as usize].to_string()),
            MenuItem::Teams => adjust("Teams", ARRANGEMENTS[app.teams as usize].to_string()),
            MenuItem::Quit => Line::from(Span::styled(format!("{marker}Quit"), style)),
        };
        lines.push(line);
        if matches!(item, MenuItem::Mode | MenuItem::Join | MenuItem::Teams) {
            lines.push(Line::from(""));
        }
    }
    lines.push(Line::from(Span::styled(
        if app.editing_name { "type a name, Enter to keep it" } else { "↑↓ choose   Enter select   ←→ adjust   ? keys" },
        Style::new().fg(DIM),
    )));
    f.render_widget(Paragraph::new(lines), r);
}

fn mode_blurb(mode: Mode) -> &'static str {
    match mode {
        Mode::Tetrix => "TetriNET for the terminal. Up to six players.",
        Mode::Bugfix => "Capsules against bugs. Fix them all first.",
        Mode::Gloop => "Blobs pop in fours. Chain them, bury the rest.",
    }
}

// ---- LAN browser -----------------------------------------------------------

fn spinner() -> char {
    const S: [char; 8] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧'];
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    S[(t / 100) as usize % S.len()]
}

fn draw_browse(f: &mut Frame, app: &App, area: Rect) {
    let r = centered(area, 66, 18);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(GREEN))
        .title(Span::styled(" Games on your network ", Style::new().fg(AMBER).add_modifier(Modifier::BOLD)));
    let inner = block.inner(r);
    f.render_widget(block, r);
    let mut lines = vec![Line::from("")];
    if app.hosts.is_empty() {
        lines.push(Line::from(vec![
            Span::styled(format!(" {} ", spinner()), Style::new().fg(AMBER)),
            Span::styled("Looking for games...", Style::new().fg(TEXT)),
        ]));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(" When someone on the same network picks \"Host a game\",", Style::new().fg(DIM))));
        lines.push(Line::from(Span::styled(" it shows up here by itself.", Style::new().fg(DIM))));
    } else {
        for (k, h) in app.hosts.iter().enumerate() {
            let sel = k == app.browse_sel;
            let style = if sel { Style::new().fg(Color::Black).bg(AMBER) } else { Style::new().fg(TEXT) };
            let state = if h.beacon.in_game { "playing" } else { "in lobby" };
            let name: String = h.beacon.name.chars().take(24).collect();
            lines.push(Line::from(vec![
                Span::styled(format!(" {} {name:<24}", if sel { "▶" } else { " " }), style),
                Span::styled(format!("  {}/6  ", h.beacon.players), Style::new().fg(GREEN)),
                Span::styled(format!("{state:<9}"), Style::new().fg(if h.beacon.in_game { AMBER } else { DIM })),
                Span::styled(format!(" {}", h.from), Style::new().fg(DIM)),
            ]));
        }
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(format!(" {} ", spinner()), Style::new().fg(DIM)),
            Span::styled("still listening", Style::new().fg(DIM)),
        ]));
    }
    f.render_widget(Paragraph::new(lines), inner);
    f.render_widget(
        Paragraph::new(Span::styled("↑↓ choose   Enter join   Esc back", Style::new().fg(DIM))).alignment(Alignment::Center),
        Rect::new(r.x, r.bottom().min(area.bottom().saturating_sub(1)), r.width, 1),
    );
}

// ---- lobby -----------------------------------------------------------------

fn draw_lobby(f: &mut Frame, app: &App, area: Rect) {
    let Some(s) = &app.session else { return };
    let r = centered(area, 84, 30);
    let title = if s.host { format!(" {} (you're hosting) ", s.host_name) } else { format!(" {} ", s.host_name) };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(GREEN))
        .title(Span::styled(title, Style::new().fg(AMBER).add_modifier(Modifier::BOLD)));
    let inner = block.inner(r);
    f.render_widget(block, r);

    let ok = s.connected && !s.status.starts_with("Network problem") && !s.status.starts_with("Opening");
    let mode_line = Line::from(vec![
        Span::styled("   mode  ", Style::new().fg(DIM)),
        Span::styled(s.mode.name(), Style::new().fg(GREEN).add_modifier(Modifier::BOLD)),
        Span::styled(format!("   {}", mode_blurb(s.mode)), Style::new().fg(DIM)),
    ]);
    let mut lines = vec![
        Line::from(vec![
            Span::styled(format!(" {} ", if ok { '●' } else { spinner() }), Style::new().fg(if ok { GREEN } else { AMBER })),
            Span::styled(s.status.clone(), Style::new().fg(TEXT)),
        ]),
        mode_line,
        Line::from(""),
    ];
    // The joiner can't know their own slot until a round starts, so "you"
    // is matched by name (good enough for a lobby label).
    let mut you_marked = false;
    for slot in 0..6 {
        let picked = s.host && slot == s.sel && slot < s.players.len();
        let mut spans = vec![Span::styled(
            format!("{} {}  ", if picked { "▶" } else { " " }, slot + 1),
            Style::new().fg(if picked { AMBER } else { DIM }),
        )];
        match s.players.get(slot) {
            Some(p) => {
                spans.push(Span::styled("██ ", Style::new().fg(cell_color((slot % 5) as u8 + 1))));
                spans.push(Span::styled(format!("{:<12}", p.name), Style::new().fg(TEXT).add_modifier(Modifier::BOLD)));
                spans.push(team_span(p.team));
                let mut tags = Vec::new();
                if slot == 0 {
                    tags.push("host");
                }
                if p.bot {
                    tags.push("bot");
                }
                let is_you = if s.host { slot == 0 } else { slot > 0 && !p.bot && p.name == app.name };
                if is_you && !you_marked {
                    you_marked = true;
                    tags.push("you");
                }
                spans.push(Span::styled(tags.join(", "), Style::new().fg(DIM)));
            }
            None => spans.push(Span::styled("·· open", Style::new().fg(GRID))),
        }
        lines.push(Line::from(spans));
    }
    lines.push(Line::from(""));
    let key = |k: &str| Span::styled(k.to_string(), Style::new().fg(AMBER));
    let txt = |t: String| Span::styled(t, Style::new().fg(DIM));
    if s.host {
        let bots = s.players.iter().filter(|p| p.bot).count();
        lines.push(Line::from(vec![
            txt("  ".into()),
            key("Enter"),
            txt(" start   ".into()),
            key("←→"),
            txt(format!(" bots ({bots})   ")),
            key("s"),
            txt(format!(" bot skill ({})   ", SKILL_NAMES[app.skill as usize])),
            key("t"),
            txt(" talk   ".into()),
            key("Esc"),
            txt(" close".into()),
        ]));
        let arrangement = if s.arrangement == CUSTOM { "custom" } else { ARRANGEMENTS[s.arrangement as usize] };
        lines.push(Line::from(vec![
            txt("  ".into()),
            key("↑↓"),
            txt(" pick a player   ".into()),
            key("Tab"),
            txt(" their team   ".into()),
            key("a"),
            txt(format!(" teams ({arrangement})   ")),
            key("m"),
            txt(" mode".into()),
        ]));
        lines.push(Line::from(""));
        lines.push(Line::from(txt("  Same network: they pick \"Join a game\" and see this game listed.".into())));
        if let Some(id) = &s.endpoint {
            lines.push(Line::from(txt("  From anywhere else (needs internet), they run:".into())));
            lines.push(Line::from(Span::styled(format!(" tetrix --join {id}"), Style::new().fg(DARK_GREEN))));
        }
    } else {
        lines.push(Line::from(vec![
            txt("  The host starts the round.   ".into()),
            key("Tab"),
            txt(" your team   ".into()),
            key("t"),
            txt(" talk   ".into()),
            key("Esc"),
            txt(" leave".into()),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(format!("  ── partyline {}", "─".repeat(64)), Style::new().fg(DARK_GREEN))));
    // The chat takes whatever rows are left, newest at the bottom.
    let width = inner.width.saturating_sub(4) as usize;
    let room = (inner.height as usize).saturating_sub(lines.len() + 1);
    let mut chat: Vec<Line> = Vec::new();
    for (from, text) in app.chat.iter().rev() {
        let wrapped = wrap(&chat_text(from, text), width);
        if chat.len() + wrapped.len() > room {
            break;
        }
        let style = chat_style(from, &app.name);
        chat.splice(0..0, wrapped.into_iter().map(|l| Line::from(Span::styled(format!("  {l}"), style))));
    }
    if app.chat.is_empty() {
        chat.push(Line::from(txt("  Nothing said yet. t opens the prompt, Enter sends.".into())));
    }
    lines.extend(chat);
    f.render_widget(Paragraph::new(lines), inner);
    if let Some(t) = &app.typing {
        let y = inner.bottom().saturating_sub(1);
        draw_prompt(f, t, Rect::new(inner.x, y, inner.width, 1));
    }
}

fn chat_text(from: &str, text: &str) -> String {
    if from.is_empty() {
        format!("* {text}")
    } else {
        format!("<{from}> {text}")
    }
}

fn chat_style(from: &str, me: &str) -> Style {
    if from.is_empty() {
        Style::new().fg(DIM)
    } else if from == me {
        Style::new().fg(GREEN)
    } else {
        Style::new().fg(CHAT)
    }
}

/// The open chat prompt, scrolled so the end of the line stays visible.
fn draw_prompt(f: &mut Frame, typed: &str, r: Rect) {
    let label = " say: ";
    let room = (r.width as usize).saturating_sub(label.len() + 2);
    let n = typed.chars().count();
    let shown: String = typed.chars().skip(n.saturating_sub(room)).collect();
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(label, Style::new().fg(Color::Black).bg(AMBER)),
            Span::styled(format!(" {shown}▏"), Style::new().fg(TEXT).bg(Color::Rgb(30, 30, 40))),
        ]))
        .style(Style::new().bg(Color::Rgb(30, 30, 40))),
        r,
    );
}

// ---- game ------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    /// Field cell size on your board: 2*s columns by s rows.
    s: u16,
    /// Opponent boards at full size (2x1 cells) instead of half-block minis.
    full: bool,
    cols: u16,
    rows: u16,
    /// The board's size in cells (12x22 in Tetrix, smaller in the pair modes).
    fw: u16,
    fh: u16,
}

impl Layout {
    fn main_w(self) -> u16 {
        self.fw * 2 * self.s + 2
    }
    fn main_h(self) -> u16 {
        self.fh * self.s + 2
    }
    /// The HUD needs room for its stats and log even beside a small board.
    fn hud_h(self) -> u16 {
        (self.main_h() + 3).max(25)
    }
    fn mini_w(self) -> u16 {
        if self.full {
            self.fw * 2 + 2
        } else {
            self.fw + 2
        }
    }
    fn mini_h(self) -> u16 {
        if self.full {
            self.fh + 2
        } else {
            self.fh.div_ceil(2) + 2
        }
    }
    fn width(self) -> u16 {
        self.main_w() + 1 + HUD_W + if self.cols > 0 { 1 + self.cols * self.mini_w() } else { 0 }
    }
    fn height(self) -> u16 {
        1 + self.hud_h().max(self.rows * (self.mini_h() + 1))
    }

    /// The biggest arrangement that fits: your board first, then
    /// full-size opponents, then fewest rows of opponents.
    fn fit(area: Rect, opponents: u16, mode: Mode) -> Option<Layout> {
        let (fw, fh) = mode.size();
        let (fw, fh) = (fw as u16, fh as u16);
        let biggest = if fh <= 16 { 4 } else { 3 };
        for s in (1..=biggest).rev() {
            for full in [true, false] {
                for cols in (opponents.min(1)..=opponents).rev() {
                    let rows = if cols == 0 { 0 } else { opponents.div_ceil(cols) };
                    let l = Layout { s, full, cols, rows, fw, fh };
                    if l.width() <= area.width && l.height() <= area.height {
                        return Some(l);
                    }
                }
            }
        }
        None
    }
}

fn draw_game(f: &mut Frame, app: &App, g: &Game, area: Rect) {
    let opponents = g.mat.slots.len().saturating_sub(1) as u16;
    let mode = g.mat.slots[g.view].player.mode;
    let Some(lay) = Layout::fit(area, opponents, mode) else {
        let (fw, fh) = mode.size();
        let min = Layout {
            s: 1,
            full: false,
            cols: opponents.min(3),
            rows: opponents.div_ceil(3),
            fw: fw as u16,
            fh: fh as u16,
        };
        let msg =
            format!("Tetrix needs a {}x{} terminal (this one is {}x{})", min.width(), min.height(), area.width, area.height);
        f.render_widget(Paragraph::new(msg).alignment(Alignment::Center).wrap(Wrap { trim: true }), area);
        return;
    };

    let (w, h) = (lay.width(), lay.height());
    let x0 = area.x + (area.width - w) / 2;
    let y0 = area.y + (area.height - h) / 2;

    let mut title = vec![
        Span::styled(" TETRIX ", Style::new().fg(Color::Black).bg(GREEN).add_modifier(Modifier::BOLD)),
        Span::styled(
            if mode == Mode::Tetrix { String::new() } else { format!(" {} ", mode.name().to_uppercase()) },
            Style::new().fg(GREEN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("  round {}  ", g.round), Style::new().fg(DIM)),
    ];
    if let Some(s) = &app.session {
        title.push(Span::styled(if s.host { "hosting  " } else { "online  " }, Style::new().fg(DARK_GREEN)));
    }
    title.push(Span::styled("?", Style::new().fg(AMBER)));
    title.push(Span::styled(" help", Style::new().fg(DIM)));
    f.render_widget(Paragraph::new(Line::from(title)), Rect::new(x0, y0, w, 1));

    let main = Rect::new((x0 as i32 + g.fx.shake_offset()).max(0) as u16, y0 + 1, lay.main_w(), lay.main_h());
    draw_main(f, app, g, main, lay.s);
    draw_inventory(f, &g.mat.slots[g.view].player, Rect::new(x0, y0 + 1 + lay.main_h(), lay.main_w(), 3));
    draw_hud(f, g, Rect::new(x0 + lay.main_w() + 1, y0 + 1, HUD_W, lay.hud_h()));

    let others: Vec<usize> = (0..g.mat.slots.len()).filter(|&i| i != g.view).collect();
    for (k, &i) in others.iter().enumerate() {
        let k = k as u16;
        let r = Rect::new(
            x0 + lay.main_w() + 1 + HUD_W + 1 + (k % lay.cols) * lay.mini_w(),
            y0 + 1 + (k / lay.cols) * (lay.mini_h() + 1),
            lay.mini_w(),
            lay.mini_h(),
        );
        draw_opponent(f, g, i, r, lay.full);
    }

    g.fx.render_particles((main.x as i32 + 1, main.y as i32 + 1), lay.s as f32, area, f.buffer_mut());

    if g.fx.screen_flash > 0.0 {
        let buf = f.buffer_mut();
        for x in area.left()..area.right() {
            for y in [area.top(), area.bottom() - 1] {
                if let Some(c) = buf.cell_mut((x, y)) {
                    c.set_char('▀').set_fg(AMBER);
                }
            }
        }
    }

    if let Some((text, color, _)) = &g.fx.banner {
        let bw = text.chars().count() as u16 + 4;
        let r = Rect::new(main.x + lay.main_w().saturating_sub(bw) / 2, main.y + lay.main_h() / 3, bw.min(lay.main_w()), 3);
        f.render_widget(Clear, r);
        f.render_widget(
            Paragraph::new(Span::styled(text.as_str(), Style::new().fg(*color).add_modifier(Modifier::BOLD)))
                .alignment(Alignment::Center)
                .block(Block::bordered().border_type(BorderType::Double).border_style(Style::new().fg(*color))),
            r,
        );
    }

    if g.mat.outcome.is_some() {
        draw_game_over(f, app, g, area);
    } else if g.watching() {
        let hint = if g.spectator {
            "watching this round, you play the next   ←→ who to watch   q: lobby"
        } else if g.networked {
            "you're out: watching   ←→ who to watch   q: back to lobby"
        } else {
            "you're out: watching   ←→ who to watch   Enter: next round"
        };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(hint, Style::new().fg(AMBER)))).alignment(Alignment::Center),
            Rect::new(area.x, area.bottom() - 1, area.width, 1),
        );
    } else if g.paused {
        popup(f, area, " Paused ", vec![Line::from("p to resume")], 30, 1);
    }
    if let Some(t) = &app.typing {
        draw_prompt(f, t, Rect::new(area.x, area.bottom().saturating_sub(1), area.width, 1));
    }
}

/// Draw a field (with an optional falling piece and its ghost) with each
/// cell `2*s` columns by `s` rows. Above 1x, blocks get a dark right and
/// bottom edge so neighbouring blocks read as separate tiles.
#[allow(clippy::too_many_arguments)]
fn draw_board(
    buf: &mut Buffer,
    field: &Field,
    ox: i32,
    oy: i32,
    s: u16,
    dim: bool,
    piece: Option<(PieceKind, usize, i32, i32)>,
    ghost_y: Option<i32>,
) {
    let s = s as i32;
    let cw = 2 * s;
    let tint = |c: u8| if dim && c != EMPTY { Color::Rgb(45, 45, 52) } else { cell_color(c) };
    let block = |buf: &mut Buffer, x: i32, y: i32, color: Color| {
        for r in 0..s {
            let row = if s == 1 {
                "██".to_string()
            } else if r < s - 1 {
                format!("{}▌", "█".repeat(cw as usize - 1))
            } else {
                format!("{}▘", "▀".repeat(cw as usize - 1))
            };
            put(buf, ox + x * cw, oy + y * s + r, &row, Style::new().fg(color).bg(BG));
        }
    };
    for y in 0..HEIGHT as i32 {
        for x in 0..WIDTH as i32 {
            let c = field.get(x as usize, y as usize);
            if c == EMPTY {
                for r in 0..s {
                    let row: String = (0..cw).map(|k| if r == s / 2 && k == cw - 1 { '·' } else { ' ' }).collect();
                    put(buf, ox + x * cw, oy + y * s + r, &row, Style::new().fg(GRID).bg(BG));
                }
            } else if let (Some(sp), false) = (Special::from_cell(c), dim) {
                for r in 0..s {
                    let mut row = vec![' '; cw as usize];
                    if r == s / 2 {
                        row[(cw as usize - 1) / 2] = sp.letter().to_ascii_uppercase();
                    }
                    let row: String = row.into_iter().collect();
                    let style = Style::new().fg(Color::Black).bg(cell_color(c)).add_modifier(Modifier::BOLD);
                    put(buf, ox + x * cw, oy + y * s + r, &row, style);
                }
            } else {
                block(buf, x, y, tint(c));
            }
        }
    }
    if let Some((kind, rot, px, py)) = piece {
        if let Some(gy) = ghost_y.filter(|&gy| gy != py) {
            for (x, y) in kind.data(rot).blocks(px, gy) {
                if y >= 0 {
                    for r in 0..s {
                        let style = Style::new().fg(Color::Rgb(70, 70, 85)).bg(BG);
                        put(buf, ox + x * cw, oy + y * s + r, &"░".repeat(cw as usize), style);
                    }
                }
            }
        }
        let color = cell_color(kind.color());
        for (x, y) in kind.data(rot).blocks(px, py) {
            if (0..HEIGHT as i32).contains(&y) {
                block(buf, x, y, color);
            }
        }
    }
}

/// One `2*s` by `s` tile with rounded edges where asked: half blocks on
/// the sides at any size, and on the top and bottom rows from size 2.
fn tile(s: u16, left: bool, right: bool, top: bool, bottom: bool) -> Vec<String> {
    let (s, cw) = (s as usize, 2 * s as usize);
    (0..s)
        .map(|r| {
            (0..cw)
                .map(|k| {
                    if s > 1 && top && r == 0 {
                        '▄'
                    } else if s > 1 && bottom && r == s - 1 {
                        '▀'
                    } else if left && k == 0 {
                        '▐'
                    } else if right && k == cw - 1 {
                        '▌'
                    } else {
                        '█'
                    }
                })
                .collect()
        })
        .collect()
}

/// Bugfix and Gloop boards: bugs as `}{`, capsule halves rounded at their
/// free ends, blobs joined to touching blobs of their colour, gunk grey.
#[allow(clippy::too_many_arguments)]
fn draw_duo_board(
    buf: &mut Buffer,
    field: &Field,
    mode: Mode,
    ox: i32,
    oy: i32,
    s: u16,
    dim: bool,
    pair: Option<Pair>,
    ghost: &[(i32, i32, u8)],
) {
    let mut f = field.clone();
    if let Some(p) = pair {
        for (x, y, c) in p.cells(mode) {
            if f.inside(x, y) {
                f.set(x as usize, y as usize, c);
            }
        }
    }
    let si = s as i32;
    let cw = 2 * si;
    let tint = |c: Color| if dim { Color::Rgb(45, 45, 52) } else { c };
    let at = |x: i32, y: i32| if f.inside(x, y) { f.get(x as usize, y as usize) } else { EMPTY };
    for y in 0..f.height() as i32 {
        for x in 0..f.width() as i32 {
            let c = at(x, y);
            let (px, py) = (ox + x * cw, oy + y * si);
            if c == EMPTY {
                let ghosted = ghost.iter().find(|g| (g.0, g.1) == (x, y) && pair.is_some_and(|p| !p.cells(mode).iter().any(|q| (q.0, q.1) == (x, y))));
                for r in 0..si {
                    let (row, style) = match ghosted {
                        Some(&(_, _, gc)) => ("░".repeat(cw as usize), Style::new().fg(darker(color_of(mode, gc)).max_rgb()).bg(BG)),
                        None => (
                            (0..cw).map(|k| if r == si / 2 && k == cw - 1 { '·' } else { ' ' }).collect(),
                            Style::new().fg(GRID).bg(BG),
                        ),
                    };
                    put(buf, px, py + r, &row, style);
                }
                continue;
            }
            let color = tint(color_of(mode, c));
            if mode == Mode::Bugfix && duo::is_bug(c) {
                // A bug: `}{` on a dark patch of its colour.
                for r in 0..si {
                    let mut row = vec![' '; cw as usize];
                    if r == si / 2 {
                        let mid = (cw as usize - 2) / 2;
                        row[mid] = '}';
                        row[mid + 1] = '{';
                    }
                    let style = Style::new().fg(color).bg(if dim { BG } else { darker(color) }).add_modifier(Modifier::BOLD);
                    put(buf, px, py + r, &row.into_iter().collect::<String>(), style);
                }
                continue;
            }
            if mode == Mode::Gloop && c == GUNK {
                for r in 0..si {
                    put(buf, px, py + r, &"▒".repeat(cw as usize), Style::new().fg(tint(GUNK_GREY)).bg(BG));
                }
                continue;
            }
            let (l, rt, t, b) = match mode {
                Mode::Bugfix => match duo::link_of(c) {
                    Link::Right => (true, false, true, true),
                    Link::Left => (false, true, true, true),
                    Link::Down => (true, true, true, false),
                    Link::Up => (true, true, false, true),
                    Link::None => (true, true, true, true),
                },
                _ => {
                    let same = |dx: i32, dy: i32| at(x + dx, y + dy) == c;
                    (!same(-1, 0), !same(1, 0), !same(0, -1), !same(0, 1))
                }
            };
            for (r, row) in tile(s, l, rt, t, b).into_iter().enumerate() {
                put(buf, px, py + r as i32, &row, Style::new().fg(color).bg(BG));
            }
        }
    }
}

trait MaxRgb {
    fn max_rgb(self) -> Color;
}

impl MaxRgb for Color {
    /// Ghosts in a dark colour, but never so dark they vanish.
    fn max_rgb(self) -> Color {
        match self {
            Color::Rgb(r, g, b) => Color::Rgb(r.max(50), g.max(50), b.max(55)),
            c => c,
        }
    }
}

fn draw_main(f: &mut Frame, app: &App, g: &Game, r: Rect, s: u16) {
    let p = &g.mat.slots[g.view].player;
    let border = g.fx.border_flash.map_or(GREEN, |(c, _)| c);
    let who = format!("{} {}", g.view + 1, g.mat.slots[g.view].name);
    let title = if g.watching() && p.alive { format!(" watching {who} ") } else { format!(" {who} ") };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(border))
        .title(Span::styled(title, Style::new().fg(AMBER)));
    let inner = block.inner(r);
    f.render_widget(block, r);
    let buf = f.buffer_mut();
    let (ox, oy) = (inner.x as i32, inner.y as i32);
    if p.mode != Mode::Tetrix {
        let ghost = if app.shadow { p.duo_ghost() } else { Vec::new() };
        draw_duo_board(buf, &p.field, p.mode, ox, oy, s, false, p.pair, &ghost);
        return;
    }
    let piece = p.piece.map(|a| (a.kind, a.rot, a.x, a.y));
    let ghost = if app.shadow { p.ghost_y() } else { None };
    draw_board(buf, &p.field, ox, oy, s, false, piece, ghost);
    for &(y, _) in &g.fx.row_flash {
        for k in 0..s as i32 {
            put(buf, ox, oy + y as i32 * s as i32 + k, &"█".repeat(WIDTH * 2 * s as usize), Style::new().fg(Color::White));
        }
    }
}

fn draw_opponent(f: &mut Frame, g: &Game, i: usize, r: Rect, full: bool) {
    let slot = &g.mat.slots[i];
    let p = &slot.player;
    let border = if g.fx.mini_flash[i] > 0.0 {
        RED
    } else if p.alive {
        DARK_GREEN
    } else {
        DIM
    };
    let label = if p.alive { format!(" {} {} ", i + 1, slot.name) } else { format!(" {} out ", i + 1) };
    let mut title = vec![Span::styled(label, Style::new().fg(if p.alive { AMBER } else { DIM }))];
    if slot.team != 0 {
        let ally = !g.spectator && g.mat.allies(i, g.me);
        let style = Style::new().fg(team_color(slot.team)).add_modifier(Modifier::BOLD);
        title.push(Span::styled(format!("{}{} ", team_letter(slot.team), if ally { "+" } else { "" }), style));
    }
    let block = Block::bordered()
        .border_style(Style::new().fg(border))
        .title(Line::from(title))
        .title_bottom(Line::from(Span::styled(format!(" L{} ", p.level), Style::new().fg(DIM))).right_aligned());
    let inner = block.inner(r);
    f.render_widget(block, r);
    let buf = f.buffer_mut();

    if full && p.mode != Mode::Tetrix {
        draw_duo_board(buf, &p.field, p.mode, inner.x as i32, inner.y as i32, 1, !p.alive, p.pair, &[]);
        return;
    }
    if full {
        let piece = p.piece.map(|a| (a.kind, a.rot, a.x, a.y));
        draw_board(buf, &p.field, inner.x as i32, inner.y as i32, 1, !p.alive, piece, None);
        return;
    }
    // Half-block mini: overlay the falling piece so the field feels live.
    let mut field = p.field.clone();
    if let Some(q) = p.pair {
        for (x, y, c) in q.cells(p.mode) {
            if field.inside(x, y) {
                field.set(x as usize, y as usize, c);
            }
        }
    }
    if let Some(a) = p.piece {
        for (x, y) in a.kind.data(a.rot).blocks(a.x, a.y) {
            if (0..HEIGHT as i32).contains(&y) && (0..WIDTH as i32).contains(&x) {
                field.set(x as usize, y as usize, a.kind.color());
            }
        }
    }
    let shade = |c: u8| {
        if p.alive {
            color_of(p.mode, c)
        } else if c == EMPTY {
            BG
        } else {
            Color::Rgb(45, 45, 52)
        }
    };
    for row in 0..field.height().div_ceil(2) {
        for x in 0..field.width() {
            let top = field.get(x, row * 2);
            let bot = if row * 2 + 1 < field.height() { field.get(x, row * 2 + 1) } else { EMPTY };
            put(buf, inner.x as i32 + x as i32, inner.y as i32 + row as i32, "▀", Style::new().fg(shade(top)).bg(shade(bot)));
        }
    }
}

fn draw_inventory(f: &mut Frame, p: &Player, r: Rect) {
    if p.mode != Mode::Tetrix {
        // The pair modes have no specials: show the junk on its way instead.
        let shown = (p.pending as usize).min(r.width.saturating_sub(4) as usize);
        let (glyph, color) = if p.mode == Mode::Gloop { ("●", GUNK_GREY) } else { ("▐▌", RED) };
        let per = glyph.chars().count();
        let line = Line::from(Span::styled(glyph.repeat(shown / per), Style::new().fg(color)));
        let block = Block::bordered()
            .border_style(Style::new().fg(if p.pending > 0 { RED } else { DARK_GREEN }))
            .title(Span::styled(format!(" incoming {} ", p.pending), Style::new().fg(DIM)));
        f.render_widget(Paragraph::new(line).block(block), r);
        return;
    }
    let mut spans = Vec::new();
    for (k, s) in p.inventory.iter().enumerate() {
        let style = if k == 0 {
            Style::new().fg(Color::Black).bg(Color::Rgb(235, 60, 60)).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(Color::Rgb(220, 220, 220))
        };
        spans.push(Span::styled(s.letter().to_ascii_uppercase().to_string(), style));
    }
    let cap = p.settings.special_capacity;
    let block = Block::bordered()
        .border_style(Style::new().fg(DARK_GREEN))
        .title(Span::styled(format!(" specials {}/{} ", p.inventory.len(), cap), Style::new().fg(DIM)));
    f.render_widget(Paragraph::new(Line::from(spans)).block(block), r);
}

fn draw_hud(f: &mut Frame, g: &Game, r: Rect) {
    let p = &g.mat.slots[g.view].player;
    let mut lines = vec![Line::from(Span::styled("NEXT", Style::new().fg(DIM)))];
    if g.mat.slots[g.view].owned && p.mode != Mode::Tetrix {
        lines.extend(next_pair_lines(p.mode, p.next_pair));
    } else if g.mat.slots[g.view].owned {
        lines.extend(next_piece_lines(p.next));
    } else {
        // A player on another machine: their next piece isn't sent.
        lines.extend([Line::from(""), Line::from("")]);
    }
    lines.push(Line::from(""));
    let stat = |k: &str, v: String| {
        Line::from(vec![Span::styled(format!("{k:<7}"), Style::new().fg(DIM)), Span::styled(v, Style::new().fg(GREEN))])
    };
    match p.mode {
        Mode::Tetrix => {
            lines.push(stat("level", format!("{} (speed {})", p.level, p.speed_level)));
            lines.push(stat("lines", p.lines.to_string()));
        }
        Mode::Bugfix => {
            lines.push(stat("stage", p.level.to_string()));
            lines.push(stat("bugs", format!("{} left", duo::bugs_left(&p.field))));
            lines.push(stat("fixed", p.lines.to_string()));
        }
        Mode::Gloop => {
            lines.push(stat("popped", p.lines.to_string()));
            // Best chain and score aren't sent for players on other machines.
            if g.mat.slots[g.view].owned {
                lines.push(stat("chain", format!("best {}", p.best_chain)));
                lines.push(stat("score", p.score.to_string()));
            }
        }
    }
    lines.push(stat("alive", format!("{}/{}", g.mat.alive().count(), g.mat.slots.len())));
    match g.mat.sudden_death_in() {
        Some(0) => lines.push(Line::from(vec![
            Span::styled(format!("{:<7}", "sudden"), Style::new().fg(DIM)),
            Span::styled("DEATH", Style::new().fg(RED).add_modifier(Modifier::BOLD)),
        ])),
        Some(ms) if ms <= 120_000 => {
            let secs = (ms + 999) / 1000;
            lines.push(stat("sudden", format!("in {}:{:02}", secs / 60, secs % 60)));
        }
        _ => {}
    }
    let team = g.mat.slots[g.view].team;
    if team != 0 {
        lines.push(Line::from(vec![Span::styled(format!("{:<7}", "team"), Style::new().fg(DIM)), team_span(team)]));
    }
    lines.push(Line::from(""));
    match p.inventory.front() {
        _ if p.mode != Mode::Tetrix => {}
        Some(s) => {
            let (what, color) = if s.is_defensive() {
                (format!("use on self: {}", g.view + 1), GREEN)
            } else {
                ("attack: their number".to_string(), RED)
            };
            lines.push(Line::from(Span::styled(s.name(), Style::new().fg(AMBER).add_modifier(Modifier::BOLD))));
            lines.push(Line::from(Span::styled(what, Style::new().fg(color))));
        }
        None => {
            lines.push(Line::from(Span::styled("no special", Style::new().fg(DIM))));
            lines.push(Line::from(""));
        }
    }
    lines.push(Line::from(""));
    // Newest messages last, word-wrapped to the HUD width, as many as fit.
    let room = (r.height as usize).saturating_sub(lines.len() + 2);
    let width = r.width.saturating_sub(2) as usize;
    let mut log_lines: Vec<Line> = Vec::new();
    for msg in g.mat.log.iter().rev() {
        let wrapped = wrap(msg, width);
        if log_lines.len() + wrapped.len() > room {
            break;
        }
        // Partyline lines stand out from the match's own messages.
        let color = if msg.starts_with('<') { CHAT } else { Color::Rgb(160, 160, 170) };
        log_lines.splice(0..0, wrapped.into_iter().map(|l| Line::from(Span::styled(l, Style::new().fg(color)))));
    }
    lines.extend(log_lines);
    let block = Block::bordered().border_style(Style::new().fg(DARK_GREEN));
    f.render_widget(Paragraph::new(lines).block(block), r);
}

/// Greedy word wrap; continuation lines are indented two spaces so
/// separate messages stay distinguishable.
fn wrap(msg: &str, width: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in msg.split_whitespace() {
        let indent = if out.is_empty() { 0 } else { 2 };
        if !cur.is_empty() && indent + cur.chars().count() + 1 + word.chars().count() > width {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out.into_iter().enumerate().map(|(k, l)| if k == 0 { l } else { format!("  {l}") }).collect()
}

fn next_pair_lines(mode: Mode, (a, b): (u8, u8)) -> Vec<Line<'static>> {
    let cell = |c: u8| match mode {
        Mode::Bugfix => Span::styled("██", Style::new().fg(color_of(mode, duo::HALF | c))),
        _ => Span::styled("▐▌", Style::new().fg(color_of(mode, c))),
    };
    match mode {
        Mode::Bugfix => vec![Line::from(vec![Span::raw("  "), cell(a), cell(b)]), Line::from("")],
        _ => vec![Line::from(vec![Span::raw("  "), cell(b)]), Line::from(vec![Span::raw("  "), cell(a)])],
    }
}

fn next_piece_lines(kind: PieceKind) -> Vec<Line<'static>> {
    let d = kind.data(0);
    let color = cell_color(kind.color());
    (d.top..=d.bottom)
        .map(|y| {
            let s: String =
                (0..4).map(|x| if d.cells[y as usize][x] { "██" } else { "  " }).collect::<Vec<_>>().concat();
            Line::from(Span::styled(format!("  {s}"), Style::new().fg(color)))
        })
        .chain(std::iter::repeat(Line::from("")).take(2 - (d.bottom - d.top).min(1) as usize))
        .collect()
}

fn popup(f: &mut Frame, area: Rect, title: &str, lines: Vec<Line>, w: u16, h: u16) {
    let r = centered(area, w, h + 2);
    f.render_widget(Clear, r);
    let block = Block::bordered()
        .border_type(BorderType::Double)
        .border_style(Style::new().fg(AMBER))
        .title(Span::styled(title.to_string(), Style::new().fg(AMBER)))
        .style(Style::new().bg(BG));
    f.render_widget(Paragraph::new(lines).block(block), r);
}

fn draw_game_over(f: &mut Frame, app: &App, g: &Game, area: Rect) {
    let o = g.mat.outcome.as_ref().unwrap();
    let mut lines = Vec::new();
    let headline = match o.winner {
        Some(_) if o.team != 0 && !g.spectator && o.team == g.mat.slots[g.me].team => {
            format!("Team {} wins! (yours)", team_letter(o.team))
        }
        Some(_) if o.team != 0 => format!("Team {} wins", team_letter(o.team)),
        Some(w) if w == g.me && !g.spectator => "You win!".to_string(),
        Some(w) => format!("{} wins", g.mat.slots[w].name),
        None => format!("Game over: {} lines", g.mat.slots[g.me].player.lines),
    };
    lines.push(Line::from(Span::styled(headline, Style::new().fg(AMBER).add_modifier(Modifier::BOLD))));
    lines.push(Line::from(""));
    if !app.winlist.is_empty() {
        lines.push(Line::from(Span::styled("Winlist (3/2/1 points)", Style::new().fg(DIM))));
        for (name, pts) in app.winlist.iter().take(6) {
            lines.push(Line::from(Span::styled(format!("  {pts:>3}  {name}"), Style::new().fg(GREEN))));
        }
        lines.push(Line::from(""));
    }
    let keys = if !g.networked {
        "Enter: next round   q: menu"
    } else if g.is_host {
        "Enter: next round   l: lobby"
    } else {
        "waiting for the host   q: lobby"
    };
    lines.push(Line::from(Span::styled(keys, Style::new().fg(DIM))));
    let h = lines.len() as u16;
    popup(f, area, " Round over ", lines, 36, h);
}

fn draw_help(f: &mut Frame, area: Rect) {
    let k = |key: &str, what: &str| {
        Line::from(vec![Span::styled(format!("{key:<14}"), Style::new().fg(AMBER)), Span::raw(what.to_string())])
    };
    let mut lines = vec![
        k("Left / Right", "move"),
        k("Up  x", "rotate clockwise"),
        k("z", "rotate counter-clockwise"),
        k("Down", "soft drop"),
        k("Space", "hard drop"),
        k("1-6", "Tetrix: use front special on player N"),
        k("d", "Tetrix: discard front special"),
        k("s", "toggle piece shadow"),
        k("p", "pause (solo only)"),
        k("t", "talk (network games)"),
        k("Left / Right", "when out: who to watch"),
        k("q  Esc", "leave"),
        Line::from(""),
    ];
    for s in Special::ALL {
        let tag = if s.is_defensive() { "self" } else { "attack" };
        lines.push(Line::from(vec![
            Span::styled(format!(" {} ", s.letter().to_ascii_uppercase()), Style::new().fg(Color::Black).bg(Color::Rgb(235, 235, 235))),
            Span::raw(format!(" {:<15}", s.name())),
            Span::styled(tag, Style::new().fg(if s.is_defensive() { GREEN } else { RED })),
        ]));
    }
    let h = lines.len() as u16;
    popup(f, area, " Keys & specials (? closes) ", lines, 46, h);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_grows_with_the_terminal() {
        let small = Layout::fit(Rect::new(0, 0, 100, 30), 5, Mode::Tetrix).unwrap();
        assert_eq!((small.s, small.full), (1, false));
        let big = Layout::fit(Rect::new(0, 0, 175, 52), 5, Mode::Tetrix).unwrap();
        assert!(big.s >= 2, "{big:?}");
        let huge = Layout::fit(Rect::new(0, 0, 260, 75), 5, Mode::Tetrix).unwrap();
        assert_eq!(huge.s, 3, "{huge:?}");
        assert!(Layout::fit(Rect::new(0, 0, 60, 20), 5, Mode::Tetrix).is_none());
        // The smaller boards of the pair modes get bigger cells in the same room.
        let gloop = Layout::fit(Rect::new(0, 0, 175, 52), 5, Mode::Gloop).unwrap();
        assert!(gloop.s > big.s, "{gloop:?}");
        assert!(Layout::fit(Rect::new(0, 0, 100, 30), 5, Mode::Bugfix).is_some());
    }
}
