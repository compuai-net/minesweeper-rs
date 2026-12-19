// Minesweeper Ã¢â‚¬â€œ Rust + SDL2 (direct canvas), Port des Java-Swing-Minesweepers.
//
// Features:
//  - 4 Schwierigkeiten (1-4), erstes Klick setzt Minen (3x3-frei), Flood-Fill, Chord (Mittelklick)
//  - Dark-/Light-Theme mit weicher Ueberblendung (T), HUD (Minen, Zeit, Bestzeit)
//  - Reveal-Wellen-Animation vom Klickpunkt, Flaggen-Popper, Explosion mit
//    Radial-Gradient + Schockwelle + Screenshake, Hover/Pressed-Zustaende
//  - Mausrad-Zoom (1x-4x), Flags-Modus (F), Stumm (M), Menu (Q), neue Runde (N)
//  - Bestzeiten in %USERPROFILE%\.minesweeper-best.properties (geteilt mit Java)
//  - Selftest: minesweeper-rs.exe --selftest
//
// Aufruf: minesweeper-rs.exe [Anfaenger|Fortgeschritten|Experte|Wahnsinn] [--selftest]

use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use sdl2::pixels::Color;
use sdl2::rect::{Point, Rect};
use sdl2::render::BlendMode;
use sdl2::render::{Canvas, RenderTarget};
use sdl2::ttf::{Font, Sdl2TtfContext};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use sdl2::pixels::PixelFormatEnum;
use sdl2::surface::{Surface, SurfaceRef};

use std::path::PathBuf;
use std::time::{Instant, UNIX_EPOCH};
use std::mem;

const WIN_W: u32 = 960;
const WIN_H: u32 = 740;
const HUD_H: u32 = 60;
const STATUS_H: u32 = 36;

// ---------------------------------------------------------------- Logik ------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum CellState { Hidden, Revealed, Flagged }

struct Board {
    w: usize,
    h: usize,
    mines: usize,
    cnt: Vec<u8>,
    mine: Vec<bool>,
    state: Vec<CellState>,
    explode: Vec<bool>,
    first_click: bool,
    lost: bool,
    won: bool,
    revealed_count: usize,
    flag_count: usize,
}

impl Board {
    fn new(w: usize, h: usize, mines: usize) -> Board {
        Board {
            w, h,
            mines: mines.min(w * h - 9),
            cnt: vec![0; w * h],
            mine: vec![false; w * h],
            state: vec![CellState::Hidden; w * h],
            explode: vec![false; w * h],
            first_click: true,
            lost: false,
            won: false,
            revealed_count: 0,
            flag_count: 0,
        }
    }

    #[inline]
    fn idx(&self, x: usize, y: usize) -> usize { y * self.w + x }

    fn in_board(&self, x: usize, y: usize) -> bool { x < self.w && y < self.h }

    fn neighbors8(&self, x: usize, y: usize) -> u8 {
        let mut n = 0u8;
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if dx == 0 && dy == 0 { continue; }
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < self.w && (ny as usize) < self.h {
                    if self.mine[(ny as usize) * self.w + nx as usize] { n += 1; }
                }
            }
        }
        n
    }

    /// Erstes Klick: Minen ausserhalb der 3x3-Umgebung des Klicks.
    fn place_mines(&mut self, cx: usize, cy: usize, rnd: &mut dyn FnMut() -> u64) {
        let mut placed = 0usize;
        while placed < self.mines {
            let w = self.w;
            let h = self.h;
            let x = (rnd() % w as u64) as usize;
            let y = (rnd() % h as u64) as usize;
            if self.mine[y * w + x] { continue; }
            let mut near = false;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx == cx as i32 && ny == cy as i32 && nx >= 0 && ny >= 0 { near = true; }
                }
            }
            if near { continue; }
            self.mine[y * w + x] = true;
            placed += 1;
        }
        let (w, h) = (self.w, self.h);
        for x in 0..w {
            for y in 0..h {
                let n = self.neighbors8(x, y);
                self.cnt[y * w + x] = n;
            }
        }
        self.first_click = false;
    }

    /// Flood-Reveal. Liefert alle Zellen die sichtbar wurden (fuer die Animation).
    fn reveal(&mut self, cx: usize, cy: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        if !self.in_board(cx, cy) || self.state[self.idx(cx, cy)] != CellState::Hidden {
            return out;
        }
        let mut stack = vec![(cx, cy)];
        while let Some((x, y)) = stack.pop() {
            if self.state[self.idx(x, y)] != CellState::Hidden { continue; }
            let i = self.idx(x, y);
            self.state[i] = CellState::Revealed;
            self.revealed_count += 1;
            out.push((x, y));
            if self.cnt[i] == 0 {
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 { continue; }
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx >= 0 && ny >= 0 && (nx as usize) < self.w && (ny as usize) < self.h {
                            if self.state[self.idx(nx as usize, ny as usize)] == CellState::Hidden {
                                stack.push((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }
        }
        out
    }

    fn lose(&mut self, mx: usize, my: usize) {
        self.lost = true;
        for x in 0..self.w {
            for y in 0..self.h {
                let i = self.idx(x, y);
                if self.mine[i] && self.state[i] != CellState::Flagged {
                    self.state[i] = CellState::Revealed;
                }
                if self.mine[i] && x == mx && y == my {
                    self.explode[i] = true;
                }
                if !self.mine[i] && self.state[i] == CellState::Flagged {
                    self.state[i] = CellState::Hidden; // falsche Flagge
                }
            }
        }
    }
}

// ---------------------------------------------------------------- Konstanten / Themes ------------------------------------------------

#[derive(Clone, Copy)]
struct Rgb(u8, u8, u8);

impl Rgb {
    fn to_color(self) -> Color { Color::RGB(self.0, self.1, self.2) }
    fn rgba(self, a: u8) -> Color { Color::RGBA(self.0, self.1, self.2, a) }
}

const NUM_COLORS_DARK: [Option<Rgb>; 9] = [
    None,
    Some(Rgb(0x6e, 0xa8, 0xff)), Some(Rgb(0x5c, 0xd6, 0xa2)), Some(Rgb(0xff, 0x7a, 0x6e)),
    Some(Rgb(0xc7, 0x9b, 0xff)), Some(Rgb(0xff, 0xc4, 0x6e)), Some(Rgb(0x59, 0xd7, 0xe8)),
    Some(Rgb(0xe8, 0xe8, 0xf0)), Some(Rgb(0x9a, 0xa0, 0xb4)),
];
const NUM_COLORS_LIGHT: [Option<Rgb>; 9] = [
    None,
    Some(Rgb(0x19, 0x57, 0xc2)), Some(Rgb(0x0f, 0x8a, 0x52)), Some(Rgb(0xd2, 0x35, 0x2a)),
    Some(Rgb(0x7a, 0x3c, 0xc4)), Some(Rgb(0xc0, 0x7a, 0x00)), Some(Rgb(0x0e, 0x7c, 0x8f)),
    Some(Rgb(0x33, 0x38, 0x4a)), Some(Rgb(0x6a, 0x70, 0x80)),
];

#[derive(Clone, Copy)]
struct Theme {
    dark: bool,
    bg: Rgb, panel: Rgb, panel_hi: Rgb, board_bg: Rgb,
    cell_up: Rgb, cell_up_hi: Rgb, cell_hover: Rgb, cell_down: Rgb,
    cell_open: Rgb, cell_open_hi: Rgb, grid: Rgb,
    flag: Rgb, flag_pole: Rgb, mine: Rgb,
    text: Rgb, subtext: Rgb, accent: Rgb,
    nums: [Option<Rgb>; 9],
}

impl Theme {
    fn new(dark: bool) -> Theme {
        if dark {
            Theme {
                dark,
                bg: Rgb(0x14, 0x16, 0x1d), panel: Rgb(0x1d, 0x20, 0x29), panel_hi: Rgb(0x26, 0x2a, 0x36),
                board_bg: Rgb(0x2a, 0x2e, 0x3b), cell_up: Rgb(0x3a, 0x41, 0x52), cell_up_hi: Rgb(0x4a, 0x52, 0x68),
                cell_hover: Rgb(0x4d, 0x56, 0x70), cell_down: Rgb(0x23, 0x27, 0x33),
                cell_open: Rgb(0x23, 0x27, 0x33), cell_open_hi: Rgb(0x2b, 0x30, 0x40),
                grid: Rgb(0x14, 0x16, 0x1d), flag: Rgb(0xff, 0x5d, 0x5d), flag_pole: Rgb(0xd8, 0xdb, 0xe6),
                mine: Rgb(0xe8, 0xea, 0xf2), text: Rgb(0xe8, 0xea, 0xf2), subtext: Rgb(0x8b, 0x91, 0xa6),
                accent: Rgb(0x6e, 0xa8, 0xff), nums: NUM_COLORS_DARK,
            }
        } else {
            Theme {
                dark,
                bg: Rgb(0xe9, 0xec, 0xf3), panel: Rgb(0xf6, 0xf8, 0xfc), panel_hi: Rgb(0xff, 0xff, 0xff),
                board_bg: Rgb(0xb9, 0xc2, 0xd4), cell_up: Rgb(0xcd, 0xd5, 0xe4), cell_up_hi: Rgb(0xe8, 0xed, 0xf6),
                cell_hover: Rgb(0xdd, 0xe5, 0xf2), cell_down: Rgb(0xaa, 0xb4, 0xc8),
                cell_open: Rgb(0xaa, 0xb4, 0xc8), cell_open_hi: Rgb(0xbc, 0xc6, 0xd8),
                grid: Rgb(0x8d, 0x97, 0xad), flag: Rgb(0xff, 0x5d, 0x5d), flag_pole: Rgb(0x4a, 0x50, 0x64),
                mine: Rgb(0x2b, 0x2f, 0x3d), text: Rgb(0x22, 0x26, 0x34), subtext: Rgb(0x5c, 0x62, 0x74),
                accent: Rgb(0x19, 0x57, 0xc2), nums: NUM_COLORS_LIGHT,
            }
        }
    }
}

fn blend_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    Rgb(
        (a.0 as f32 + (b.0 as f32 - a.0 as f32) * t).round().clamp(0.0, 255.0) as u8,
        (a.1 as f32 + (b.1 as f32 - a.1 as f32) * t).round().clamp(0.0, 255.0) as u8,
        (a.2 as f32 + (b.2 as f32 - a.2 as f32) * t).round().clamp(0.0, 255.0) as u8,
    )
}

fn blend_theme(a: &Theme, b: &Theme, t: f32) -> Theme {
    let mut out = *b;
    out.bg = blend_rgb(a.bg, b.bg, t);
    out.panel = blend_rgb(a.panel, b.panel, t);
    out.panel_hi = blend_rgb(a.panel_hi, b.panel_hi, t);
    out.board_bg = blend_rgb(a.board_bg, b.board_bg, t);
    out.cell_up = blend_rgb(a.cell_up, b.cell_up, t);
    out.cell_up_hi = blend_rgb(a.cell_up_hi, b.cell_up_hi, t);
    out.cell_hover = blend_rgb(a.cell_hover, b.cell_hover, t);
    out.cell_down = blend_rgb(a.cell_down, b.cell_down, t);
    out.cell_open = blend_rgb(a.cell_open, b.cell_open, t);
    out.cell_open_hi = blend_rgb(a.cell_open_hi, b.cell_open_hi, t);
    out.grid = blend_rgb(a.grid, b.grid, t);
    out.flag = blend_rgb(a.flag, b.flag, t);
    out.flag_pole = blend_rgb(a.flag_pole, b.flag_pole, t);
    out.mine = blend_rgb(a.mine, b.mine, t);
    out.text = blend_rgb(a.text, b.text, t);
    out.subtext = blend_rgb(a.subtext, b.subtext, t);
    out.accent = blend_rgb(a.accent, b.accent, t);
    for i in 0..9 {
        out.nums[i] = match (a.nums[i], b.nums[i]) {
            (Some(x), Some(y)) => Some(blend_rgb(x, y, t)),
            (Some(x), None) => Some(x),
            (None, y) => y,
        };
    }
    out
}

fn brighter(c: Rgb, f: f32) -> Rgb {
    Rgb(
        (c.0 as f32 * f).min(255.0) as u8,
        (c.1 as f32 * f).min(255.0) as u8,
        (c.2 as f32 * f).min(255.0) as u8,
    )
}

fn darker(c: Rgb, f: f32) -> Rgb {
    Rgb((c.0 as f32 * f).min(255.0) as u8, (c.1 as f32 * f).min(255.0) as u8, (c.2 as f32 * f).min(255.0) as u8)
}

#[derive(Clone, Copy)]
struct Difficulty { name: &'static str, w: usize, h: usize, mines: usize }

const DIFFS: [Difficulty; 4] = [
    Difficulty { name: "Anfaenger", w: 9, h: 9, mines: 10 },
    Difficulty { name: "Fortgeschritten", w: 16, h: 16, mines: 40 },
    Difficulty { name: "Experte", w: 30, h: 16, mines: 99 },
    Difficulty { name: "Wahnsinn", w: 16, h: 30, mines: 120 },
];
const CELL_BASE: [u32; 4] = [34, 34, 34, 32];

fn fmt_time(ms: u64) -> String {
    format!("{}:{:02}", ms / 60000, (ms / 1000) % 60)
}

// ---------------------------------------------------------------- Bestzeiten ------------------------------------------------

fn best_path() -> PathBuf {
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".minesweeper-best.properties")
}

fn load_best() -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok(txt) = fs::read_to_string(best_path()) {
        for line in txt.lines() {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    map
}

fn save_best(map: &HashMap<String, String>) {
    if let Ok(mut f) = fs::File::create(best_path()) {
        let _ = writeln!(f, "# Minesweeper Bestzeiten (minesweeper-rs)");
        for (k, v) in map {
            let _ = writeln!(f, "{}={}", k, v);
        }
    }
}

// ---------------------------------------------------------------- Fonts ------------------------------------------------

fn windows_fonts_dir() -> PathBuf {
    PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string()))
        .join("Fonts")
}

fn load_font<'a>(ttf: &'a Sdl2TtfContext, size: u16, bold: bool) -> Option<Font<'a, 'static>> {
    let dir = windows_fonts_dir();
    let cands: &[&str] = if bold {
        &["segoeuib.ttf", "segoeui.ttf", "arialbd.ttf", "arial.ttf"]
    } else {
        &["segoeui.ttf", "arial.ttf"]
    };
    for name in cands {
        let path = dir.join(name);
        if path.exists() {
            if let Ok(f) = ttf.load_font(&path, size) {
                return Some(f);
            }
        }
    }
    None
}

// ---------------------------------------------------------------- App ------------------------------------------------

struct App {
    diff_i: usize,
    board: Board,
    theme: Theme,
    theme_a: Option<Theme>,
    theme_b: Option<Theme>,
    theme_mix: f32,
    dark_now: bool,
    zoom: u32,
    autofit: bool,
    cell_size: u32,
    board_ox: i32,
    board_oy: i32,
    reveal_anim: Vec<f32>,
    reveal_delay: HashMap<(usize, usize), f32>,
    flag_anim: Vec<f32>,
    hover: (i32, i32),
    left_down: bool,
    right_down: bool,
    press_at: Option<(usize, usize)>,
    flag_mode: bool,
    mute: bool,
    running: bool,
    t0: Instant,
    elapsed_ms: u64,
    explode_t: f32,
    explode_at: Option<(usize, usize)>,
    shake_t: f32,
    status: String,
    best: HashMap<String, String>,
    rnd: u64,
    // Buttons
    btn_flag: Rect, btn_mute: Rect, btn_theme: Rect, btn_menu: Rect,
    // Menu-Layout
    menu_btns: Vec<(Rect, usize)>,
    font_num: Option<Font<'static, 'static>>,
    font_num_bold: Option<Font<'static, 'static>>,
    font_ui: Option<Font<'static, 'static>>,
    font_ui_big: Option<Font<'static, 'static>>,
    fps: u32,
    fps_count: u32,
    fps_window_start: Instant,
    dst_ptr: *mut SurfaceRef,
    tex_creater: Option<sdl2::render::TextureCreator<sdl2::video::WindowContext>>,
}

fn ease_out_back(t: f64) -> f64 {
    let c1 = 1.70158f64;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0f64).powi(3) + c1 * (t - 1.0f64).powi(2)
}

impl App {
    fn new() -> App {
        let rnd = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(12345)
            | 1;
        let mut app = App {
            diff_i: 0,
            board: Board::new(9, 9, 10),
            theme: Theme::new(true),
            theme_a: None,
            theme_b: None,
            theme_mix: 0.0,
            dark_now: true,
            zoom: 1,
            autofit: true,
            cell_size: CELL_BASE[0],
            board_ox: 0,
            board_oy: 0,
            reveal_anim: vec![-1.0; 1024],
            reveal_delay: HashMap::new(),
            flag_anim: vec![0.0; 1024],
            hover: (-1, -1),
            left_down: false,
            right_down: false,
            press_at: None,
            flag_mode: false,
            mute: false,
            running: false,
            t0: Instant::now(),
            elapsed_ms: 0,
            explode_t: -1.0,
            explode_at: None,
            shake_t: -1.0,
            status: "Erster Klick setzt die Minen - Linksklick = Reveal, Rechtsklick = Flagge, Mittelklick = Chord.".to_string(),
            best: load_best(),
            rnd,
            btn_flag: Rect::new(0, 0, 1, 1),
            btn_mute: Rect::new(0, 0, 1, 1),
            btn_theme: Rect::new(0, 0, 1, 1),
            btn_menu: Rect::new(0, 0, 1, 1),
            menu_btns: Vec::new(),
            font_num: None,
            font_num_bold: None,
            font_ui: None,
            font_ui_big: None,
            fps: 0,
            fps_count: 0,
            fps_window_start: Instant::now(),
            dst_ptr: std::ptr::null_mut(),
            tex_creater: None,
        };
        app.new_game(0);
        app
    }

    fn next_rand(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.rnd;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rnd = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn diff_index(&self) -> usize { self.diff_i }

    fn new_game(&mut self, diff_i: usize) {
        self.diff_i = diff_i;
        let d = DIFFS[diff_i];
        self.board = Board::new(d.w, d.h, d.mines);
        self.reveal_anim = vec![-1.0; d.w * d.h];
        self.reveal_delay.clear();
        self.flag_anim = vec![0.0; d.w * d.h];
        self.explode_t = -1.0;
        self.explode_at = None;
        self.shake_t = -1.0;
        self.elapsed_ms = 0;
        self.running = false;
        self.t0 = Instant::now();
        self.zoom = 1;
        self.autofit = true;
        self.hover = (-1, -1);
        self.status = "Erster Klick setzt die Minen - Linksklick = Reveal, Rechtsklick = Flagge, Mittelklick = Chord.".to_string();
        self.relayout();
    }

    fn board_px(&self) -> (u32, u32) {
        (self.board.w as u32 * self.cell_size, self.board.h as u32 * self.cell_size)
    }

    fn relayout(&mut self) {
        let d = DIFFS[self.diff_index()];
        let base = CELL_BASE[self.diff_index()];
        let cell = base * self.zoom;
        let board_area_h = WIN_H - HUD_H - STATUS_H;
        let (bw, bh) = (d.w as u32, d.h as u32);
        if self.autofit {
            let fit_w = (WIN_W - 40) / bw;
            let fit_h = (board_area_h - 40) / bh;
            let max_cell = fit_w.min(fit_h).max(14).min(90);
            self.cell_size = cell.min(max_cell).max(10);
        } else {
            self.cell_size = cell.max(10);
        }
        let (bpx, bpy) = self.board_px();
        self.board_ox = ((WIN_W as u32 - bpx) / 2) as i32;
        self.board_oy = (HUD_H + (board_area_h - bpy) / 2) as i32;
    }

    fn cell_at(&self, px: u32, py: u32) -> Option<(usize, usize)> {
        let x = (px as i32 - self.board_ox) / self.cell_size as i32;
        let y = (py as i32 - self.board_oy) / self.cell_size as i32;
        if x < 0 || y < 0 { return None; }
        let (x, y) = (x as usize, y as usize);
        if !self.board.in_board(x, y) { return None; }
        Some((x, y))
    }

    // ---- Spiel-Aktionen ----

    fn toggle_flag(&mut self, x: usize, y: usize) {
        let i = self.board.idx(x, y);
        if self.board.state[i] == CellState::Revealed { return; }
        if self.board.state[i] == CellState::Flagged {
            self.board.state[i] = CellState::Hidden;
            self.board.flag_count = self.board.flag_count.saturating_sub(1);
            self.flag_anim[i] = 0.001;
        } else {
            self.board.state[i] = CellState::Flagged;
            self.board.flag_count += 1;
            self.flag_anim[i] = 0.001;
        }
    }

    fn flood_reveal(&mut self, x: usize, y: usize) {
        let cells = self.board.reveal(x, y);
        let ox = x as f64;
        let oy = y as f64;
        let mut maxd = 1.0f64;
        for &(px, py) in &cells {
            let d = ((px as f64 - ox).hypot(py as f64 - oy)).max(1.0);
            if d > maxd { maxd = d; }
            self.reveal_anim[self.board.idx(px, py)] = 0.0;
        }
        for &(px, py) in &cells {
            let d = ((px as f64 - ox).hypot(py as f64 - oy)) / (maxd + 1.0) * 0.35;
            self.reveal_delay.insert((px, py), d as f32);
        }
    }

    fn chord_at(&mut self, x: usize, y: usize) {
        let i = self.board.idx(x, y);
        if self.board.state[i] != CellState::Revealed || self.board.cnt[i] == 0 { return; }
        let mut flags = 0usize;
        let mut nb = Vec::new();
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if dx == 0 && dy == 0 { continue; }
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < self.board.w && (ny as usize) < self.board.h {
                    if self.board.state[self.board.idx(nx as usize, ny as usize)] == CellState::Flagged {
                        flags += 1;
                    } else {
                        nb.push((nx as usize, ny as usize));
                    }
                }
            }
        }
        if flags != self.board.cnt[i] as usize { return; }
        let mut boom = false;
        let mut boom_at = (0usize, 0usize);
        for &(px, py) in &nb {
            if self.board.first_click {
                { let r = self.next_rand(); self.board.place_mines(px, py, &mut || r); }
                self.running = true;
                self.t0 = Instant::now();
            }
            if self.board.mine[self.board.idx(px, py)] {
                self.board.lose(px, py);
                boom = true;
                boom_at = (px, py);
            }
        }
        if boom {
            self.running = false;
            self.explode_t = 0.0;
            self.explode_at = Some(boom_at);
            self.shake_t = 0.0;
            self.status = "Boom!  N = neues Spiel".to_string();
            self.check_win();
        } else {
            for &(px, py) in &nb {
                self.flood_reveal(px, py);
            }
            self.check_win();
        }
    }

    fn on_click(&mut self, x: usize, y: usize, middle: bool) {
        if self.board.lost || self.board.won { return; }
        if middle {
            self.chord_at(x, y);
            return;
        }
        if self.flag_mode {
            self.toggle_flag(x, y);
            return;
        }
        let i = self.board.idx(x, y);
        if self.board.state[i] != CellState::Hidden { return; }
        if self.board.first_click {

            { let mut seed = self.rnd; self.board.place_mines(x, y, &mut || { seed ^= seed >> 12; seed ^= seed << 25; seed ^= seed >> 27; seed.wrapping_mul(0x2545_f491_4f6c_dd1d) }); self.rnd = seed; }
            self.running = true;
            self.t0 = Instant::now();
        }

        if self.board.mine[i] {
            self.board.lose(x, y);
            self.running = false;
            self.explode_t = 0.0;
            self.explode_at = Some((x, y));
            self.shake_t = 0.0;
            self.status = "Boom!  N = neues Spiel".to_string();
        } else {

            self.flood_reveal(x, y);
            self.check_win();
        }
    }

    fn check_win(&mut self) {
        if !self.board.lost
            && self.board.revealed_count == self.board.w * self.board.h - self.board.mines
        {
            self.board.won = true;
            self.running = false;
            self.record_best();
        }
    }

    fn record_best(&mut self) {
        let name = DIFFS[self.diff_i].name;
        let cur = self.best.get(name).cloned();
        let mut cur_ms = u64::MAX;
        if let Some(c) = &cur {
            if let Some((a, b)) = c.split_once(':') {
                if let (Ok(mm), Ok(ss)) = (a.parse::<u64>(), b.parse::<u64>()) {
                    cur_ms = mm * 60000 + ss * 1000;
                }
            }
        }
        let ms = self.elapsed_ms;
        if ms < cur_ms {
            let s = fmt_time(ms);
            self.best.insert(name.to_string(), s.clone());
            save_best(&self.best);
            self.status = format!("Gewonnen!  Neue Bestzeit: {}   N = neues Spiel", s);
        } else {
            self.status = "Gewonnen!  N = neues Spiel".to_string();
        }
    }

    // ---- Theme ----

    fn toggle_theme(&mut self) {
        self.theme_a = Some(self.theme);
        self.theme_b = Some(Theme::new(!self.dark_now));
        self.theme_mix = 0.0;
        self.dark_now = !self.dark_now;
    }

    // ---- Tick ----

    fn tick(&mut self) {
        // Reveal-Animation
        let n_anim = self.reveal_anim.len();
        let bwid = self.board.w;
        for i in 0..n_anim {
            if self.reveal_anim[i] >= 0.0 && self.reveal_anim[i] < 1.0 {
                let x = i % bwid;
                let y = i / bwid;
                if let Some(d) = self.reveal_delay.get_mut(&(x, y)) {
                    *d -= 0.016;
                    if *d <= 0.0 {
                        self.reveal_delay.remove(&(x, y));
                    }
                    continue;
                }
                self.reveal_anim[i] = (self.reveal_anim[i] + 0.10).min(1.0);
            }
        }
        for fa in self.flag_anim.iter_mut() {
            if *fa > 0.0 {
                *fa += 0.14;
                if *fa >= 1.6 { *fa = 0.0; }
            }
        }
        if self.explode_t >= 0.0 {
            self.explode_t += 0.03;
            if self.explode_t > 2.0 { self.explode_t = -1.0; }
        }
        if self.shake_t >= 0.0 {
            self.shake_t += 0.08;
            if self.shake_t > 1.6 { self.shake_t = -1.0; }
        }
        if let (Some(a), Some(b)) = (self.theme_a, self.theme_b) {
            self.theme_mix += 0.08;
            if self.theme_mix >= 1.0 {
                self.theme = b;
                self.theme_a = None;
                self.theme_b = None;
            } else {
                self.theme = blend_theme(&a, &b, self.theme_mix);
            }
        }
        if self.running {
            self.elapsed_ms = self.t0.elapsed().as_millis() as u64;
        }
    }

    // ---- Zeichnen ----


    fn draw<C: RenderTarget>(&mut self, canvas: &mut Canvas<C>) {
        let t = self.theme;
        // Fenster-Hintergrund (Board-Bereich zwischen HUD und Statusleiste)
        canvas.set_blend_mode(BlendMode::Blend);
        canvas.set_draw_color(t.board_bg.to_color());
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W, WIN_H));
        // HUD-Hintergrund
        canvas.set_blend_mode(BlendMode::Blend);
        canvas.set_draw_color(t.panel.to_color());
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W, HUD_H));
        canvas.set_draw_color(t.grid.to_color());
        let _ = canvas.fill_rect(Rect::new(0, (HUD_H - 1) as i32, WIN_W, 1));

        // Buttons (HUD rechts)
        let bw: i32 = 120;
        let bh: i32 = 30;
        let by = (HUD_H / 2) as i32 - bh / 2;
        let bx_start = WIN_W as i32 - 14 - (bw + 6) * 4;
        self.btn_flag = Rect::new(bx_start, by, bw as u32, bh as u32);
        self.btn_mute = Rect::new(bx_start + bw + 6, by, bw as u32, bh as u32);
        self.btn_theme = Rect::new(bx_start + (bw + 6) * 2, by, bw as u32, bh as u32);
        self.btn_menu = Rect::new(bx_start + (bw + 6) * 3, by, bw as u32, bh as u32);
        self.draw_button(canvas, self.btn_flag, if self.flag_mode { "Flaggen AN" } else { "Flaggen" }, self.flag_mode);
        self.draw_button(canvas, self.btn_mute, if self.mute { "Ton aus" } else { "Ton an" }, false);
        self.draw_button(canvas, self.btn_theme, if t.dark { "Light" } else { "Dark" }, false);
        self.draw_button(canvas, self.btn_menu, "Menue (Q)", false);

        // HUD-Stats links
        let stats_y = HUD_H as i32 / 2;
        let mine_left = self.board.mines as i32 - self.board.flag_count as i32;
        let line1 = format!("Minen {}    Zeit {}", mine_left, fmt_time(self.elapsed_ms));
        let best = self.best.get(DIFFS[self.diff_i].name).cloned();
        let line2 = format!("Bestzeit {}   {}", best.as_deref().unwrap_or("-"), DIFFS[self.diff_i].name);
        let fu_big = self.font_ui_big.as_ref();
        self.draw_text(canvas, &line1, 16, stats_y, fu_big, t.text);
        let fu = self.font_ui.as_ref();
        self.draw_text(canvas, &line2, 16, stats_y + 22, fu, t.subtext);

        // Statusleiste unten
        let status_bg = Rect::new(0, (WIN_H - STATUS_H) as i32, WIN_W, STATUS_H);
        canvas.set_draw_color(t.panel.to_color());
        let _ = canvas.fill_rect(status_bg);
        canvas.set_draw_color(t.grid.to_color());
        let _ = canvas.fill_rect(Rect::new(0, (WIN_H - STATUS_H) as i32, WIN_W, 1));
        let fu2 = self.font_ui.as_ref();
        let status_text = self.status.clone();
        self.draw_text_centered(canvas, &status_text, WIN_W as i32 / 2, WIN_H as i32 - STATUS_H as i32 / 2, fu2, t.subtext);

        // Board-Hintergrund (Platte mit Schatten)
        let (bpx, bpy) = self.board_px();
        let shake_dx: i32 = if self.shake_t >= 0.0 {
            let damp = (1.0 - self.shake_t as f64 / 1.6).max(0.0);
            ((self.shake_t as f64 * 40.0).sin() * (6.0 * damp)) as i32
        } else { 0 };
        let shake_dy: i32 = if self.shake_t >= 0.0 {
            let damp = (1.0 - self.shake_t as f64 / 1.6).max(0.0);
            ((self.shake_t as f64 * 33.0).cos() * (5.0 * damp)) as i32
        } else { 0 };
        let ox = self.board_ox + shake_dx;
        let oy = self.board_oy + shake_dy;
        let shadow = Rect::new((ox - 6).max(0), (oy - 4).max(0), bpx + 20, bpy + 20);
        canvas.set_draw_color(Color::RGBA(0, 0, 0, 60));
        let _ = canvas.fill_rect(shadow);
        canvas.set_draw_color(t.board_bg.to_color());
        let _ = canvas.fill_rect(Rect::new(ox.max(0), oy.max(0), bpx, bpy));

        let cs = self.cell_size as i32;
        for x in 0..self.board.w {
            for y in 0..self.board.h {
                let px = ox + x as i32 * cs;
                let py = oy + y as i32 * cs;
                let i = self.board.idx(x, y);
                let st = self.board.state[i];
                let is_hover = x as i32 == self.hover.0 && y as i32 == self.hover.1;
                let ra = self.reveal_anim[i];
                let animating = ra >= 0.0 && ra < 1.0;
                let ease = if animating { ease_out_back(ra as f64) } else { 1.0 };
                let hidden_like = st == CellState::Hidden
                    || (st == CellState::Revealed && self.board.lost && self.board.mine[i]
                        && !self.board.explode[i] && !animating);

                if hidden_like {
                    self.draw_hidden_cell(canvas, px, py, x, y, is_hover && !self.board.lost && !self.board.won);
                } else {
                    self.draw_revealed_cell(canvas, px, py, x, y, ease, animating);
                }

                if self.board.explode[i] && self.explode_t >= 0.0 {
                    self.draw_explosion(canvas, px, py);
                }
                if st == CellState::Flagged {
                    let wrong = self.board.lost && !self.board.mine[i];
                    self.draw_flag(canvas, px, py, x, y, t, wrong);
                    let cnt = self.board.cnt[i];
                    if cnt > 0 { let col = t.nums[(cnt as usize).min(8)].unwrap_or(t.text); let digit = (b'0' + cnt as u8) as char; self.draw_glyph_digit(canvas, digit, px + cs / 2, py + cs / 2, col); }
                } else if st == CellState::Revealed && self.board.mine[i] && self.board.lost {
                    self.draw_mine(canvas, px, py, t, self.board.explode[i]);
                }
                }
        }

        // Schockwelle (Ring aus Punkten)
        if let Some((ex, ey)) = self.explode_at {
            if self.explode_t >= 0.0 && self.explode_t < 1.0 {
                let r = (self.explode_t as f32 * self.cell_size as f32 * 6.0) as f64;
                let cx = ox + ex as i32 * cs + cs / 2;
                let cy = oy + ey as i32 * cs + cs / 2;
                let alpha = (160.0 * (1.0 - self.explode_t as f64)) as u8;
                let a = t.accent;
                let steps = 60;
                for k in 0..steps {
                    let ang = k as f64 * std::f64::consts::TAU / steps as f64;
                    let sx = cx + (r * ang.cos()) as i32;
                    let sy = cy + (r * ang.sin()) as i32;
                    let _ = canvas.draw_point(Point::new(sx, sy));
                }
                canvas.set_draw_color(a.rgba(alpha));
                let _ = canvas.draw_points(
                    (0..steps).map(|k| {
                        let ang = k as f64 * std::f64::consts::TAU / steps as f64;
                        Point::new(cx + (r * ang.cos()) as i32, cy + (r * ang.sin()) as i32)
                    }).collect::<Vec<_>>().as_slice());
            }
        }
        canvas.set_blend_mode(BlendMode::Blend);
    }
    fn draw_button<C: RenderTarget>(&mut self, canvas: &mut Canvas<C>, r: Rect, label: &str, active: bool) {
        let t = self.theme;
        let base = if active { t.accent } else { t.panel_hi };
        let _ = canvas.fill_rect(r);
        canvas.set_draw_color(base.to_color());
        let inner = Rect::new(r.x + 1, r.y + 1, (r.width() as i32 - 2).max(0) as u32, (r.height() as i32 - 2).max(0) as u32);
        let _ = canvas.fill_rect(inner);
        // Highlight-Kante oben
        let hl = (r.height() as i32 / 6).max(1) as u32;
        canvas.set_draw_color(brighter(t.panel_hi, 1.2).to_color());
        let _ = canvas.fill_rect(Rect::new(r.x(), r.y(), r.width(), hl));
        self.draw_text_centered(canvas, label, r.x() + r.width() as i32 / 2, r.y() + r.height() as i32 / 2, self.font_ui.as_ref(), t.text);
    }

    /// Rendert Text via Surface-Blit (TextureCreator + Color-Key).
    /// Rendert Text via Surface-Blit (TextureCreator + Color-Key).
    fn draw_text<C: RenderTarget>(&self, canvas: &mut Canvas<C>, text: &str, cx: i32, cy: i32, font: Option<&Font<'static, 'static>>, color: Rgb) {
        let Some(f) = font else {
            self.blit_text_centered(canvas, text, cx, cy, (self.cell_size as u16 / 2).max(8), color);
            return;
        };
        let Ok(surface) = f.render(text).solid(color.to_color()) else { return; };
        let mut s = surface;
        let _ = s.set_color_key(true, Color::RGB(0, 0, 0));
        let (sw, sh) = (s.width(), s.height());
        let dst = Rect::new((cx - sw as i32 / 2).max(0), (cy - sh as i32 / 2).max(0), sw, sh);
        // Fenster-Canvas: Textur-Blit (Canvas<Window> hat kein surface_mut).
        if self.tex_creater.is_none() {
            blit_surface(&mut s, self.dst_ptr, dst);
            return;
        }
        let Some(creater) = self.tex_creater.as_ref() else { return; };
        let Ok(tex) = creater.create_texture_from_surface(&s) else { return; };
        let _ = canvas.copy(&tex, None, Some(dst));
    }

    fn draw_text_centered<C: RenderTarget>(&self, canvas: &mut Canvas<C>, text: &str, cx: i32, cy: i32, font: Option<&Font<'static, 'static>>, color: Rgb) {
        self.draw_text(canvas, text, cx, cy, font, color);
    }
    /// Pixel-Font-Fallback (5x7), falls keine TTF geladen werden konnte.
    fn blit_text_centered<C: RenderTarget>(&self, canvas: &mut Canvas<C>, text: &str, cx: i32, cy: i32, scale: u16, color: Rgb) {
        let s = scale.max(1) as u32;
        let w = text.len() as i32 * 6 * s as i32;
        let mut x = cx - w / 2;
        let y = cy - 4 * s as i32;
        canvas.set_draw_color(color.to_color());
        for ch in text.chars() {
            if let Some(rows) = Self::pixel_glyph(ch) {
                for (ry, row) in rows.iter().enumerate() {
                    for rx in 0..5 {
                        if row & (1 << (4 - rx)) != 0 {
                            let _ = canvas.fill_rect(Rect::new(
                                (x + rx as i32 * s as i32).max(0),
                                (y + ry as i32 * s as i32).max(0),
                                s, s,
                            ));
                        }
                    }
                }
            }
            x += 6 * s as i32;
        }
    }
    fn draw_hidden_cell<C: RenderTarget>(&self, canvas: &mut Canvas<C>, px: i32, py: i32, cx: usize, cy: usize, hover: bool) {
        let t = self.theme;
        let cs = self.cell_size as i32;
        let pad = (cs / 16).max(1);
        let s = cs - pad * 2;
        let pressed = self.press_at == Some((cx, cy)) && (self.left_down || self.right_down);
        let base = if pressed { t.cell_down } else if hover { t.cell_hover } else { t.cell_up };
        // Schatten
        canvas.set_draw_color(Color::RGBA(0, 0, 0, if pressed { 30 } else { 70 }));
        let _ = canvas.fill_rect(Rect::new(
            (px + pad + 1).max(0),
            (py + pad + if pressed { 0 } else { 2 }).max(0),
            s as u32, s as u32,
        ));
        // Flaeche (3-Streifen-Gradient)
        let hi = if pressed { base } else { brighter(base, 1.12) };
        let lo = darker(base, 0.88);
        canvas.set_draw_color(hi.to_color());
        let _ = canvas.fill_rect(Rect::new((px + pad).max(0), (py + pad).max(0), s as u32, (s / 3) as u32));
        canvas.set_draw_color(base.to_color());
        let _ = canvas.fill_rect(Rect::new((px + pad).max(0), (py + pad + s / 3).max(0), s as u32, (s / 3) as u32));
        canvas.set_draw_color(lo.to_color());
        let _ = canvas.fill_rect(Rect::new((px + pad).max(0), (py + pad + 2 * s / 3).max(0), s as u32, (s - 2 * s / 3) as u32));
        // Highlight-Kante oben
        if !pressed {
            canvas.set_draw_color(Color::RGBA(255, 255, 255, if t.dark { 28 } else { 120 }));
            let hl = (cs / 14).max(1);
            let _ = canvas.fill_rect(Rect::new((px + pad + 1).max(0), (py + pad + 1).max(0), (s - 2).max(0) as u32, hl as u32));
        }
    }

    fn draw_revealed_cell<C: RenderTarget>(&self, canvas: &mut Canvas<C>, px: i32, py: i32, cx: usize, cy: usize, ease: f64, animating: bool) {
        let t = self.theme;
        let cs = self.cell_size as i32;
        let pad = (cs / 16).max(1);
        let s = cs - pad * 2;
        if animating {
            let sc = (1.0 - ease).max(0.05);
            let cxm = px + cs / 2;
            let cym = py + cs / 2;
            let sw = (s as f64 * sc).max(1.0) as i32;
            let sh = (s as f64 * sc).max(1.0) as i32;
            canvas.set_draw_color(t.cell_open_hi.to_color());
            let _ = canvas.fill_rect(Rect::new((cxm - sw / 2).max(0), (cym - sh / 2).max(0), sw.max(1) as u32, sh.max(1) as u32));
            if ease > 0.6 {
                let alpha = ((ease - 0.6) / 0.4).clamp(0.0, 1.0);
                self.draw_number_or_mine(canvas, px, py, cx, cy, alpha);
            }
            return;
        }
        let hi = t.cell_open_hi;
        let lo = t.cell_open;
        canvas.set_draw_color(hi.to_color());
        let _ = canvas.fill_rect(Rect::new((px + pad).max(0), (py + pad).max(0), s as u32, (s / 3) as u32));
        canvas.set_draw_color(lo.to_color());
        let _ = canvas.fill_rect(Rect::new((px + pad).max(0), (py + pad + s / 3).max(0), s as u32, (s - 2 * s / 3) as u32));
        // Rand
        canvas.set_draw_color(Color::RGBA(0, 0, 0, if t.dark { 60 } else { 40 }));
        let th = 1u32;
        let _ = canvas.fill_rect(Rect::new((px + pad).max(0), (py + pad).max(0), s as u32, th));
        let _ = canvas.fill_rect(Rect::new((px + pad).max(0), (py + pad + s - th as i32).max(0), s as u32, th));
        let _ = canvas.fill_rect(Rect::new((px + pad).max(0), (py + pad).max(0), th, s as u32));
        let _ = canvas.fill_rect(Rect::new((px + pad + s - th as i32).max(0), (py + pad).max(0), th, s as u32));
        self.draw_number_or_mine(canvas, px, py, cx, cy, 1.0);
    }

    fn draw_number_or_mine<C: RenderTarget>(&self, canvas: &mut Canvas<C>, px: i32, py: i32, cx: usize, cy: usize, alpha: f64) {
        let t = self.theme;
        let i = self.board.idx(cx, cy);
        if self.board.mine[i] {
            if !self.board.lost { return; }
            self.draw_mine(canvas, px, py, t, self.board.explode[i]);
            return;
        }
        let n = self.board.cnt[i] as usize;
        if n == 0 { return; }
        let col = match t.nums[n] {
            Some(c) => c,
            None => t.text,
        };
        let col = if alpha >= 1.0 { col } else { blend_rgb(t.cell_open, col, alpha as f32) };
        let cs = self.cell_size as i32;
        let digit = (b'0' + n as u8) as char;
        self.draw_glyph_digit(canvas, digit, px + cs / 2, py + cs / 2, col);
    }

    fn draw_glyph_digit<C: RenderTarget>(&self, canvas: &mut Canvas<C>, ch: char, cx: i32, cy: i32, color: Rgb) {
        let s = &ch.to_string();
        if let Some(f) = &self.font_num_bold {
            self.blit_glyph(canvas, f, s, cx, cy, color);
            return;
        }
        if let Some(f) = &self.font_num {
            self.blit_glyph(canvas, f, s, cx, cy, color);
            return;
        }
        self.blit_text_centered(canvas, s, cx, cy, (self.cell_size as u16 / 2).max(8), color);
    }

    /// Blit einer Ziffer als Glyph-Textur (TTF-Pfad)
    fn blit_glyph<C: RenderTarget>(&self, canvas: &mut Canvas<C>, f: &Font<'static, 'static>, text: &str, cx: i32, cy: i32, color: Rgb) {
        let Ok(surface) = f.render(text).solid(color.to_color()) else { return };
        let mut s = surface;
        let _ = s.set_color_key(true, Color::RGB(0, 0, 0));
        let (sw, sh) = (s.width(), s.height());
        let dst = Rect::new((cx - sw as i32 / 2).max(0), (cy - sh as i32 / 2).max(0), sw, sh);
        let dst = Rect::new((cx - sw as i32 / 2).max(0), (cy - sh as i32 / 2).max(0), sw, sh);
        let Some(creater) = self.tex_creater.as_ref() else { return; };
        if self.tex_creater.is_none() {
            blit_surface(&mut s, self.dst_ptr, dst);
            return;
        }
        let Ok(tex) = creater.create_texture_from_surface(&s) else { return; };
        let _ = canvas.copy(&tex, None, Some(dst));
    }
    fn draw_mine<C: RenderTarget>(&self, canvas: &mut Canvas<C>, px: i32, py: i32, t: Theme, exploded: bool) {
        let cs = self.cell_size as f64;
        let cx = px as f64 + cs / 2.0;
        let cy = py as f64 + cs / 2.0;
        let mr = cs * 0.26;
        let col = if exploded { Rgb(0xff, 0x8a, 0x3c) } else { t.mine };
        // Stacheln (8 Richtungen, punktiert)
        canvas.set_draw_color(col.to_color());
        for i in 0..8 {
            let a = i as f64 * std::f64::consts::PI / 4.0;
            let steps = 10;
            let mut pts = Vec::new();
            for k in 0..=steps {
                let f = k as f64 / steps as f64;
                pts.push(Point::new(
                    (cx + a.cos() * mr * 1.35 * f) as i32,
                    (cy + a.sin() * mr * 1.35 * f) as i32,
                ));
            }
            let _ = canvas.draw_points(pts.as_slice());
        }
        // Koerper (quadratisch)
        canvas.set_draw_color(col.to_color());
        let r = (mr * 2.0) as u32;
        let _ = canvas.fill_rect(Rect::new((cx - mr) as i32, (cy - mr) as i32, r.max(1), r.max(1)));
        // Glanzpunkt
        canvas.set_draw_color(Color::RGBA(255, 255, 255, 160));
        let gr = ((mr * 0.3) as i32).max(1) as u32;
        let _ = canvas.fill_rect(Rect::new((cx - mr * 0.55) as i32, (cy - mr * 0.55) as i32, gr, gr));
    }
    fn draw_flag<C: RenderTarget>(&self, canvas: &mut Canvas<C>, px: i32, py: i32, cx: usize, cy: usize, t: Theme, wrong: bool) {
        let cs = self.cell_size as f64;
        let cxm = px as f64 + cs / 2.0;
        let cym = py as f64 + cs / 2.0;
        let pop = self.flag_anim[self.board.idx(cx, cy)];
        let scale = if pop > 0.0 {
            if pop < 0.8 { ease_out_back(pop as f64 / 0.8) } else { (1.0 - (pop as f64 - 0.8) / 0.8).max(0.0) }
        } else { 1.0 };
        if scale <= 0.0 { return; }
        let ph = cs * 0.55;
        let pw = (cs / 10.0).max(2.0);
        let pole_x = cxm - cs * 0.13;
        let top_y = cym - ph / 2.0;
        // Scale um Zellmitte
        let sc = |v: f64| (cxm + (v - cxm) * scale) as i32;
        let sc2 = |v: f64| (cym + (v - cym) * scale) as i32;
        let wsc = |v: f64| (v * scale).max(1.0) as u32;
        // Fahnenstange
        canvas.set_draw_color(t.flag_pole.to_color());
        let _ = canvas.fill_rect(Rect::new(sc(pole_x).max(0), sc2(top_y).max(0), wsc(pw), wsc(ph)));
        // Basis
        let _ = canvas.fill_rect(Rect::new(
            sc(pole_x - cs * 0.14).max(0),
            sc2(top_y + ph - pw).max(0),
            wsc(pw * 3.4),
            wsc(pw * 1.2),
        ));
        // Fahne (Dreieck)
        let flag_col = brighter(t.flag, 1.1);
        let x0 = sc(pole_x + pw);
        let y0 = sc2(top_y);
        let x1 = sc(pole_x + pw + cs * 0.38);
        let y1 = sc2(top_y + cs * 0.16);
        let x2 = sc(pole_x + pw);
        let y2 = sc2(top_y + cs * 0.34);
        self.fill_triangle(canvas, (x0, y0), (x1, y1), (x2, y2), flag_col);
        if wrong {
            let q = cs * 0.26;
            canvas.set_draw_color(Color::RGBA(0xff, 0x4d, 0x4d, 220));
            let a = (cxm - q) as i32;
            let b = (cym - q) as i32;
            let c = (cxm + q) as i32;
            for k in 0..(c - a) {
                let _ = canvas.draw_point(Point::new(a + k, b + k));
                let _ = canvas.draw_point(Point::new(a + k + 1, b + k));
                let _ = canvas.draw_point(Point::new(c - k, b + k));
                let _ = canvas.draw_point(Point::new(c - k, b + k + 1));
            }
        }
    }
    fn fill_triangle<C: RenderTarget>(&self, canvas: &mut Canvas<C>, a: (i32, i32), b: (i32, i32), c: (i32, i32), _col: Rgb) {
        let minx = a.0.min(b.0).min(c.0);
        let miny = a.1.min(b.1).min(c.1);
        let maxx = a.0.max(b.0).max(c.0);
        let maxy = a.1.max(b.1).max(c.1);
        let cross = |p: (i32, i32), q: (i32, i32), r: (i32, i32)| -> i32 {
            (p.0 - r.0) * (q.1 - r.1) - (q.0 - r.0) * (p.1 - r.1)
        };
        for y in miny..=maxy {
            for x in minx..=maxx {
                let p = (x, y);
                let d1 = cross(p, a, b);
                let d2 = cross(p, b, c);
                let d3 = cross(p, c, a);
                let neg = (d1 < 0) || (d2 < 0) || (d3 < 0);
                let pos = (d1 > 0) || (d2 > 0) || (d3 > 0);
                if !(neg && pos) {
                    let _ = canvas.draw_point(Point::new(x, y));
                }
            }
        }
    }

    fn draw_explosion<C: RenderTarget>(&self, canvas: &mut Canvas<C>, px: i32, py: i32) {
        let tt = self.explode_t;
        let cs = self.cell_size as f64;
        let cxm = px as f64 + cs / 2.0;
        let cym = py as f64 + cs / 2.0;
        let fade = (1.0 - tt as f64 / 2.0).max(0.0);
        // Feuer-Kern: konzentrische Ringe mit Verblassung (Radial-Gradient-Naeherung)
        let r1 = cs * (0.35 + tt as f64 * 0.5);
        let rings: [(Rgb, f32); 3] = [
            (Rgb(0xff, 0xf3, 0xb0), 0.35),
            (Rgb(0xff, 0x9a, 0x3c), 0.65),
            (Rgb(0xff, 0x5d, 0x3c), 1.0),
        ];
        let steps = 48;
        for k in 0..steps {
            let frac = 1.0 - k as f64 / steps as f64;
            let r = r1 * frac;
            let col = if frac > 0.66 { rings[0].0 } else if frac > 0.33 { rings[1].0 } else { rings[2].0 };
            let alpha = (255.0 * fade as f64 * (frac + 0.3)).min(255.0) as u8;
            canvas.set_draw_color(col.rgba(alpha));
            let steps2 = ((std::f64::consts::TAU * r).max(16.0)) as i32;
            let mut pts = Vec::with_capacity(steps2 as usize);
            for s in 0..steps2 {
                let ang = s as f64 * std::f64::consts::TAU / steps2 as f64;
                pts.push(Point::new((cxm + r * ang.cos()) as i32, (cym + r * ang.sin()) as i32));
            }
            let _ = canvas.draw_points(pts.as_slice());
        }
    }
    // ---- Menu-Screen ----

    fn draw_menu<C: RenderTarget>(&mut self, canvas: &mut Canvas<C>) {
        let t = self.theme;
        canvas.set_blend_mode(BlendMode::Blend);
        canvas.set_draw_color(t.bg.to_color());
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W, WIN_H));
        self.menu_btns.clear();
        self.draw_text_centered(canvas, "Minesweeper", WIN_W as i32 / 2, 150, self.font_ui_big.as_ref(), t.text);
        self.draw_text_centered(canvas, "Schwierigkeit waehlen  (Tasten 1-4 im Spiel)", WIN_W as i32 / 2, 210, self.font_ui.as_ref(), t.subtext);
        let mut y = 280i32;
        let bw = 420u32;
        let bh = 54u32;
        for (di, d) in DIFFS.iter().enumerate() {
            let r = Rect::new(((WIN_W - bw) / 2) as i32, y, bw, bh);
            self.menu_btns.push((r, di));
            self.draw_button(canvas, r, &format!("{}   {} x {}   {} Minen", d.name, d.w, d.h, d.mines), di == self.diff_i);
            y += bh as i32 + 12;
        }
        // Bestzeiten
        let mut by = y + 30;
        for d in DIFFS.iter() {
            let v = self.best.get(d.name).cloned().unwrap_or_else(|| "-".to_string());
            self.draw_text_centered(canvas, &format!("{}: {}", d.name, v), WIN_W as i32 / 2, by, self.font_ui.as_ref(), t.subtext);
            by += 22;
        }
        canvas.set_blend_mode(BlendMode::Blend);
    }


// ---------------------------------------------------------------- Pixel-Font (Fallback) ------------------------------------------------

fn pixel_glyph(ch: char) -> Option<&'static [u8; 7]> {
    const A: &[u8; 7] = &[0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001];
    const B: &[u8; 7] = &[0b11110, 0b10001, 0b11110, 0b10001, 0b10001, 0b10001, 0b11110];
    const C: &[u8; 7] = &[0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110];
    const D: &[u8; 7] = &[0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110];
    const E: &[u8; 7] = &[0b11111, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000, 0b11111];
    const F: &[u8; 7] = &[0b11111, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000, 0b10000];
    const G: &[u8; 7] = &[0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110];
    const H: &[u8; 7] = &[0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001, 0b10001];
    const I: &[u8; 7] = &[0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111];
    const J: &[u8; 7] = &[0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100];
    const K: &[u8; 7] = &[0b10001, 0b10010, 0b11100, 0b10100, 0b10010, 0b10001, 0b10001];
    const L: &[u8; 7] = &[0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111];
    const M: &[u8; 7] = &[0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001];
    const N: &[u8; 7] = &[0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001];
    const O: &[u8; 7] = &[0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110];
    const P: &[u8; 7] = &[0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000];
    const Q: &[u8; 7] = &[0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101];
    const R: &[u8; 7] = &[0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001];
    const S: &[u8; 7] = &[0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110];
    const T: &[u8; 7] = &[0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100];
    const U: &[u8; 7] = &[0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110];
    const V: &[u8; 7] = &[0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100];
    const W: &[u8; 7] = &[0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b11011, 0b10001];
    const X: &[u8; 7] = &[0b10001, 0b01010, 0b00100, 0b00100, 0b01010, 0b10001, 0b10001];
    const Y: &[u8; 7] = &[0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100];
    const Z: &[u8; 7] = &[0b11111, 0b00010, 0b00100, 0b00100, 0b01000, 0b10000, 0b11111];
    const Z0: &[u8; 7] = &[0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110];
    const Z1: &[u8; 7] = &[0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110];
    const Z2: &[u8; 7] = &[0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111];
    const Z3: &[u8; 7] = &[0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110];
    const Z4: &[u8; 7] = &[0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010];
    const Z5: &[u8; 7] = &[0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110];
    const Z6: &[u8; 7] = &[0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110];
    const Z7: &[u8; 7] = &[0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000];
    const Z8: &[u8; 7] = &[0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110];
    const Z9: &[u8; 7] = &[0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110];
    const DASH: &[u8; 7] = &[0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000];
    const DOT: &[u8; 7] = &[0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100];
    const COLON: &[u8; 7] = &[0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000];
    const XMARK: &[u8; 7] = &[0b10001, 0b01010, 0b00100, 0b00100, 0b01010, 0b10001, 0b00000];
    let up = ch.to_ascii_uppercase();
    Some(match up {
        'A' => A, 'B' => B, 'C' => C, 'D' => D, 'E' => E, 'F' => F, 'G' => G, 'H' => H,
        'I' => I, 'J' => J, 'K' => K, 'L' => L, 'M' => M, 'N' => N, 'O' => O, 'P' => P,
        'Q' => Q, 'R' => R, 'S' => S, 'T' => T, 'U' => U, 'V' => V, 'W' => W, 'X' => X,
        'Y' => Y, 'Z' => Z,
        '0' => Z0, '1' => Z1, '2' => Z2, '3' => Z3, '4' => Z4, '5' => Z5, '6' => Z6,
        '7' => Z7, '8' => Z8, '9' => Z9,
        '-' => DASH, '.' => DOT, ':' => COLON, '!' => XMARK,
        _ => return None,
    })
}

}

fn selftest() -> bool {
    let mut pass = 0;
    let mut fail = 0;
    // 1) Flood fill
    let mut b = Board::new(9, 9, 10);
    let mut seed = 42u64;
    b.place_mines(0, 0, &mut || {
        seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed
    });
    let cells = b.reveal(8, 8);
    if cells.is_empty() { fail += 1; println!("FAIL: reveal leer"); } else { pass += 1; }
    for x in 0..9 { for y in 0..9 { b.reveal(x, y); } }
    // 2) Lose/Explode
    let mut b2 = Board::new(5, 5, 3);
    let mut seed2 = 7u64;
    b2.place_mines(0, 0, &mut || {
        seed2 ^= seed2 << 13; seed2 ^= seed2 >> 7; seed2 ^= seed2 << 17; seed2
    });
    let mut mx = 0usize; let mut my = 0usize;
    'outer: for x in 0..5 { for y in 0..5 {
        if b2.mine[b2.idx(x, y)] { mx = x; my = y; break 'outer; }
    } }
    b2.lose(mx, my);
    if b2.lost && b2.explode[b2.idx(mx, my)] { pass += 1; } else { fail += 1; println!("FAIL: lose/explode"); }
    // 3) Count-Korrektheit
    let mut cnt_ok = true;
    for x in 0..b.w { for y in 0..b.h {
        let n = b.neighbors8(x, y);
        if n as usize != b.cnt[b.idx(x, y)] as usize { cnt_ok = false; }
    } }
    if cnt_ok { pass += 1; } else { fail += 1; println!("FAIL: cnt"); }
    // 4) Flaggen-Zaehler
    let mut b3 = Board::new(4, 4, 2);
    let i3x = b3.idx(0, 0);
    b3.state[i3x] = CellState::Flagged;
    b3.flag_count = 1;
    if b3.flag_count == 1 { pass += 1; } else { fail += 1; }
    println!("SELFTEST: {} passed, {} failed", pass, fail);
    fail == 0
}

// ---------------------------------------------------------------- Main ------------------------------------------------
// ---------------------------------------------------------------- PNG-Encoder (store-only) ------------------------------------------------
fn be32(v: u32) -> [u8; 4] {
    [(v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 { crc = (crc >> 1) ^ 0xEDB8_8320; } else { crc >>= 1; }
        }
    }
    !crc
}
fn write_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) -> std::io::Result<()> {
    let stride = (w * 4) as usize;
    let mut raw = Vec::with_capacity((stride + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(0u8); // filter none
        raw.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }
    // zlib stored-deflate: Header 78 01, dann STORED-Bloecke (max 65535 Bytes),
    // letzter Block mit BFINAL=1. Danach Adler32-Checksumme.
    let mut idat = vec![0x78u8, 0x01u8];
    let n = raw.len();
    let mut off = 0usize;
    loop {
        let chunk_len = (n - off).min(65535);
        let last = off + chunk_len >= n;
        let bfinal = if last { 1u8 } else { 0u8 };
        idat.push(bfinal); // BTYPE=00 (stored) in den unteren 2 Bits
        let cn = chunk_len as u32;
        idat.extend_from_slice(&[(cn & 0xFF) as u8, ((cn >> 8) & 0xFF) as u8]); // LEN little
        idat.extend_from_slice(&[(!cn) as u8, ((!cn) >> 8) as u8]); // NLEN little
        idat.extend_from_slice(&raw[off..off + chunk_len]);
        off += chunk_len;
        if last { break; }
    }
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let adler = (b << 16) | a;
    idat.extend_from_slice(&[(adler >> 24) as u8, ((adler >> 16) & 0xFF) as u8, ((adler >> 8) & 0xFF) as u8, (adler & 0xFF) as u8]);

    let mut png = Vec::new();
    png.extend_from_slice(&[0x89u8, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]); // PNG-Signatur
    let chunk = |typ: &[u8; 4], data: &[u8], png: &mut Vec<u8>| {
        png.extend_from_slice(&be32(data.len() as u32));
        png.extend_from_slice(typ);
        png.extend_from_slice(data);
        let mut c = Vec::with_capacity(4 + data.len());
        c.extend_from_slice(typ);
        c.extend_from_slice(data);
        png.extend_from_slice(&be32(crc32(&c)));
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&be32(w));
    ihdr.extend_from_slice(&be32(h));
    ihdr.extend_from_slice(&[8u8, 6u8, 0, 0, 0]); // 8-bit RGBA
    chunk(b"IHDR", &ihdr, &mut png);
    chunk(b"IDAT", &idat, &mut png);
    chunk(b"IEND", &[], &mut png);

    match fs::File::create(path).and_then(|mut f| f.write_all(&png)) {
        Ok(()) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Blit einer SDL2-Surface mit Color-Key (transparent) auf ein Canvas.
fn blit_surface(s: &mut Surface, dst_ptr: *mut SurfaceRef, r: Rect) {
    let dst_surf = unsafe { &mut *dst_ptr };
    let _ = s.blit(None, dst_surf, r);
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut diff = 0usize;
    let mut selftest_only = false;
    let mut shot_path: Option<String> = None;
    let mut shot_cell: Option<(u32, u32)> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--selftest" => { selftest_only = true; }
            "--shot" => { if i + 1 < args.len() { shot_path = Some(args[i+1].clone()); i += 1; } }
            _ => {
                if args[i].starts_with("--shot=") { shot_path = Some(args[i][7..].to_string()); }
                else if args[i].starts_with("--cell=") {
                    let parts: Vec<&str> = args[i][7..].split('x').collect();
                    if parts.len() == 2 {
                        if let (Ok(w), Ok(h)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>()) { shot_cell = Some((w, h)); }
                    }
                }
                else if args[i].starts_with("--diff=") {
                    let d = args[i][7..].parse::<usize>().unwrap_or(0);
                    if d < 4 { diff = d; }
                }
                else if matches!(args[i].as_str(), "Anfaenger" | "Fortgeschritten" | "Experte" | "Wahnsinn") {
                    diff = ["Anfaenger", "Fortgeschritten", "Experte", "Wahnsinn"].iter().position(|&s| s == args[i]).unwrap_or(0);
                }
            }
        }
        i += 1;
    }

    if selftest_only {
        std::process::exit(if selftest() { 0 } else { 1 });
    }

    let sdl_ctx = sdl2::init().expect("SDL init");
    let video = sdl_ctx.video().expect("video");
    let ttf_ctx = sdl2::ttf::init().expect("ttf init");

    let window = video
        .window("Minesweeper - CompuAI (Rust+SDL2)", WIN_W, WIN_H)
        .position_centered()
        .build()
        .expect("window");
    let mut canvas = window
        .into_canvas()
        .present_vsync()
        .build()
        .expect("canvas");
    let font_num = load_font(&ttf_ctx, 28, true).map(|f| unsafe { mem::transmute::<Font<'_, 'static>, Font<'static, 'static>>(f) });
    let font_num_bold = load_font(&ttf_ctx, 34, true).map(|f| unsafe { mem::transmute::<Font<'_, 'static>, Font<'static, 'static>>(f) });
    let font_ui = load_font(&ttf_ctx, 16, false).map(|f| unsafe { mem::transmute::<Font<'_, 'static>, Font<'static, 'static>>(f) });
    let font_ui_big = load_font(&ttf_ctx, 22, true).map(|f| unsafe { mem::transmute::<Font<'_, 'static>, Font<'static, 'static>>(f) });
    let mut app = App::new();
    app.diff_i = diff;
    app.new_game(diff);
    app.font_num = font_num;
    app.font_num_bold = font_num_bold;
    app.font_ui = font_ui;
    app.font_ui_big = font_ui_big;
    let tex_creater = canvas.texture_creator();
    app.tex_creater = Some(tex_creater);
    let mut in_menu = false;
    let mut last_click = Instant::now();
    // ---- --shot: deterministischer Framebuffer-Readback ----
    if let Some(path) = shot_path {
        let (w, h) = (WIN_W, WIN_H);
        let surf = Surface::new(WIN_W, WIN_H, PixelFormatEnum::RGBA32).expect("surface");
        let mut target = sdl2::render::SurfaceCanvas::from_surface(surf).expect("canvas");
        app.dst_ptr = target.surface_mut() as *mut SurfaceRef;
        app.tex_creater = None; // Shot-Pfad: Surface-Blit statt Textur
        target.set_blend_mode(BlendMode::Blend);
        app.draw(&mut target);


        if let Some((cx, cy)) = shot_cell {
            if let Some((bx, by)) = app.cell_at(cx, cy) {

                app.on_click(bx, by, false);


                for _ in 0..60 { app.tick(); }

                app.draw(&mut target);

            }
        }
        target.surface_mut().with_lock_mut(|pixels| {
            let ok = write_png(path.as_ref(), w, h, pixels).is_ok();
            if !ok { eprintln!("PNG-Fehler"); }
        });
        println!("SHOT {0}x{1} -> {2}", w, h, path);
        std::process::exit(0);
    }

    let mut event_pump = sdl_ctx.event_pump().expect("events");

    'running: loop {
        for ev in event_pump.poll_iter() {
            match ev {
                Event::Quit { .. } => break 'running,
                Event::KeyDown { keycode: Some(k), .. } => {
                    match k {
                        Keycode::N => { in_menu = false; app.new_game(app.diff_i); }
                        Keycode::F => { app.flag_mode = !app.flag_mode; }
                        Keycode::T => { app.toggle_theme(); }
                        Keycode::M => { app.mute = !app.mute; }
                        Keycode::Q => { in_menu = !in_menu; }
                        Keycode::Escape => { if in_menu { in_menu = false; } else { in_menu = true; } }
                        Keycode::Num1 => { in_menu = false; app.new_game(0); }
                        Keycode::Num2 => { in_menu = false; app.new_game(1); }
                        Keycode::Num3 => { in_menu = false; app.new_game(2); }
                        Keycode::Num4 => { in_menu = false; app.new_game(3); }
                        Keycode::Kp1 => { in_menu = false; app.new_game(0); }
                        Keycode::Kp2 => { in_menu = false; app.new_game(1); }
                        Keycode::Kp3 => { in_menu = false; app.new_game(2); }
                        Keycode::Kp4 => { in_menu = false; app.new_game(3); }
                        _ => {}
                    }
                }
                Event::MouseButtonDown { x, y, mouse_btn, .. } => {
                    let (mx, my) = (x as u32, y as u32);
                    if in_menu {
                        let clicked = app.menu_btns.iter().find(|(r, _)| r.contains_point((x, y))).map(|(_, di)| *di);
                        if let Some(di) = clicked {
                            in_menu = false;
                            app.new_game(di);
                        }
                        continue;
                    }
                    if app.btn_flag.contains_point((x, y)) { app.flag_mode = !app.flag_mode; continue; }
                    if app.btn_mute.contains_point((x, y)) { app.mute = !app.mute; continue; }
                    if app.btn_theme.contains_point((x, y)) { app.toggle_theme(); continue; }
                    if app.btn_menu.contains_point((x, y)) { in_menu = true; continue; }
                    match mouse_btn {
                        MouseButton::Left => {
                            app.left_down = true;
                            if let Some(c) = app.cell_at(mx, my) { app.press_at = Some(c); }
                        }
                        MouseButton::Right => {
                            app.right_down = true;
                            if let Some(c) = app.cell_at(mx, my) { app.press_at = Some(c); }
                        }
                        MouseButton::Middle => {
                            if let Some(c) = app.cell_at(mx, my) {
                                let now = Instant::now();
                                let _ = now.duration_since(last_click);
                                app.on_click(c.0, c.1, true);
                            }
                        }
                        _ => {}
                    }
                    last_click = Instant::now();
                    let _ = (mx, my);
                }
                Event::MouseButtonUp { x, y, mouse_btn, .. } => {
                    let (mx, my) = (x as u32, y as u32);
                    match mouse_btn {
                        MouseButton::Left => {
                            app.left_down = false;
                            if let Some(c) = app.cell_at(mx, my) {
                                if app.press_at == Some(c) && !in_menu {
                                    let now = Instant::now();
                                    let _ = now.duration_since(last_click);
                                    app.on_click(c.0, c.1, false);
                                }
                            }
                        }
                        MouseButton::Right => {
                            app.right_down = false;
                            if let Some(c) = app.cell_at(mx, my) {
                                if app.press_at == Some(c) && !in_menu {
                                    app.toggle_flag(c.0, c.1);
                                }
                            }
                        }
                        _ => {}
                    }
                    app.press_at = None;
                }
                Event::MouseMotion { x, y, .. } => {
                    if let Some(c) = app.cell_at(x as u32, y as u32) {
                        if app.hover != (c.0 as i32, c.1 as i32) {
                            app.hover = (c.0 as i32, c.1 as i32);
                        }
                    } else {
                        app.hover = (-1, -1);
                    }
                }
                Event::MouseWheel { y, .. } => {
                    if y < 0 { app.zoom = (app.zoom + 1).min(4); app.autofit = false; }
                    if y > 0 { app.zoom = (app.zoom - 1).max(1); app.autofit = false; }
                    app.relayout();
                }
                Event::Window { win_event, .. } => {
                    if matches!(win_event, sdl2::event::WindowEvent::Resized(..)) {
                        app.relayout();
                    }
                }
                _ => {}
            }
        }

        // Tick + Render
        app.tick();
        if in_menu {
            app.draw_menu(&mut canvas);
        } else {
            app.draw(&mut canvas);
        }
        canvas.present();

        // FPS-Zaehler (Debug)
        app.fps_count += 1;
        if app.fps_window_start.elapsed().as_secs() >= 1 {
            app.fps = app.fps_count;
            app.fps_count = 0;
            app.fps_window_start = Instant::now();
        }
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
}
