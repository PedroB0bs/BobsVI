//! The launcher window: tools/bobsvi_launcher.py's, drawn with Win32 through windows-sys. The pages are the same
//! (Play, Settings, Mods, Tools, About; Saves stays with the Python tool it is built on), and so are the settings
//! file, the commands the buttons run and the questions asked before them. What the Python launcher ran as
//! PowerShell and Python, this runs as `bobsvi.exe <command>`: PLAY is `bobsvi play ...`, the Tools buttons are
//! `bobsvi setup --check-only`, `bobsvi setup`, `bobsvi get-dlss` and `bobsvi build`.
//!
//! How it is drawn: every button, check box and choice is an owner-drawn button, so all of it can be dark; a choice
//! opens a menu of its values instead of a combo box. Labels, notes and the frames around the text fields are
//! painted by the window itself, from the same layout pass that places the controls (`scene`), into a buffer
//! first so that resizing does not flicker. The window's state lives in one `App` on the window's thread. Calls that
//! run a message loop of their own (message boxes, the menus, the folder dialog) send messages back to the window
//! while they are open, so no `RefCell` borrow is held across one of them.

use std::cell::{Cell, OnceCell, RefCell};
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{self as gdi, HDC, HFONT};
use windows_sys::Win32::UI::Controls as ctl;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use crate::launcher::{self, BRAND, EXPECTED_EXE, Settings};
use crate::mods::{self, ModRow};
use crate::repo::Repo;
use crate::sys::{self, from_wide, wide};

/// The Python launcher's colours, as Windows takes them (0x00BBGGRR).
const fn rgb(hex: u32) -> COLORREF {
    ((hex >> 16) & 0xff) | (hex & 0xff00) | ((hex & 0xff) << 16)
}
const BG: COLORREF = rgb(0x0e1116);
const PANEL: COLORREF = rgb(0x151a22);
const NAV: COLORREF = rgb(0x0a0d12);
const LINE: COLORREF = rgb(0x232b36);
const TEXT: COLORREF = rgb(0xe6e9ee);
const MUTED: COLORREF = rgb(0x8a94a3);
const ACCENT: COLORREF = rgb(0x22c3b0);
const ACCENT_DARK: COLORREF = rgb(0x159a8b);
const DANGER: COLORREF = rgb(0xd9534f);
const PLAY_TEXT: COLORREF = rgb(0x04201c);
const PLAY_HOT: COLORREF = rgb(0x3ad8c5);
const STOP_HOT: COLORREF = rgb(0xe2706c);
const STOP_DOWN: COLORREF = rgb(0xb8433f);
const WHITE: COLORREF = rgb(0xffffff);

const ABOUT: &str = "BobsVI is a compatibility runtime that runs your own copy of the Xbox Series build of GTA VI on a PC: a loader that maps the game's executable and a Direct3D 12 layer that draws its frames on your graphics card. It is an unofficial, independent project. It is not made, endorsed or supported by the game's publisher, and it contains none of the game: you build it from a copy you own, and nothing goes online.

Built on the work of others (full credits in d3d12/README.md):
  - Leonida by NotRexed and Leonida Continued (ProjectLeonida/mandy) with their contributors: the project BobsVI comes from, whose name this code carried until 2026-12-03
  - VIctory by Marvisak and its contributors: the loader, the runtime services, the Direct3D 12 back end, the shader recompiler
  - avatarmanz/VIctory-7900XTX, the fork this one started from
  - fxceless/victory-fork, DexNom/VIctory, Belobug/VIctory-Belobug-AMD, FQY55kai/ZJOU-VICTORY, myokex/victory-amd, and the people named in d3d12/README.md
  - NVIDIA's DLSS and Streamline, which you fetch yourself under NVIDIA's own licences

Licence: GPL-3.0-or-later (the LICENSE file in the repository). The launcher is part of it.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Play,
    Settings,
    Mods,
    Tools,
    About,
}

const PAGES: [(Page, &str); 5] =
    [(Page::Play, "Play"), (Page::Settings, "Settings"), (Page::Mods, "Mods"), (Page::Tools, "Tools"), (Page::About, "About")];

const FOLDERS: [(&str, &str); 3] = [
    ("Game folder", "The folder of your own copy, the one with game_scarlett_master.exe."),
    ("Data folder", "Shader caches and saves. Empty: the default (%LOCALAPPDATA%\\BobsVI\\d3d12)."),
    ("Mods folder", "Empty: the mods folder of this repository."),
];

const CHECKS: [&str; 8] = [
    "DLSS (off = --no-dlss: the picture is stretched)",
    "Ray tracing (--ray-tracing, slower)",
    "Smooth Motion (--smooth-motion, RTX 40/50)",
    "Prepare shaders before starting (off = --no-precompile)",
    "Quality (--quality, slower)",
    "Capture: F9 saves a frame (--capture)",
    "Log to a file (--log)",
    "Precompile every pipeline (--precompile-all, very long the first time)",
];

const CHOICES: [(&str, &str); 4] = [
    // Each start's own default: bobsvi play's is Series X, as play-d3d12.ps1's was.
    ("Console profile", "Series S: far lighter. Default: Series X."),
    ("DLSS mode (--dlss)", "ultra: fastest, softest."),
    ("Frame generation", "DLSS: RTX 40/50. FSR 3: RTX 20/30."),
    ("Resolution (--resolution)", "Not used with a DLSS mode."),
];

const TOOLS: [(&str, &str); 7] = [
    ("Check this PC", "What the game needs here and what is missing (installs nothing)."),
    ("Install what is missing", "bobsvi setup in a window of its own: Rust, the C++ build tools and the rest, asking before each."),
    ("Fetch NVIDIA DLSS files", "Downloads about 70 MB from NVIDIA's GitHub, once."),
    ("Rebuild the runtime", "bobsvi build (a few minutes)."),
    ("Build the faster runtime", "The play build: the same code optimized across crates (a long build). BobsVI starts it once it is there."),
    ("Open the logs folder", ""),
    ("Open the screenshots folder", "The F4 menu's screenshots, else the F9 captures."),
];

const ID_NAV: u16 = 100;
const ID_PLAY: u16 = 200;
const ID_STOP: u16 = 201;
const ID_OUTPUT: u16 = 202;
const ID_SAVE: u16 = 300;
const ID_FOLDER: u16 = 310;
const ID_BROWSE: u16 = 320;
const ID_CHECK: u16 = 330;
const ID_CHOICE: u16 = 340;
const ID_ADAPTER: u16 = 350;
const ID_MODS: u16 = 400;
const ID_MOD_BUTTON: u16 = 410;
const ID_TOOL: u16 = 500;

/// The output box is trimmed from the front past this many characters (the Python launcher's grew without end).
const OUTPUT_MAX: i32 = 2_000_000;
const OUTPUT_KEEP: i32 = 1_500_000;

/// What an owner-drawn control is drawn as.
enum Kind {
    Nav(usize),
    Play,
    Stop,
    Button,
    Check(usize),
    Choice(usize),
}

fn kind(id: u16) -> Kind {
    match id {
        ID_PLAY => Kind::Play,
        ID_STOP => Kind::Stop,
        n if (ID_NAV..ID_NAV + 5).contains(&n) => Kind::Nav((n - ID_NAV) as usize),
        n if (ID_CHECK..ID_CHECK + 8).contains(&n) => Kind::Check((n - ID_CHECK) as usize),
        n if (ID_CHOICE..ID_CHOICE + 4).contains(&n) => Kind::Choice((n - ID_CHOICE) as usize),
        _ => Kind::Button,
    }
}

fn check_value(s: &Settings, i: usize) -> bool {
    match i {
        0 => s.dlss,
        1 => s.ray_tracing,
        2 => s.smooth_motion,
        3 => s.precompile,
        4 => s.quality,
        5 => s.capture,
        6 => s.log,
        _ => s.precompile_all,
    }
}

fn toggle_check(s: &mut Settings, i: usize) {
    let flag = match i {
        0 => &mut s.dlss,
        1 => &mut s.ray_tracing,
        2 => &mut s.smooth_motion,
        3 => &mut s.precompile,
        4 => &mut s.quality,
        5 => &mut s.capture,
        6 => &mut s.log,
        _ => &mut s.precompile_all,
    };
    *flag = !*flag;
}

fn choice_values(i: usize) -> Vec<&'static str> {
    let with_default = |values: &[&'static str]| {
        std::iter::once("default").chain(values.iter().copied().filter(|v| !v.is_empty())).collect()
    };
    match i {
        0 => launcher::PROFILES.to_vec(),
        1 => with_default(&launcher::DLSS_MODES),
        2 => launcher::FRAME_CHOICES.to_vec(),
        _ => with_default(&launcher::RESOLUTIONS),
    }
}

fn choice_value(s: &Settings, i: usize) -> String {
    let or_default = |v: &str| if v.is_empty() { "default".to_owned() } else { v.to_owned() };
    match i {
        0 => s.profile().to_owned(),
        1 => or_default(&s.dlss_mode),
        2 => s.frames(),
        _ => or_default(&s.resolution),
    }
}

fn set_choice(s: &mut Settings, i: usize, value: &str) {
    let plain = if value == "default" { String::new() } else { value.to_owned() };
    match i {
        0 => s.set_profile(value),
        1 => s.dlss_mode = plain,
        2 => s.set_frames(value),
        _ => s.resolution = plain,
    }
}

/// Lines from the reader threads, for the window's timer.
enum Msg {
    Line(u64, String),
    Exit(u64, i32),
}

/// A command started from the window: Stop ends its job, which holds it and everything it started.
struct Running {
    id: u64,
    job: Option<sys::Job>,
    pid: u32,
}

impl Running {
    fn stop(&self) {
        match &self.job {
            Some(job) => job.terminate(),
            // Not in a job (Windows refused it): the process itself at least.
            None => terminate_pid(self.pid),
        }
    }
}

struct Fonts {
    ui: HFONT,
    bold: HFONT,
    nav: HFONT,
    brand: HFONT,
    small: HFONT,
    title: HFONT,
    hero: HFONT,
    sub: HFONT,
    play: HFONT,
    stop: HFONT,
    mono: HFONT,
}

struct Controls {
    nav: [HWND; 5],
    play: HWND,
    stop: HWND,
    output: HWND,
    save: HWND,
    folders: [HWND; 3],
    browse: [HWND; 3],
    checks: [HWND; 8],
    choices: [HWND; 4],
    adapter: HWND,
    mods: HWND,
    mod_buttons: [HWND; 3],
    tools: [HWND; 7],
}

impl Controls {
    fn all(&self) -> Vec<HWND> {
        let mut all = self.buttons();
        all.extend([self.output, self.adapter, self.mods]);
        all.extend(self.folders);
        all
    }

    /// The owner-drawn ones, which follow the mouse.
    fn buttons(&self) -> Vec<HWND> {
        let mut all: Vec<HWND> = self.nav.to_vec();
        all.extend([self.play, self.stop, self.save]);
        all.extend(self.browse);
        all.extend(self.checks);
        all.extend(self.choices);
        all.extend(self.mod_buttons);
        all.extend(self.tools);
        all
    }
}

struct App {
    repo: Repo,
    repo_given: bool,
    exe: PathBuf,
    elevated: bool,
    dpi: i32,
    hwnd: Cell<HWND>,
    fonts: Fonts,
    brush_nav: gdi::HBRUSH,
    brush_panel: gdi::HBRUSH,
    ctl: OnceCell<Controls>,
    page: Cell<Page>,
    settings: RefCell<Settings>,
    status: RefCell<String>,
    hint: RefCell<String>,
    saved_note: RefCell<String>,
    game_note: RefCell<(String, COLORREF)>,
    mods_note: RefCell<String>,
    mods: RefCell<Vec<ModRow>>,
    running: RefCell<Option<Running>>,
    what: RefCell<String>,
    next_id: Cell<u64>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    hot: Cell<HWND>,
    menu_items: RefCell<Vec<&'static str>>,
    menu_checked: Cell<usize>,
}

impl App {
    /// Logical pixels (the Python launcher's sizes) at this screen's DPI.
    fn d(&self, v: i32) -> i32 {
        (v * self.dpi + 48) / 96
    }

    fn ctl(&self) -> &Controls {
        self.ctl.get().expect("the controls are made before the window shows")
    }
}

/// Set by the panic hook: from then on the window procedure only hands messages to Windows.
static PANICKED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

fn app() -> Option<Rc<App>> {
    APP.with(|a| a.borrow().clone())
}

/// A message box for when there is no window (the repository was not found).
pub fn fatal(text: &str) {
    message_box(std::ptr::null_mut(), BRAND, text, wm::MB_ICONERROR);
}

/// Opens the launcher window and runs it until it is closed.
pub fn run(repo: &Repo) -> i32 {
    // One box, then the end: the box runs a message loop of its own, and the window's messages it hands on must
    // not reach code that may fail the same way again (they go to DefWindowProc once PANICKED is set).
    std::panic::set_hook(Box::new(|info| {
        if PANICKED.swap(true, Ordering::SeqCst) {
            return;
        }
        // Started from a terminal, the terminal shows it too (with no console the write goes nowhere).
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("bobsvi: {info}\n"));
        message_box(std::ptr::null_mut(), BRAND, &format!("The launcher stopped on an error:\n\n{info}"), wm::MB_ICONERROR);
        std::process::exit(101);
    }));
    set_dpi_aware();
    com_init();
    let dpi = screen_dpi();
    let font = |pt: i32, bold: bool, face: &str| make_font(pt, bold, face, dpi);
    let fonts = Fonts {
        ui: font(10, false, "Segoe UI"),
        bold: font(10, true, "Segoe UI"),
        nav: font(12, false, "Segoe UI"),
        brand: font(17, true, "Segoe UI"),
        small: font(8, false, "Segoe UI"),
        title: font(20, true, "Segoe UI"),
        hero: font(44, true, "Segoe UI"),
        sub: font(12, false, "Segoe UI"),
        play: font(18, true, "Segoe UI"),
        stop: font(12, true, "Segoe UI"),
        mono: font(9, false, "Consolas"),
    };
    let (tx, rx) = channel();
    let repo_given = std::env::args_os().any(|a| a == "--repo" || a.to_string_lossy().starts_with("--repo="));
    let app = Rc::new(App {
        repo: repo.clone(),
        repo_given,
        exe: std::env::current_exe().unwrap_or_else(|_| PathBuf::from("bobsvi.exe")),
        elevated: sys::elevated(),
        dpi,
        hwnd: Cell::new(std::ptr::null_mut()),
        fonts,
        brush_nav: solid_brush(NAV),
        brush_panel: solid_brush(PANEL),
        ctl: OnceCell::new(),
        page: Cell::new(Page::Play),
        settings: RefCell::new(launcher::load(&launcher::config_path())),
        status: RefCell::new("Ready".into()),
        hint: RefCell::new(String::new()),
        saved_note: RefCell::new(String::new()),
        game_note: RefCell::new((String::new(), TEXT)),
        mods_note: RefCell::new(String::new()),
        mods: RefCell::new(Vec::new()),
        running: RefCell::new(None),
        what: RefCell::new(String::new()),
        next_id: Cell::new(1),
        tx,
        rx,
        hot: Cell::new(std::ptr::null_mut()),
        menu_items: RefCell::new(Vec::new()),
        menu_checked: Cell::new(0),
    });
    APP.with(|a| *a.borrow_mut() = Some(app.clone()));

    let title = format!("{BRAND} Launcher{}", if app.elevated { " (administrator)" } else { "" });
    let hwnd = make_main_window(&title, app.d(1100), app.d(700));
    if hwnd.is_null() {
        fatal("Could not open the launcher window.");
        return 1;
    }
    app.hwnd.set(hwnd);
    dark_title_bar(hwnd);
    let controls = make_controls(&app, hwnd);
    let _ = app.ctl.set(controls);
    refresh_hint(&app);
    check_game(&app);
    place_controls(&app);
    // Focus rectangles show once the keyboard is used (Tab), as in a dialog.
    send(hwnd, wm::WM_CHANGEUISTATE, (wm::UIS_SET | (wm::UISF_HIDEFOCUS << 16)) as usize, 0);
    show_window(hwnd, wm::SW_SHOWDEFAULT);
    set_timer(hwnd, 1, 100);
    message_loop(hwnd);
    APP.with(|a| *a.borrow_mut() = None);
    0
}

fn make_controls(app: &App, hwnd: HWND) -> Controls {
    let owner = (wm::WS_CHILD | wm::WS_TABSTOP) | wm::BS_OWNERDRAW as u32;
    let button = |id: u16, text: &str| make_child(hwnd, "BUTTON", text, owner, id, app.fonts.ui);
    let settings = app.settings.borrow().clone();
    let edit_style = wm::WS_CHILD | wm::WS_TABSTOP | wm::ES_AUTOHSCROLL as u32;
    let folder_values = [settings.game_dir.as_str(), settings.data_dir.as_str(), settings.mods_dir.as_str()];
    let output = make_child(
        hwnd,
        "EDIT",
        "",
        wm::WS_CHILD | wm::WS_VSCROLL | (wm::ES_MULTILINE | wm::ES_READONLY | wm::ES_AUTOVSCROLL) as u32,
        ID_OUTPUT,
        app.fonts.mono,
    );
    send(output, ctl::EM_SETLIMITTEXT, 0x7FFF_FFFE, 0);
    dark_scrollbars(output);
    let mods = make_child(
        hwnd,
        "LISTBOX",
        "",
        wm::WS_CHILD | wm::WS_TABSTOP | wm::WS_VSCROLL | (wm::LBS_OWNERDRAWFIXED | wm::LBS_NOTIFY | wm::LBS_NOINTEGRALHEIGHT) as u32,
        ID_MODS,
        app.fonts.ui,
    );
    dark_scrollbars(mods);
    Controls {
        nav: std::array::from_fn(|i| button(ID_NAV + i as u16, PAGES[i].1)),
        play: button(ID_PLAY, "PLAY"),
        stop: button(ID_STOP, "Stop"),
        output,
        save: button(ID_SAVE, "Save"),
        folders: std::array::from_fn(|i| make_child(hwnd, "EDIT", folder_values[i], edit_style, ID_FOLDER + i as u16, app.fonts.ui)),
        browse: std::array::from_fn(|i| button(ID_BROWSE + i as u16, "Browse ...")),
        checks: std::array::from_fn(|i| button(ID_CHECK + i as u16, CHECKS[i])),
        choices: std::array::from_fn(|i| button(ID_CHOICE + i as u16, "")),
        adapter: make_child(hwnd, "EDIT", &settings.adapter, edit_style, ID_ADAPTER, app.fonts.ui),
        mods,
        mod_buttons: std::array::from_fn(|i| {
            button(ID_MOD_BUTTON + i as u16, ["Enable / disable", "Refresh", "Open the mods folder"][i])
        }),
        tools: std::array::from_fn(|i| button(ID_TOOL + i as u16, TOOLS[i].0)),
    }
}

// ---------------------------------------------------------------- layout

struct Text {
    rect: RECT,
    text: String,
    font: HFONT,
    color: COLORREF,
    flags: u32,
}

/// One page as laid out at one size: where the controls go, and what is painted around them.
#[derive(Default)]
struct Scene {
    place: Vec<(HWND, RECT)>,
    /// Filled rectangles, with a border colour when they have one, painted in order.
    fills: Vec<(RECT, COLORREF, Option<COLORREF>)>,
    texts: Vec<Text>,
    hero: Option<RECT>,
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w.max(0), bottom: y + h.max(0) }
}

fn inset(r: RECT, dx: i32, dy: i32) -> RECT {
    RECT { left: r.left + dx, top: r.top + dy, right: (r.right - dx).max(r.left + dx), bottom: (r.bottom - dy).max(r.top + dy) }
}

const LEFT_LINE: u32 = gdi::DT_LEFT | gdi::DT_VCENTER | gdi::DT_SINGLELINE | gdi::DT_NOPREFIX | gdi::DT_END_ELLIPSIS;

impl Scene {
    fn text(&mut self, rect: RECT, text: impl Into<String>, font: HFONT, color: COLORREF, flags: u32) {
        self.texts.push(Text { rect, text: text.into(), font, color, flags });
    }
}

fn client_size(hwnd: HWND) -> (i32, i32) {
    let r = client_rect(hwnd);
    (r.right - r.left, r.bottom - r.top)
}

/// The current page at the window's size.
fn scene(app: &App) -> Scene {
    let c = app.ctl();
    let f = &app.fonts;
    let d = |v: i32| app.d(v);
    let (w, h) = client_size(app.hwnd.get());
    let mut sc = Scene::default();

    // The side bar: the name, the pages, and the line under them.
    let nav_w = d(190);
    sc.fills.push((rect(0, 0, nav_w, h), NAV, None));
    sc.text(rect(d(22), d(26), nav_w - d(30), d(34)), BRAND.to_uppercase(), f.brand, ACCENT, LEFT_LINE);
    sc.text(rect(d(22), d(60), nav_w - d(30), d(20)), "Launcher", f.ui, MUTED, LEFT_LINE);
    for (i, nav) in c.nav.iter().enumerate() {
        sc.place.push((*nav, rect(0, d(104) + i as i32 * d(44), nav_w, d(44))));
    }
    sc.text(
        rect(d(22), h - d(16) - d(30), nav_w - d(44), d(30)),
        "Unofficial. Runs your own copy.",
        f.small,
        MUTED,
        gdi::DT_LEFT | gdi::DT_BOTTOM | gdi::DT_WORDBREAK | gdi::DT_NOPREFIX,
    );

    let x0 = nav_w;
    let cw = w - nav_w;
    let px = x0 + d(28);
    let right = w - d(28);
    let title = |sc: &mut Scene, text: &str| sc.text(rect(px, d(18), d(320), d(44)), text, f.title, TEXT, LEFT_LINE);
    match app.page.get() {
        Page::Play => {
            let hero_h = d(300);
            sc.hero = Some(rect(x0, 0, cw, hero_h));
            sc.text(rect(x0 + d(40), d(56) - d(40), cw - d(80), d(80)), "GTA VI", f.hero, TEXT, LEFT_LINE);
            sc.text(
                rect(x0 + d(42), d(112) - d(14), cw - d(84), d(28)),
                format!("{BRAND}, on the BobsVI runtime (unofficial)"),
                f.sub,
                MUTED,
                LEFT_LINE,
            );
            if app.running.borrow().is_some() {
                sc.place.push((c.stop, rect(x0 + d(40), d(250) - d(48), d(140), d(48))));
            } else {
                sc.place.push((c.play, rect(x0 + d(40), d(250) - d(64), d(200), d(64))));
            }
            let bar_h = d(40);
            sc.fills.push((rect(x0, h - bar_h, cw, bar_h), PANEL, None));
            sc.text(rect(x0 + d(18), h - bar_h, d(340), bar_h), app.status.borrow().clone(), f.bold, TEXT, LEFT_LINE);
            sc.text(
                rect(x0 + d(370), h - bar_h, cw - d(370) - d(18), bar_h),
                app.hint.borrow().clone(),
                f.ui,
                MUTED,
                (LEFT_LINE & !gdi::DT_LEFT & !gdi::DT_END_ELLIPSIS) | gdi::DT_RIGHT | gdi::DT_PATH_ELLIPSIS,
            );
            let top = hero_h + d(14);
            sc.text(rect(x0 + d(24), top, d(200), d(20)), "Output", f.ui, MUTED, LEFT_LINE);
            let frame = rect(x0 + d(24), top + d(24), cw - d(48), h - bar_h - d(12) - (top + d(24)));
            sc.fills.push((frame, NAV, Some(LINE)));
            sc.place.push((c.output, inset(frame, d(8), d(6))));
        }
        Page::Settings => {
            title(&mut sc, "Settings");
            // Save sits by the title: the page does not scroll, and at the window's smallest the bottom is cut off.
            sc.place.push((c.save, rect(right - d(96), d(24), d(96), d(32))));
            sc.text(
                rect(px + d(170), d(18), right - d(110) - (px + d(170)), d(44)),
                app.saved_note.borrow().clone(),
                f.ui,
                MUTED,
                (LEFT_LINE & !gdi::DT_LEFT) | gdi::DT_RIGHT,
            );
            let label_w = d(130);
            let browse_w = d(104);
            let mut y = d(78);
            for (i, (label, note)) in FOLDERS.iter().enumerate() {
                sc.text(rect(px, y, label_w, d(30)), *label, f.ui, TEXT, LEFT_LINE);
                let field = rect(px + label_w, y, right - browse_w - d(10) - (px + label_w), d(30));
                sc.fills.push((field, NAV, Some(LINE)));
                sc.place.push((c.folders[i], rect(field.left + d(8), y + d(5), field.right - field.left - d(16), d(20))));
                sc.place.push((c.browse[i], rect(right - browse_w, y, browse_w, d(30))));
                y += d(32);
                sc.text(rect(px + label_w, y, right - (px + label_w), d(18)), *note, f.ui, MUTED, LEFT_LINE);
                y += d(20);
                if i == 0 {
                    let (note, color) = app.game_note.borrow().clone();
                    sc.text(rect(px + label_w, y, right - (px + label_w), d(18)), note, f.ui, color, LEFT_LINE);
                    y += d(20);
                }
                y += d(6);
            }
            // The options: the switches of `bobsvi play`, on a panel of their own.
            y += d(4);
            let panel_top = y;
            let panel_at = sc.fills.len();
            sc.fills.push((RECT::default(), PANEL, Some(LINE)));
            sc.text(rect(px + d(16), y + d(8), right - px - d(32), d(24)), "Options (the switches of bobsvi play)", f.bold, TEXT, LEFT_LINE);
            y += d(38);
            let col_w = (right - px - d(32)) / 2;
            for (i, check) in c.checks.iter().enumerate() {
                let (row, col) = (i as i32 / 2, i as i32 % 2);
                sc.place.push((*check, rect(px + d(16) + col * col_w, y + row * d(28), col_w - d(8), d(26))));
            }
            y += 4 * d(28) + d(8);
            let label_w = d(200);
            for (i, (label, note)) in CHOICES.iter().enumerate() {
                sc.text(rect(px + d(16), y, label_w, d(30)), *label, f.ui, TEXT, LEFT_LINE);
                sc.place.push((c.choices[i], rect(px + d(16) + label_w, y, d(150), d(30))));
                let note_x = px + d(16) + label_w + d(162);
                sc.text(rect(note_x, y, right - d(16) - note_x, d(30)), *note, f.ui, MUTED, LEFT_LINE);
                y += d(36);
            }
            sc.text(rect(px + d(16), y, label_w, d(30)), "Graphics card (--adapter)", f.ui, TEXT, LEFT_LINE);
            let field = rect(px + d(16) + label_w, y, d(150), d(30));
            sc.fills.push((field, NAV, Some(LINE)));
            sc.place.push((c.adapter, rect(field.left + d(8), y + d(5), d(150) - d(16), d(20))));
            let note_x = px + d(16) + label_w + d(162);
            sc.text(rect(note_x, y, right - d(16) - note_x, d(30)), "Part of its name (3080) or #1.", f.ui, MUTED, LEFT_LINE);
            y += d(30) + d(14);
            sc.fills[panel_at].0 = rect(px, panel_top, right - px, y - panel_top);
        }
        Page::Mods => {
            title(&mut sc, "Mods");
            sc.text(rect(px, d(62), right - px, d(20)), app.mods_note.borrow().clone(), f.ui, MUTED, LEFT_LINE);
            let head = rect(px, d(92), right - px, d(28));
            sc.fills.push((head, NAV, Some(LINE)));
            for (title, x) in mod_columns(app) {
                sc.text(rect(px + x + d(10), head.top, d(200), d(28)), title, f.ui, MUTED, LEFT_LINE);
            }
            let buttons_y = h - d(22) - d(34);
            let list = rect(px, head.bottom, right - px, buttons_y - d(14) - head.bottom);
            sc.fills.push((inset(list, -1, 0), PANEL, Some(LINE)));
            sc.place.push((c.mods, inset(list, 1, 1)));
            let mut x = px;
            for (button, width) in c.mod_buttons.iter().zip([150, 100, 190]) {
                sc.place.push((*button, rect(x, buttons_y, d(width), d(34))));
                x += d(width) + d(8);
            }
        }
        Page::Tools => {
            title(&mut sc, "Tools");
            let mut y = d(76);
            for (i, (_, note)) in TOOLS.iter().enumerate() {
                sc.place.push((c.tools[i], rect(px, y, d(240), d(34))));
                let note = if i == 5 { launcher::logs_dir().display().to_string() } else { (*note).to_owned() };
                sc.text(rect(px + d(254), y, right - px - d(254), d(34)), note, f.ui, MUTED, LEFT_LINE);
                y += d(46);
            }
        }
        Page::About => {
            title(&mut sc, "About");
            let width = (right - px).min(d(760));
            sc.text(rect(px, d(78), width, h - d(78) - d(22)), ABOUT, f.ui, TEXT, gdi::DT_LEFT | gdi::DT_WORDBREAK | gdi::DT_NOPREFIX);
        }
    }
    sc
}

/// The mods list's columns: titles and where they start.
fn mod_columns(app: &App) -> [(&'static str, i32); 4] {
    [("Enabled", 0), ("Folder", app.d(80)), ("Name", app.d(280)), ("Swaps", app.d(580))]
}

/// Moves the controls of the current page into place and hides the others.
fn place_controls(app: &App) {
    let sc = scene(app);
    for hwnd in app.ctl().all() {
        match sc.place.iter().find(|(h, _)| *h == hwnd) {
            Some((_, r)) => move_window(hwnd, *r, true),
            None => show_window(hwnd, wm::SW_HIDE),
        }
    }
    invalidate(app.hwnd.get());
    for nav in app.ctl().nav {
        invalidate(nav);
    }
}

fn paint(app: &App, hdc: HDC) {
    let (w, h) = client_size(app.hwnd.get());
    let sc = scene(app);
    let buffer = Buffer::new(hdc, w, h);
    let dc = buffer.dc;
    fill(dc, rect(0, 0, w, h), BG);
    if let Some(hero) = sc.hero {
        gradient(dc, hero);
    }
    for (r, color, border) in &sc.fills {
        fill(dc, *r, *color);
        if let Some(border) = border {
            frame(dc, *r, *border);
        }
    }
    for t in &sc.texts {
        draw_text(dc, &t.text, t.rect, t.font, t.color, t.flags);
    }
    buffer.copy_to(hdc, w, h);
}

/// The hero's colours, from the top's dark teal down to the page's.
fn gradient(hdc: HDC, r: RECT) {
    let (top, bottom) = ([0x0a, 0x2a, 0x33], [0x0e, 0x11, 0x16]);
    let height = (r.bottom - r.top).max(1);
    let mut y = 0;
    while y < height {
        let t = y as f32 / height as f32;
        let c: Vec<u32> = top.iter().zip(bottom).map(|(a, b)| (*a as f32 + (b as f32 - *a as f32) * t) as u32).collect();
        fill(hdc, RECT { left: r.left, top: r.top + y, right: r.right, bottom: r.top + y + 2 }, rgb((c[0] << 16) | (c[1] << 8) | c[2]));
        y += 2;
    }
}

// ---------------------------------------------------------------- drawing the controls

fn draw_item(app: &App, dis: &ctl::DRAWITEMSTRUCT) {
    let hdc = dis.hDC;
    let r = dis.rcItem;
    let f = &app.fonts;
    let d = |v: i32| app.d(v);
    if dis.CtlType == ctl::ODT_MENU {
        let items = app.menu_items.borrow();
        let index = (dis.itemID as usize).wrapping_sub(1);
        let Some(text) = items.get(index) else { return };
        let selected = dis.itemState & ctl::ODS_SELECTED != 0;
        fill(hdc, r, if selected { ACCENT_DARK } else { PANEL });
        if index == app.menu_checked.get() {
            fill(hdc, RECT { right: r.left + d(4), ..r }, ACCENT);
        }
        draw_text(hdc, text, RECT { left: r.left + d(16), ..r }, f.ui, TEXT, LEFT_LINE);
        return;
    }
    if dis.CtlType == ctl::ODT_LISTBOX {
        let mods = app.mods.borrow();
        fill(hdc, r, PANEL);
        let Some(row) = mods.get(dis.itemID as usize) else { return };
        if dis.itemState & ctl::ODS_SELECTED != 0 {
            fill(hdc, r, ACCENT_DARK);
        }
        let cells = [if row.enabled { "yes".to_owned() } else { "no".to_owned() }, row.folder.clone(), row.name.clone(), row.swaps.to_string()];
        let columns = mod_columns(app);
        for (i, cell) in cells.iter().enumerate() {
            let left = r.left + columns[i].1 + d(10);
            let end = columns.get(i + 1).map(|c| r.left + c.1).unwrap_or(r.right);
            draw_text(hdc, cell, RECT { left, right: end - d(6), ..r }, f.ui, TEXT, LEFT_LINE);
        }
        fill(hdc, RECT { top: r.bottom - 1, ..r }, LINE);
        return;
    }
    if dis.CtlType != ctl::ODT_BUTTON {
        return;
    }
    let state = dis.itemState;
    let pressed = state & ctl::ODS_SELECTED != 0;
    let disabled = state & ctl::ODS_DISABLED != 0;
    let focus = state & ctl::ODS_FOCUS != 0 && state & ctl::ODS_NOFOCUSRECT == 0;
    let hot = app.hot.get() == dis.hwndItem;
    let label = window_text(dis.hwndItem);
    let centred = gdi::DT_CENTER | gdi::DT_VCENTER | gdi::DT_SINGLELINE | gdi::DT_NOPREFIX | gdi::DT_END_ELLIPSIS;
    match kind(dis.CtlID as u16) {
        Kind::Nav(i) => {
            let current = PAGES[i].0 == app.page.get();
            fill(hdc, r, if current || hot { PANEL } else { NAV });
            if current {
                fill(hdc, RECT { right: r.left + d(3), ..r }, ACCENT);
            }
            draw_text(hdc, &label, RECT { left: r.left + d(22), ..r }, f.nav, if current { TEXT } else { MUTED }, LEFT_LINE);
            if focus {
                frame(hdc, r, ACCENT_DARK);
            }
        }
        Kind::Play => {
            let bg = if disabled {
                LINE
            } else if pressed {
                ACCENT_DARK
            } else if hot {
                PLAY_HOT
            } else {
                ACCENT
            };
            fill(hdc, r, bg);
            draw_text(hdc, &label, r, f.play, if disabled { MUTED } else { PLAY_TEXT }, centred);
            if focus {
                frame(hdc, inset(r, d(3), d(3)), PLAY_TEXT);
            }
        }
        Kind::Stop => {
            fill(hdc, r, if pressed { STOP_DOWN } else if hot { STOP_HOT } else { DANGER });
            draw_text(hdc, &label, r, f.stop, WHITE, centred);
            if focus {
                frame(hdc, inset(r, d(3), d(3)), WHITE);
            }
        }
        Kind::Button => {
            let bg = if disabled {
                NAV
            } else if pressed {
                ACCENT_DARK
            } else if hot {
                LINE
            } else {
                PANEL
            };
            fill(hdc, r, bg);
            frame(hdc, r, if focus { ACCENT } else { LINE });
            draw_text(hdc, &label, inset(r, d(8), 0), f.ui, if disabled { MUTED } else { TEXT }, centred);
        }
        Kind::Check(i) => {
            let checked = check_value(&app.settings.borrow(), i);
            fill(hdc, r, PANEL);
            let size = d(16);
            let top = r.top + (r.bottom - r.top - size) / 2;
            let tick = rect(r.left + d(2), top, size, size);
            if checked {
                fill(hdc, tick, if hot { PLAY_HOT } else { ACCENT });
                let p = |x: i32, y: i32| POINT { x: tick.left + d(x), y: tick.top + d(y) };
                polyline(hdc, &[p(4, 8), p(7, 11), p(12, 5)], d(2).max(2), PLAY_TEXT);
            } else {
                fill(hdc, tick, NAV);
                frame(hdc, tick, if hot { ACCENT } else { MUTED });
            }
            let text = RECT { left: tick.right + d(10), ..r };
            draw_text(hdc, &label, text, f.ui, TEXT, LEFT_LINE);
            if focus {
                frame(hdc, r, ACCENT_DARK);
            }
        }
        Kind::Choice(i) => {
            let value = choice_value(&app.settings.borrow(), i);
            fill(hdc, r, if pressed { LINE } else { NAV });
            frame(hdc, r, if focus || hot { ACCENT } else { LINE });
            draw_text(hdc, &value, RECT { left: r.left + d(10), right: r.right - d(26), ..r }, f.ui, TEXT, LEFT_LINE);
            // The arrow that says a list opens.
            let (cx, cy) = (r.right - d(14), (r.top + r.bottom) / 2);
            polygon(hdc, &[POINT { x: cx - d(4), y: cy - d(2) }, POINT { x: cx + d(4), y: cy - d(2) }, POINT { x: cx, y: cy + d(3) }], MUTED);
        }
    }
}

fn measure_item(app: &App, mis: &mut ctl::MEASUREITEMSTRUCT) {
    if mis.CtlType == ctl::ODT_MENU {
        let items = app.menu_items.borrow();
        let text = items.get((mis.itemID as usize).wrapping_sub(1)).copied().unwrap_or("");
        mis.itemWidth = (text_width(app.hwnd.get(), text, app.fonts.ui) + app.d(48)).max(app.d(150)) as u32;
        mis.itemHeight = app.d(30) as u32;
    } else {
        mis.itemHeight = app.d(28) as u32;
    }
}

// ---------------------------------------------------------------- what the controls do

fn window_proc_body(app: &App, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    // While the controls are made, Windows already sends their notices (an edit made with text says EN_CHANGE);
    // only the list's row height is needed then.
    if app.ctl.get().is_none() && msg != wm::WM_MEASUREITEM {
        return None;
    }
    match msg {
        wm::WM_ERASEBKGND => Some(1),
        wm::WM_PAINT => {
            with_paint(hwnd, |hdc| paint(app, hdc));
            Some(0)
        }
        wm::WM_SIZE => {
            if app.ctl.get().is_some() {
                place_controls(app);
            }
            Some(0)
        }
        wm::WM_GETMINMAXINFO => {
            // SAFETY: for this message lparam points at the MINMAXINFO Windows reads back after the call.
            let info = unsafe { &mut *(lparam as *mut wm::MINMAXINFO) };
            info.ptMinTrackSize = POINT { x: app.d(900), y: app.d(600) };
            Some(0)
        }
        wm::WM_CTLCOLOREDIT | wm::WM_CTLCOLORSTATIC | wm::WM_CTLCOLORLISTBOX => {
            let hdc = wparam as HDC;
            let (bg, brush) = if msg == wm::WM_CTLCOLORLISTBOX { (PANEL, app.brush_panel) } else { (NAV, app.brush_nav) };
            set_colors(hdc, TEXT, bg);
            Some(brush as LRESULT)
        }
        wm::WM_DRAWITEM => {
            // SAFETY: for this message lparam points at the DRAWITEMSTRUCT of the item being drawn, valid during it.
            let dis = unsafe { &*(lparam as *const ctl::DRAWITEMSTRUCT) };
            draw_item(app, dis);
            Some(1)
        }
        wm::WM_MEASUREITEM => {
            // SAFETY: for this message lparam points at the MEASUREITEMSTRUCT Windows reads back after the call.
            let mis = unsafe { &mut *(lparam as *mut ctl::MEASUREITEMSTRUCT) };
            measure_item(app, mis);
            Some(1)
        }
        wm::WM_SETCURSOR => {
            let under = wparam as HWND;
            let is_button = app.ctl.get().is_some_and(|c| c.buttons().contains(&under));
            if is_button {
                set_hot(app, under);
                set_hand_cursor();
                return Some(1);
            }
            set_hot(app, std::ptr::null_mut());
            None
        }
        wm::WM_TIMER => {
            pump(app);
            Some(0)
        }
        wm::WM_COMMAND => {
            let id = (wparam & 0xffff) as u16;
            let code = ((wparam >> 16) & 0xffff) as u32;
            command(app, id, code);
            Some(0)
        }
        wm::WM_CLOSE => {
            close(app);
            Some(0)
        }
        wm::WM_DESTROY => {
            post_quit();
            Some(0)
        }
        _ => None,
    }
}

extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if !PANICKED.load(Ordering::SeqCst)
        && let Some(app) = app()
        && !app.hwnd.get().is_null()
        && let Some(result) = window_proc_body(&app, hwnd, msg, wparam, lparam)
    {
        return result;
    }
    default_proc(hwnd, msg, wparam, lparam)
}

fn command(app: &App, id: u16, code: u32) {
    let c = app.ctl();
    match id {
        n if (ID_NAV..ID_NAV + 5).contains(&n) => show(app, PAGES[(n - ID_NAV) as usize].0),
        ID_PLAY => play(app),
        ID_STOP => stop(app),
        ID_SAVE => save(app),
        n if (ID_FOLDER..ID_FOLDER + 3).contains(&n) => {
            if n == ID_FOLDER && code == wm::EN_CHANGE {
                check_game(app);
            }
        }
        n if (ID_BROWSE..ID_BROWSE + 3).contains(&n) => browse(app, c.folders[(n - ID_BROWSE) as usize]),
        n if (ID_CHECK..ID_CHECK + 8).contains(&n) => {
            let i = (n - ID_CHECK) as usize;
            toggle_check(&mut app.settings.borrow_mut(), i);
            invalidate(c.checks[i]);
        }
        n if (ID_CHOICE..ID_CHOICE + 4).contains(&n) => choose(app, (n - ID_CHOICE) as usize),
        ID_MODS if code == wm::LBN_DBLCLK => toggle_mod(app),
        ID_MOD_BUTTON => toggle_mod(app),
        n if n == ID_MOD_BUTTON + 1 => refresh_mods(app),
        n if n == ID_MOD_BUTTON + 2 => {
            let dir = launcher::mods_dir_of(&app.settings.borrow(), &app.repo.root);
            open_folder(app, &dir);
        }
        n if (ID_TOOL..ID_TOOL + 7).contains(&n) => tool(app, (n - ID_TOOL) as usize),
        _ => {}
    }
}

fn show(app: &App, page: Page) {
    app.page.set(page);
    if page == Page::Mods {
        refresh_mods(app);
    }
    place_controls(app);
}

fn set_hot(app: &App, hwnd: HWND) {
    let old = app.hot.replace(hwnd);
    if old != hwnd {
        for h in [old, hwnd] {
            if !h.is_null() {
                invalidate(h);
            }
        }
    }
}

fn set_status(app: &App, state: &str) {
    *app.status.borrow_mut() = state.to_owned();
    invalidate(app.hwnd.get());
}

fn refresh_hint(app: &App) {
    let hint = if app.running.borrow().is_some() {
        String::new()
    } else if app.elevated {
        "Opened as administrator: close it and open it with a plain double-click, or the shaders are compiled again while you play".into()
    } else if !launcher::game_exe_present(&app.settings.borrow().game_dir) {
        "Choose your game folder in Settings".into()
    } else if !launcher::runtime_built(&app.repo.root) && !crate::build::cargo_found() {
        "First start: Tools > Install what is missing (Rust and the C++ build tools)".into()
    } else {
        app.settings.borrow().game_dir.clone()
    };
    *app.hint.borrow_mut() = hint;
    invalidate(app.hwnd.get());
}

fn check_game(app: &App) {
    let folder = window_text(app.ctl().folders[0]).trim().to_owned();
    let note = if folder.is_empty() {
        (String::new(), TEXT)
    } else if launcher::game_exe_present(&folder) {
        (format!("Found {EXPECTED_EXE}."), ACCENT)
    } else {
        (format!("{EXPECTED_EXE} is not in this folder."), DANGER)
    };
    *app.game_note.borrow_mut() = note;
    invalidate(app.hwnd.get());
}

/// The text fields into the settings (the check boxes and choices change them as they are clicked).
fn collect(app: &App) {
    let c = app.ctl();
    let folders: Vec<String> = c.folders.iter().map(|h| window_text(*h).trim().to_owned()).collect();
    let adapter = window_text(c.adapter).trim().to_owned();
    let mut s = app.settings.borrow_mut();
    s.game_dir = folders[0].clone();
    s.data_dir = folders[1].clone();
    s.mods_dir = folders[2].clone();
    s.adapter = adapter;
    *s = s.clone().normalised();
}

fn save(app: &App) {
    let c = app.ctl();
    let typed = window_text(c.adapter).trim().to_owned();
    collect(app);
    let settings = app.settings.borrow().clone();
    let path = launcher::config_path();
    let note = match launcher::save(&settings, &path) {
        Ok(()) if typed != settings.adapter => {
            // A name the start's --adapter would not take is dropped: said here instead of saved silently.
            set_window_text(c.adapter, &settings.adapter);
            format!("Saved, without the graphics card '{typed}': use part of its name (letters, digits, spaces) or #1")
        }
        Ok(()) => format!("Saved to {}", path.display()),
        Err(e) => format!("Could not save: {e}"),
    };
    *app.saved_note.borrow_mut() = note;
    refresh_hint(app);
}

fn browse(app: &App, edit: HWND) {
    let current = window_text(edit).trim().to_owned();
    let start = if current.is_empty() { std::env::var("USERPROFILE").unwrap_or_default() } else { current };
    if let Some(folder) = pick_folder(app.hwnd.get(), &start) {
        // EN_CHANGE follows, and with it the game folder's check.
        set_window_text(edit, &folder);
    }
}

fn choose(app: &App, i: usize) {
    let values = choice_values(i);
    let current = choice_value(&app.settings.borrow(), i);
    app.menu_checked.set(values.iter().position(|v| *v == current).unwrap_or(usize::MAX));
    *app.menu_items.borrow_mut() = values.clone();
    let button = app.ctl().choices[i];
    let r = window_rect(button);
    let chosen = popup_menu(app, values.len(), r.left, r.bottom);
    if let Some(value) = chosen.and_then(|n| values.get(n)) {
        set_choice(&mut app.settings.borrow_mut(), i, value);
        for b in app.ctl().choices {
            invalidate(b);
        }
    }
}

fn play(app: &App) {
    if app.running.borrow().is_some() {
        return;
    }
    collect(app);
    let settings = app.settings.borrow().clone();
    let root = app.repo.root.clone();
    if !launcher::game_exe_present(&settings.game_dir) {
        message_box(
            app.hwnd.get(),
            "Game folder",
            &format!("{EXPECTED_EXE} is not in the game folder.\nChoose the folder of your own copy in Settings."),
            wm::MB_ICONWARNING,
        );
        show(app, Page::Settings);
        return;
    }
    if !launcher::runtime_built(&root) && !crate::build::cargo_found() {
        if ask(
            app,
            "First start",
            "The runtime is built on this PC the first time, and that needs Rust and Visual Studio's C++ build tools, which are not installed.\n\nOpen Setup now? It checks this PC and asks before installing each piece.",
            false,
        ) {
            open_setup(app);
        }
        return;
    }
    if app.elevated
        && !ask(
            app,
            "Administrator",
            &format!(
                "{BRAND} was opened as administrator. NVIDIA's driver then keeps the shader cache in another folder, so the shaders prepared in normal starts are compiled again while you play (frames of seconds).\n\nClose the launcher and open it with a plain double-click instead.\n\nPlay as administrator anyway?"
            ),
            true,
        )
    {
        return;
    }
    // BobsVI's starts: profiles\bobsvi.txt as the settings file, and the play build once it is there.
    let settings_file = launcher::brand_settings_file(&root);
    match launcher::play_args(&settings, settings_file.as_deref(), launcher::brand_build(&root)) {
        Ok(args) => start(app, &args, "the game", "Starting"),
        Err(e) => {
            message_box(app.hwnd.get(), "Play", &e, wm::MB_ICONWARNING);
        }
    }
}

fn quote(arg: &str) -> String {
    if arg.contains(' ') { format!("\"{arg}\"") } else { arg.to_owned() }
}

/// Runs `bobsvi <args>` with its output in the Play page's box.
fn start(app: &App, args: &[String], what: &str, state: &str) {
    if app.running.borrow().is_some() {
        message_box(app.hwnd.get(), BRAND, "Something is already running. Stop it first.", wm::MB_ICONINFORMATION);
        return;
    }
    let c = app.ctl();
    let mut full: Vec<String> = Vec::new();
    if app.repo_given {
        full.extend(["--repo".to_owned(), app.repo.root.display().to_string()]);
    }
    full.extend(args.iter().cloned());
    set_window_text(c.output, "");
    let line = std::iter::once(app.exe.display().to_string()).chain(full.iter().cloned()).map(|a| quote(&a)).collect::<Vec<_>>();
    append(app, &format!("> {}\r\n", line.join(" ")));
    let (reader, writer) = match std::io::pipe() {
        Ok(pair) => pair,
        Err(e) => {
            append(app, &format!("Could not start: {e}\r\n"));
            set_status(app, "Could not start");
            return;
        }
    };
    let child = writer.try_clone().and_then(|writer2| {
        let mut command = Command::new(&app.exe);
        command
            .args(&full)
            .current_dir(&app.repo.root)
            .stdin(Stdio::null())
            .stdout(writer)
            .stderr(writer2)
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        // The command holds the pipe's writing ends until it goes: dropped here, so the reader ends with the child.
        command.spawn()
    });
    let child = match child {
        Ok(child) => child,
        Err(e) => {
            append(app, &format!("Could not start: {e}\r\n"));
            set_status(app, "Could not start");
            return;
        }
    };
    let job = sys::Job::new().filter(|job| job.assign(&child));
    let id = app.next_id.get();
    app.next_id.set(id + 1);
    let pid = child.id();
    let tx = app.tx.clone();
    std::thread::spawn(move || read_output(id, reader, child, tx));
    *app.running.borrow_mut() = Some(Running { id, job, pid });
    *app.what.borrow_mut() = what.to_owned();
    set_status(app, state);
    refresh_hint(app);
    show(app, Page::Play);
}

fn read_output(id: u64, out: std::io::PipeReader, mut child: std::process::Child, tx: Sender<Msg>) {
    let mut reader = BufReader::new(out);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if tx.send(Msg::Line(id, String::from_utf8_lossy(&line).into_owned())).is_err() {
                    break;
                }
            }
        }
    }
    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
    let _ = tx.send(Msg::Exit(id, code));
}

/// A line without its colour codes (ESC [ ... letter) and line end.
fn plain_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            continue;
        }
        if c != '\r' && c != '\n' {
            out.push(c);
        }
    }
    out
}

/// The timer: what the reader threads sent, into the box; and the mouse-over cleared when the mouse has left.
fn pump(app: &App) {
    let current = app.running.borrow().as_ref().map(|r| r.id);
    let game = app.what.borrow().as_str() == "the game";
    let before = app.status.borrow().clone();
    let mut state = before.clone();
    let mut text = String::new();
    let mut exit = None;
    while let Ok(msg) = app.rx.try_recv() {
        match msg {
            Msg::Line(id, line) if Some(id) == current => {
                let line = plain_line(&line);
                if game {
                    state = launcher::state_for_line(&state, &line);
                }
                text.push_str(&line);
                text.push_str("\r\n");
            }
            Msg::Exit(id, code) if Some(id) == current => {
                exit = Some(code);
                break;
            }
            _ => {}
        }
    }
    if !text.is_empty() {
        append(app, &text);
    }
    if let Some(code) = exit {
        append(app, &format!("\r\nExited with code {code}.\r\n"));
        state = format!("Exited with code {code}");
        *app.running.borrow_mut() = None;
        refresh_hint(app);
        place_controls(app);
    }
    if state != before {
        set_status(app, &state);
    }
    let hot = app.hot.get();
    if !hot.is_null() && window_under_cursor() != hot {
        set_hot(app, std::ptr::null_mut());
    }
}

fn append(app: &App, text: &str) {
    let out = app.ctl().output;
    let mut len = text_length(out);
    if len > OUTPUT_MAX {
        // The oldest output goes, so that a long session does not grow the box without end.
        replace_range(out, 0, len - OUTPUT_KEEP, "");
        len = text_length(out);
    }
    replace_range(out, len, len, text);
    send(out, ctl::EM_SCROLLCARET, 0, 0);
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn stop(app: &App) {
    if app.running.borrow().is_none() {
        return;
    }
    let what = app.what.borrow().clone();
    if ask(app, "Stop", &format!("Stop {what}? Everything it started is ended."), false) {
        if let Some(running) = app.running.borrow().as_ref() {
            running.stop();
        }
        append(app, "\r\nStopping ...\r\n");
    }
}

fn close(app: &App) {
    if app.running.borrow().is_some() {
        let what = capitalised(&app.what.borrow());
        if !ask(app, BRAND, &format!("{what} is still running. Stop it and close the launcher?"), false) {
            return;
        }
        if let Some(running) = app.running.borrow().as_ref() {
            running.stop();
        }
    }
    collect(app);
    destroy_window(app.hwnd.get());
}

/// `bobsvi setup` in a console window of its own, to answer its questions in.
fn open_setup(app: &App) {
    let mut command = Command::new(&app.exe);
    if app.repo_given {
        command.arg("--repo").arg(&app.repo.root);
    }
    command
        .arg("setup")
        .current_dir(&app.repo.root)
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE);
    if let Err(e) = command.spawn() {
        message_box(app.hwnd.get(), BRAND, &format!("Could not start bobsvi setup: {e}"), wm::MB_ICONERROR);
    }
}

fn open_folder(app: &App, path: &Path) {
    let made = std::fs::create_dir_all(path);
    if made.is_err() || !sys::shell_open(path) {
        let why = made.err().map(|e| format!(": {e}")).unwrap_or_default();
        message_box(app.hwnd.get(), BRAND, &format!("Could not open {}{why}", path.display()), wm::MB_ICONERROR);
    }
}

fn tool(app: &App, i: usize) {
    let (name, what) = match i {
        0 => {
            collect(app);
            ("check", "the check of this PC")
        }
        1 => return open_setup(app),
        2 => {
            let text = "This downloads about 70 MB from NVIDIA's GitHub (DLSS and Streamline, under NVIDIA's own licences).\n\nContinue?";
            if message_box(app.hwnd.get(), "Fetch NVIDIA DLSS files", text, wm::MB_OKCANCEL | wm::MB_ICONINFORMATION) != wm::IDOK {
                return;
            }
            ("get_dlss", "the DLSS download")
        }
        3 => ("build", "the runtime build"),
        4 => ("build_play", "the play build"),
        5 => return open_folder(app, &launcher::logs_dir()),
        _ => {
            let dirs = launcher::screenshot_dirs(&app.repo.root);
            let dir = dirs.iter().find(|d| d.is_dir()).unwrap_or(&dirs[dirs.len() - 1]).clone();
            return open_folder(app, &dir);
        }
    };
    let game = app.settings.borrow().game_dir.clone();
    match launcher::tool_args(name, &game) {
        Ok(args) => start(app, &args, what, &capitalised(what)),
        Err(e) => {
            message_box(app.hwnd.get(), "Tools", &e, wm::MB_ICONINFORMATION);
        }
    };
}

fn refresh_mods(app: &App) {
    let dir = launcher::mods_dir_of(&app.settings.borrow(), &app.repo.root);
    let (rows, errors) = mods::list_mods(&dir);
    let mut note = format!("{} mod(s) in {}", rows.len(), dir.display());
    if let Some(first) = errors.first() {
        note.push_str(&format!("; {} could not be read: {first}", errors.len()));
    }
    let list = app.ctl().mods;
    let selected = send(list, wm::LB_GETCURSEL, 0, 0);
    let count = rows.len();
    *app.mods.borrow_mut() = rows;
    *app.mods_note.borrow_mut() = note;
    send(list, wm::LB_RESETCONTENT, 0, 0);
    for i in 0..count {
        // Owner-drawn without strings: the item's data is its row.
        send(list, wm::LB_ADDSTRING, 0, i as LPARAM);
    }
    if selected >= 0 && (selected as usize) < count {
        send(list, wm::LB_SETCURSEL, selected as WPARAM, 0);
    }
    invalidate(app.hwnd.get());
}

fn toggle_mod(app: &App) {
    let selected = send(app.ctl().mods, wm::LB_GETCURSEL, 0, 0);
    let Some(row) = usize::try_from(selected).ok().and_then(|i| app.mods.borrow().get(i).cloned()) else { return };
    if let Err(e) = mods::set_enabled(&row.path, !row.enabled) {
        message_box(app.hwnd.get(), "Mods", &e, wm::MB_ICONERROR);
    }
    refresh_mods(app);
}

fn ask(app: &App, title: &str, text: &str, warning: bool) -> bool {
    let icon = if warning { wm::MB_ICONWARNING | wm::MB_DEFBUTTON2 } else { wm::MB_ICONINFORMATION };
    message_box(app.hwnd.get(), title, text, wm::MB_YESNO | icon) == wm::IDYES
}

// ---------------------------------------------------------------- Win32, wrapped
//
// Each wrapper is one call. Window handles may be stale (Windows then fails the call), strings are made zero
// terminated by `wide` and outlive the call, and structures are owned by the caller for the call's length.

fn set_dpi_aware() {
    // SAFETY: no arguments; it only changes how this process is scaled.
    unsafe { wm::SetProcessDPIAware() };
}

fn com_init() {
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
    // SAFETY: once, on the window's thread, before the folder dialog (which needs an apartment-threaded COM).
    unsafe { CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) };
}

fn screen_dpi() -> i32 {
    // SAFETY: the screen's device context, given back right after the one question.
    unsafe {
        let hdc = gdi::GetDC(std::ptr::null_mut());
        let dpi = gdi::GetDeviceCaps(hdc, gdi::LOGPIXELSY as i32);
        gdi::ReleaseDC(std::ptr::null_mut(), hdc);
        if dpi > 0 { dpi } else { 96 }
    }
}

fn make_font(points: i32, bold: bool, face: &str, dpi: i32) -> HFONT {
    let face = wide(face);
    let height = -((points * dpi + 36) / 72);
    let weight = if bold { gdi::FW_BOLD } else { gdi::FW_NORMAL } as i32;
    // SAFETY: plain numbers and a zero-terminated face name.
    unsafe {
        gdi::CreateFontW(height, 0, 0, 0, weight, 0, 0, 0, gdi::DEFAULT_CHARSET as u32, 0, 0, gdi::CLEARTYPE_QUALITY as u32, 0, face.as_ptr())
    }
}

fn solid_brush(color: COLORREF) -> gdi::HBRUSH {
    // SAFETY: a colour in, a brush out (kept for the window's life).
    unsafe { gdi::CreateSolidBrush(color) }
}

fn make_main_window(title: &str, width: i32, height: i32) -> HWND {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    let class = wide("BobsVILauncher");
    let title = wide(title);
    // SAFETY: the class is registered with this module's handle and a window procedure that lives for the program;
    // the strings outlive both calls.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let wc = wm::WNDCLASSEXW {
            cbSize: size_of::<wm::WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_ARROW),
            lpszClassName: class.as_ptr(),
            hIcon: wm::LoadIconW(std::ptr::null_mut(), wm::IDI_APPLICATION),
            ..Default::default()
        };
        wm::RegisterClassExW(&wc);
        wm::CreateWindowExW(
            wm::WS_EX_CONTROLPARENT,
            class.as_ptr(),
            title.as_ptr(),
            wm::WS_OVERLAPPEDWINDOW | wm::WS_CLIPCHILDREN,
            wm::CW_USEDEFAULT,
            wm::CW_USEDEFAULT,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    }
}

/// Windows 10 20H1 and later take attribute 20 for a dark title bar, the builds before it 19; older ones neither.
fn dark_title_bar(hwnd: HWND) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    let on: i32 = 1;
    for attribute in [20u32, 19] {
        // SAFETY: a BOOL-sized value the call reads.
        let result = unsafe { DwmSetWindowAttribute(hwnd, attribute, (&on as *const i32).cast(), 4) };
        if result >= 0 {
            break;
        }
    }
}

/// The scroll bars of the output box and the mods list in Explorer's dark look (Windows 10 1809 and later; on others
/// the name is unknown and the call changes nothing).
fn dark_scrollbars(hwnd: HWND) {
    let theme = wide("DarkMode_Explorer");
    // SAFETY: a zero-terminated theme name.
    unsafe { ctl::SetWindowTheme(hwnd, theme.as_ptr(), std::ptr::null()) };
}

fn make_child(parent: HWND, class: &str, text: &str, style: u32, id: u16, font: HFONT) -> HWND {
    let (class, text) = (wide(class), wide(text));
    // SAFETY: a child of the window (the menu argument of a child is its control id); the strings outlive the call.
    let hwnd = unsafe {
        wm::CreateWindowExW(0, class.as_ptr(), text.as_ptr(), style, 0, 0, 0, 0, parent, id as usize as wm::HMENU, std::ptr::null_mut(), std::ptr::null())
    };
    send(hwnd, wm::WM_SETFONT, font as WPARAM, 0);
    hwnd
}

/// A message that carries numbers only (or a handle), never a pointer.
fn send(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the messages sent through here carry no pointers.
    unsafe { wm::SendMessageW(hwnd, msg, wparam, lparam) }
}

fn default_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the message as Windows gave it to the window procedure.
    unsafe { wm::DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn show_window(hwnd: HWND, how: wm::SHOW_WINDOW_CMD) {
    // SAFETY: a window handle and a number.
    unsafe { wm::ShowWindow(hwnd, how) };
}

fn move_window(hwnd: HWND, r: RECT, show: bool) {
    let flags = wm::SWP_NOZORDER | wm::SWP_NOACTIVATE | if show { wm::SWP_SHOWWINDOW } else { 0 };
    // SAFETY: a window handle and numbers.
    unsafe { wm::SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, flags) };
}

fn invalidate(hwnd: HWND) {
    // SAFETY: the whole window, repainted later.
    unsafe { gdi::InvalidateRect(hwnd, std::ptr::null(), 0) };
}

fn destroy_window(hwnd: HWND) {
    // SAFETY: this program's own window.
    unsafe { wm::DestroyWindow(hwnd) };
}

fn post_quit() {
    // SAFETY: a number.
    unsafe { wm::PostQuitMessage(0) };
}

fn set_timer(hwnd: HWND, id: usize, ms: u32) {
    // SAFETY: WM_TIMER to the window, no callback.
    unsafe { wm::SetTimer(hwnd, id, ms, None) };
}

fn set_hand_cursor() {
    // SAFETY: a system cursor, which is shared and never freed.
    unsafe { wm::SetCursor(wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_HAND)) };
}

fn window_under_cursor() -> HWND {
    let mut p = POINT::default();
    // SAFETY: a point the call fills, then given to the next.
    unsafe {
        wm::GetCursorPos(&mut p);
        wm::WindowFromPoint(p)
    }
}

fn client_rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: a rectangle the call fills.
    unsafe { wm::GetClientRect(hwnd, &mut r) };
    r
}

fn window_rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: a rectangle the call fills.
    unsafe { wm::GetWindowRect(hwnd, &mut r) };
    r
}

fn text_length(hwnd: HWND) -> i32 {
    // SAFETY: a window handle.
    unsafe { wm::GetWindowTextLengthW(hwnd) }
}

fn window_text(hwnd: HWND) -> String {
    let mut buf = vec![0u16; text_length(hwnd).max(0) as usize + 1];
    // SAFETY: the buffer and its length.
    let got = unsafe { wm::GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    from_wide(&buf[..got.max(0) as usize])
}

fn set_window_text(hwnd: HWND, text: &str) {
    let text = wide(text);
    // SAFETY: a zero-terminated string, copied by the call.
    unsafe { wm::SetWindowTextW(hwnd, text.as_ptr()) };
}

/// Replaces the characters from `start` to `end` of an edit box with `text`.
fn replace_range(hwnd: HWND, start: i32, end: i32, text: &str) {
    let text = wide(text);
    send(hwnd, ctl::EM_SETSEL, start as WPARAM, end as LPARAM);
    // SAFETY: EM_REPLACESEL reads the zero-terminated string during the call.
    unsafe { wm::SendMessageW(hwnd, ctl::EM_REPLACESEL, 0, text.as_ptr() as LPARAM) };
}

fn message_box(owner: HWND, title: &str, text: &str, style: wm::MESSAGEBOX_STYLE) -> wm::MESSAGEBOX_RESULT {
    let (title, text) = (wide(title), wide(text));
    // SAFETY: zero-terminated strings; the box runs its own loop and comes back with the answer.
    unsafe { wm::MessageBoxW(owner, text.as_ptr(), title.as_ptr(), style) }
}

fn message_loop(hwnd: HWND) {
    let mut msg = wm::MSG::default();
    // SAFETY: the message structure is this function's; IsDialogMessageW gives the window Tab between its controls.
    unsafe {
        while wm::GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if wm::IsDialogMessageW(hwnd, &msg) == 0 {
                wm::TranslateMessage(&msg);
                wm::DispatchMessageW(&msg);
            }
        }
    }
}

fn with_paint(hwnd: HWND, draw: impl FnOnce(HDC)) {
    let mut ps = gdi::PAINTSTRUCT::default();
    // SAFETY: BeginPaint and EndPaint in pairs, with the structure this function owns.
    let hdc = unsafe { gdi::BeginPaint(hwnd, &mut ps) };
    if !hdc.is_null() {
        draw(hdc);
    }
    // SAFETY: as above.
    unsafe { gdi::EndPaint(hwnd, &ps) };
}

/// An off-screen copy of the window to paint into, put on the screen in one go.
struct Buffer {
    dc: HDC,
    bitmap: gdi::HBITMAP,
    old: gdi::HGDIOBJ,
}

impl Buffer {
    fn new(hdc: HDC, w: i32, h: i32) -> Self {
        // SAFETY: a memory DC like the window's and a bitmap of its size, selected into it; freed in drop.
        unsafe {
            let dc = gdi::CreateCompatibleDC(hdc);
            let bitmap = gdi::CreateCompatibleBitmap(hdc, w.max(1), h.max(1));
            let old = gdi::SelectObject(dc, bitmap);
            Self { dc, bitmap, old }
        }
    }

    fn copy_to(&self, hdc: HDC, w: i32, h: i32) {
        // SAFETY: both DCs are alive.
        unsafe { gdi::BitBlt(hdc, 0, 0, w, h, self.dc, 0, 0, gdi::SRCCOPY) };
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: what new made, given back in the reverse order.
        unsafe {
            gdi::SelectObject(self.dc, self.old);
            gdi::DeleteObject(self.bitmap);
            gdi::DeleteDC(self.dc);
        }
    }
}

fn fill(hdc: HDC, r: RECT, color: COLORREF) {
    // SAFETY: a brush made, used and deleted here.
    unsafe {
        let brush = gdi::CreateSolidBrush(color);
        gdi::FillRect(hdc, &r, brush);
        gdi::DeleteObject(brush);
    }
}

fn frame(hdc: HDC, r: RECT, color: COLORREF) {
    // SAFETY: as in fill.
    unsafe {
        let brush = gdi::CreateSolidBrush(color);
        gdi::FrameRect(hdc, &r, brush);
        gdi::DeleteObject(brush);
    }
}

fn draw_text(hdc: HDC, text: &str, r: RECT, font: HFONT, color: COLORREF, flags: u32) {
    if text.is_empty() {
        return;
    }
    // Zero-terminated although the length is passed: an empty Vec's pointer points nowhere, and DrawTextW read
    // through it with DT_END_ELLIPSIS (an access violation in USER32 on the Settings page, 2026-12-03).
    let text = wide(text);
    let len = text.len() as i32 - 1;
    let mut r = r;
    // SAFETY: the font is selected for the call and put back; the text is passed with its length.
    unsafe {
        let old = gdi::SelectObject(hdc, font);
        gdi::SetTextColor(hdc, color);
        gdi::SetBkMode(hdc, gdi::TRANSPARENT as i32);
        gdi::DrawTextW(hdc, text.as_ptr(), len, &mut r, flags);
        gdi::SelectObject(hdc, old);
    }
}

fn set_colors(hdc: HDC, text: COLORREF, bg: COLORREF) {
    // SAFETY: the control's DC, as WM_CTLCOLOR* hands it over.
    unsafe {
        gdi::SetTextColor(hdc, text);
        gdi::SetBkColor(hdc, bg);
    }
}

fn polyline(hdc: HDC, points: &[POINT], width: i32, color: COLORREF) {
    // SAFETY: a pen made, selected, put back and deleted here; the points are passed with their count.
    unsafe {
        let pen = gdi::CreatePen(gdi::PS_SOLID, width, color);
        let old = gdi::SelectObject(hdc, pen);
        gdi::Polyline(hdc, points.as_ptr(), points.len() as i32);
        gdi::SelectObject(hdc, old);
        gdi::DeleteObject(pen);
    }
}

fn polygon(hdc: HDC, points: &[POINT], color: COLORREF) {
    // SAFETY: as in polyline, with a brush as well.
    unsafe {
        let pen = gdi::CreatePen(gdi::PS_SOLID, 1, color);
        let brush = gdi::CreateSolidBrush(color);
        let old_pen = gdi::SelectObject(hdc, pen);
        let old_brush = gdi::SelectObject(hdc, brush);
        gdi::Polygon(hdc, points.as_ptr(), points.len() as i32);
        gdi::SelectObject(hdc, old_pen);
        gdi::SelectObject(hdc, old_brush);
        gdi::DeleteObject(pen);
        gdi::DeleteObject(brush);
    }
}

fn text_width(hwnd: HWND, text: &str, font: HFONT) -> i32 {
    let text = wide(text);
    let len = text.len() as i32 - 1;
    let mut size = SIZE::default();
    // SAFETY: the window's DC for one measurement, the font put back and the DC given back.
    unsafe {
        let hdc = gdi::GetDC(hwnd);
        let old = gdi::SelectObject(hdc, font);
        gdi::GetTextExtentPoint32W(hdc, text.as_ptr(), len, &mut size);
        gdi::SelectObject(hdc, old);
        gdi::ReleaseDC(hwnd, hdc);
    }
    size.cx
}

/// A menu of `count` owner-drawn items (their text is in `app.menu_items`) under a choice; the index chosen.
fn popup_menu(app: &App, count: usize, x: i32, y: i32) -> Option<usize> {
    // SAFETY: a menu made, shown and destroyed here; owner-drawn items carry no strings.
    unsafe {
        let menu = wm::CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        let info = wm::MENUINFO {
            cbSize: size_of::<wm::MENUINFO>() as u32,
            fMask: wm::MIM_BACKGROUND,
            hbrBack: app.brush_panel,
            ..Default::default()
        };
        wm::SetMenuInfo(menu, &info);
        for n in 1..=count {
            wm::AppendMenuW(menu, wm::MF_OWNERDRAW, n, std::ptr::null());
        }
        let chosen = wm::TrackPopupMenu(menu, wm::TPM_RETURNCMD | wm::TPM_NONOTIFY, x, y, 0, app.hwnd.get(), std::ptr::null());
        wm::DestroyMenu(menu);
        (chosen > 0).then(|| chosen as usize - 1)
    }
}

/// The folder dialog, opened at `start`.
fn pick_folder(owner: HWND, start: &str) -> Option<String> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        BFFM_INITIALIZED, BFFM_SETSELECTIONW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW,
        SHGetPathFromIDListW,
    };
    unsafe extern "system" fn at_start(hwnd: HWND, msg: u32, _lparam: LPARAM, data: LPARAM) -> i32 {
        if msg == BFFM_INITIALIZED && data != 0 {
            // SAFETY: data is the zero-terminated start folder, alive while the dialog is open.
            unsafe { wm::SendMessageW(hwnd, BFFM_SETSELECTIONW, 1, data) };
        }
        0
    }
    let start = wide(start);
    let title = wide("Choose a folder");
    let mut name = [0u16; 260];
    let info = BROWSEINFOW {
        hwndOwner: owner,
        pszDisplayName: name.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: Some(at_start),
        lParam: start.as_ptr() as LPARAM,
        ..Default::default()
    };
    // SAFETY: the structure and the buffers it points at outlive the dialog; the item list it returns is freed here.
    unsafe {
        let list = SHBrowseForFolderW(&info);
        if list.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let ok = SHGetPathFromIDListW(list, path.as_mut_ptr());
        CoTaskMemFree(list.cast());
        (ok != 0).then(|| from_wide(&path))
    }
}

fn terminate_pid(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    // SAFETY: a handle opened, used once and closed here.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !process.is_null() {
            TerminateProcess(process, 1);
            CloseHandle(process);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_lines_lose_colour_codes() {
        assert_eq!(plain_line("\u{1b}[1m\u{1b}[32m   Compiling\u{1b}[0m runtime_exe\r\n"), "   Compiling runtime_exe");
        assert_eq!(plain_line("50%\r100%\n"), "50%100%");
    }

    #[test]
    fn choices_read_and_write_the_settings() {
        let mut s = Settings::default();
        set_choice(&mut s, 0, "Series S");
        set_choice(&mut s, 1, "ultra");
        set_choice(&mut s, 2, "DLSS 3x");
        set_choice(&mut s, 3, "1440");
        assert_eq!((s.series_s, s.dlss_mode.as_str(), s.frame_gen, s.resolution.as_str()), (true, "ultra", 3, "1440"));
        assert_eq!((0..4).map(|i| choice_value(&s, i)).collect::<Vec<_>>(), ["Series S", "ultra", "DLSS 3x", "1440"]);
        set_choice(&mut s, 1, "default");
        set_choice(&mut s, 3, "default");
        assert_eq!((choice_value(&s, 1), s.resolution.as_str()), ("default".to_owned(), ""));
        assert_eq!(choice_values(3)[0], "default");
        for i in 0..8 {
            let before = check_value(&s, i);
            toggle_check(&mut s, i);
            assert_ne!(before, check_value(&s, i));
        }
    }
}
