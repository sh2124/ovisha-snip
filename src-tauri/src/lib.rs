mod anim;
mod edit;
mod timing;
mod audio;
mod phone;
mod platform;
mod fly;
mod guide;
mod lang;
mod rec;
mod record;
mod scroll;
mod shot;
mod store;
mod update;
mod zoom;

use image::RgbaImage;
use platform::WinRect;
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use store::{Item, Settings, Store, ACTIONS};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_dialog::DialogExt as _;
use tauri_plugin_global_shortcut::{GlobalShortcutExt as _, ShortcutState};

/// One frozen picture of every monitor, kept in memory while the person chooses what to capture.
struct Session {
    token: u64,
    mode: String,
    /// Choosing what to record, not what to snip
    video: bool,
    active: usize,
    shots: Vec<(i32, i32, Arc<RgbaImage>)>,
    windows: Vec<WinRect>,
}

#[derive(Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Toast {
    title: String,
    body: String,
    /// Item to show and mark up
    id: Option<i64>,
    /// What the button says
    button: String,
    count: Option<u64>,
    /// What a QR code says
    code: String,
}

/// The clipboard, with a note of our own last change so that we do not record it as someone else's.
struct Clip {
    board: Option<arboard::Clipboard>,
    own_seq: u64,
    last: Option<Content>,
}

#[derive(Clone, PartialEq)]
enum Content {
    Text(String),
    Picture(Arc<RgbaImage>),
    File(PathBuf),
    Html(String, String),
}

/// A picture that the reader looks at before it is copied, and where its answer goes.
struct CoverJob {
    no: u64,
    png: Vec<u8>,
    answer: Option<std::sync::mpsc::Sender<R<Option<Covered>>>>,
}

/// Private details were found: what covers them, the picture with the covers on it, and how many there are.
struct Covered {
    shapes: String,
    view: RgbaImage,
    places: u32,
}

type LastCut = (Arc<RgbaImage>, Option<i64>, Option<(i32, i32)>);

struct App {
    store: Mutex<Store>,
    clip: Mutex<Clip>,
    session: Mutex<Option<Session>>,
    toast: Mutex<Toast>,
    key_errors: Mutex<HashMap<String, String>>,
    current: AtomicI64,
    token: AtomicU64,
    toast_no: AtomicU64,
    busy: AtomicBool,
    panel_hidden: Mutex<Instant>,
    /// The window that was in front before the clipboard opened
    before_panel: AtomicI64,
    /// Monitor position and area of the last snip, for "Repeat last area"
    last_area: Mutex<Option<(i32, i32, [i32; 4])>>,
    /// Top left corner of the closed floating button, in pixels
    float_at: Mutex<Option<(i32, i32)>>,
    float_grab: Mutex<(i32, i32)>,
    float_menu: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
    settings_tab: Mutex<String>,
    /// Tabs that the main window has not opened yet
    tabs: Mutex<Vec<(String, i64)>>,
    rec: Mutex<Option<rec::Rec>>,
    gif: Mutex<Option<anim::Anim>>,
    /// PNG file of the area whose text is wanted
    to_read: Mutex<Vec<u8>>,
    /// A text is being read
    reading: AtomicBool,
    /// A new snip whose private details are being looked for
    cover: Mutex<Option<CoverJob>>,
    /// One snip at a time is looked at
    covering: Mutex<()>,
    fly: Mutex<Option<fly::Fly>>,
    pins: Mutex<HashMap<u32, fly::Pin>>,
    phone: Mutex<Option<phone::Phone>>,
    /// The newest snip, its number in the history, and where it was on the screen
    last_cut: Mutex<Option<LastCut>>,
}

type R<T> = Result<T, String>;
fn s<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

impl App {
    fn settings(&self) -> Settings {
        self.store.lock().unwrap().settings()
    }

    fn put(&self, c: Content) -> R<()> {
        let mut clip = self.clip.lock().unwrap();
        let mut result = Err("The clipboard is not available".to_string());
        // Another program can hold the clipboard for a moment.
        for _ in 0..10 {
            if clip.board.is_none() {
                clip.board = arboard::Clipboard::new().ok();
            }
            if let Some(b) = clip.board.as_mut() {
                result = match &c {
                    Content::Text(t) => b.set_text(t.clone()),
                    Content::Picture(p) => b.set_image(arboard::ImageData { width: p.width() as usize, height: p.height() as usize, bytes: p.as_raw().into() }),
                    Content::File(p) => b.set().file_list(&[p]),
                    Content::Html(h, text) => b.set_html(h.clone(), Some(text.clone())),
                }
                .map_err(|_| "Another program is using the clipboard. Try again.".to_string());
                if result.is_ok() {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        clip.own_seq = platform::clip_seq();
        clip.last = Some(c);
        result
    }
}

// ---------- windows ----------

fn window<'a>(app: &'a AppHandle, label: &str, title: &str) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let mut args = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows --use-fake-ui-for-media-stream".to_string();
    // For tests, such as a camera that is not real
    if cfg!(debug_assertions) {
        args += &std::env::var("SNIP_BROWSER").map_or(String::new(), |a| format!(" {a}"));
    }
    WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title(title)
        .visible(false)
        .disable_drag_drop_handler()
        // The last one: the camera does not need a second question inside the app, which loads only its own pages.
        // Tauri's own defaults, and: never guess that a window is covered. That guess left the capture screen unpainted.
        .additional_browser_args(&args)
}

const PANEL: (f64, f64) = (336.0, 560.0);
const TOAST: (f64, f64) = (420.0, 80.0);

fn helper_windows(app: &AppHandle) -> tauri::Result<()> {
    window(app, "panel", "Ovisha Snip").inner_size(PANEL.0, PANEL.1).decorations(false).resizable(false).skip_taskbar(true).always_on_top(true).build()?;
    window(app, "toast", "Ovisha Snip message").inner_size(TOAST.0, TOAST.1).decorations(false).resizable(false).skip_taskbar(true).always_on_top(true).transparent(true).shadow(false).focused(false).focusable(false).content_protected(true).build()?;
    window(app, "float", "Ovisha Snip button").inner_size(FLOAT, FLOAT).min_inner_size(20.0, 20.0).decorations(false).resizable(cfg!(target_os = "linux")).skip_taskbar(true).always_on_top(true).transparent(true).shadow(false).focused(false).focusable(false).content_protected(true).build()?;
    fly::make_window(app)?;
    overlays(app, app.available_monitors()?.len())
}

fn overlays(app: &AppHandle, n: usize) -> tauri::Result<()> {
    for i in 0..n {
        let label = format!("overlay-{i}");
        if app.get_webview_window(&label).is_none() {
            window(app, &label, "Ovisha Snip capture").decorations(false).resizable(false).skip_taskbar(true).always_on_top(true).transparent(true).shadow(false).build()?;
        }
    }
    Ok(())
}

// ---------- floating button ----------

/// Size of the closed button's window, shadow included.
const FLOAT: f64 = 56.0;

/// Puts the floating button where the person left it. `length` is its size when open, or 0 when closed.
/// Answers the direction in which it opens, which is always the one with more room.
fn place_float(app: &AppHandle, length: f64) -> &'static str {
    let a = app.state::<App>();
    let Some(w) = app.get_webview_window("float") else { return "left" };
    let vertical = a.settings().float_vertical;
    // Copied, never held: asking about monitors waits for the main thread, which may want the same lock.
    let at = *a.float_at.lock().unwrap();
    let monitors = app.available_monitors().unwrap_or_default();
    let on = |m: &&tauri::Monitor| {
        let (p, z, half) = (m.position(), m.size(), (FLOAT * m.scale_factor() / 2.0) as i32);
        at.is_some_and(|(x, y)| (p.x..p.x + z.width as i32).contains(&(x + half)) && (p.y..p.y + z.height as i32).contains(&(y + half)))
    };
    let known = monitors.iter().find(on).cloned();
    let Some(m) = known.clone().or_else(|| app.primary_monitor().ok().flatten()).or_else(|| monitors.first().cloned()) else { return "left" };
    let (area, k) = (m.work_area(), m.scale_factor());
    let size = (FLOAT * k).round() as i32;
    let (x0, y0) = (area.position.x, area.position.y);
    let (x1, y1) = (x0 + area.size.width as i32 - size, y0 + area.size.height as i32 - size);
    // First time, or its monitor is gone: right edge, a little below the middle.
    let (x, y) = match (&known, at) {
        (Some(_), Some((x, y))) => (x.clamp(x0, x1.max(x0)), y.clamp(y0, y1.max(y0))),
        _ => (x1, y0 + (y1 - y0) * 3 / 5),
    };
    *a.float_at.lock().unwrap() = Some((x, y));
    let side = match vertical {
        true if y - y0 > y1 - y => "up",
        true => "down",
        false if x - x0 > x1 - x => "left",
        false => "right",
    };
    let long = ((length * k).round() as i32).max(size);
    let (px, py, pw, ph) = match side {
        "up" => (x, y + size - long, size, long),
        "down" => (x, y, size, long),
        "left" => (x + size - long, y, long, size),
        _ => (x, y, long, size),
    };
    platform::place(&w, px, py, pw as u32, ph as u32);
    side
}

fn show_float(app: &AppHandle) {
    let recording = app.state::<App>().rec.lock().unwrap().is_some();
    if app.state::<App>().settings().float_on && !recording {
        place_float(app, 0.0);
        let _ = app.emit_to("float", "float", ());
        if let Some(w) = app.get_webview_window("float") {
            let _ = w.show();
        }
    } else {
        hide(app, "float");
    }
}

#[tauri::command(async)]
fn open_float(app: AppHandle, length: f64) -> &'static str {
    place_float(&app, length)
}

/// `start`, then `move` for each mouse move, then `end`. Answers the direction in which it now opens.
#[tauri::command(async)]
fn drag_float(app: AppHandle, phase: String, a: State<App>) -> R<&'static str> {
    let p = app.cursor_position().map_err(s)?;
    let (cx, cy) = (p.x as i32, p.y as i32);
    match phase.as_str() {
        "start" => {
            let (x, y) = a.float_at.lock().unwrap().unwrap_or((cx, cy));
            let k = app.monitor_from_point(p.x, p.y).ok().flatten().map_or(1.0, |m| m.scale_factor());
            let (low, high) = ((12.0 * k) as i32, ((FLOAT - 12.0) * k) as i32);
            *a.float_grab.lock().unwrap() = ((cx - x).clamp(low, high), (cy - y).clamp(low, high));
        }
        phase => {
            let (gx, gy) = *a.float_grab.lock().unwrap();
            *a.float_at.lock().unwrap() = Some((cx - gx, cy - gy));
            if phase == "move" {
                if let Some(w) = app.get_webview_window("float") {
                    let _ = w.set_position(PhysicalPosition::new(cx - gx, cy - gy));
                }
            } else {
                let side = place_float(&app, 0.0);
                let at = *a.float_at.lock().unwrap();
                a.store.lock().unwrap().set_note("float", &serde_json::to_string(&at).map_err(s)?)?;
                return Ok(side);
            }
        }
    }
    Ok("")
}

fn toggle_float(app: &AppHandle) {
    let a = app.state::<App>();
    let mut set = a.settings();
    set.float_on = !set.float_on;
    let on = set.float_on;
    let back = set.keys.get("float").filter(|k| !k.is_empty()).map(|k| format!("{} brings it back.", k.replace('+', " + "))).unwrap_or("Turn it on again in Settings.".into());
    if apply(app, set).is_ok() && !on {
        say(app, "Floating button is off.", &back);
    }
}

/// Everything a shortcut, the tray or the floating button can start.
fn act(app: &AppHandle, what: &str) {
    match what {
        "panel" => toggle_panel(app),
        "float" => toggle_float(app),
        "settings" => {
            let app = app.clone();
            std::thread::spawn(move || open_settings(app, None));
        }
        "home" => {
            let app = app.clone();
            std::thread::spawn(move || open_tab(&app, "home", 0));
        }
        // The same shortcut stops a recording, or finishes a guide.
        "record" | "steps" if rec::stop(app) => {}
        "steps" => {
            let app = app.clone();
            std::thread::spawn(move || rec::start_steps(&app));
        }
        "pin" => {
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(e) = fly::pin(&app, None) {
                    say(&app, "Nothing was pinned.", &e);
                }
            });
        }
        "replies" => {
            show_panel(app);
            let _ = app.emit_to("panel", "replies", ());
        }
        mode if ACTIONS.iter().any(|x| x.0 == mode) => begin(app, mode, 0),
        _ => {}
    }
}

#[tauri::command(async)]
fn do_action(app: AppHandle, what: String) {
    act(&app, &what);
}

fn hide(app: &AppHandle, label: &str) -> bool {
    match app.get_webview_window(label) {
        Some(w) if w.is_visible().unwrap_or(false) => w.hide().is_ok(),
        _ => false,
    }
}

fn cursor_monitor(app: &AppHandle) -> Option<tauri::Monitor> {
    let p = app.cursor_position().ok();
    p.and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten()).or_else(|| app.primary_monitor().ok().flatten())
}

/// Puts a small window in the bottom right corner, above the taskbar.
fn corner(app: &AppHandle, w: &WebviewWindow, width: f64, height: f64) {
    let Some(m) = cursor_monitor(app) else { return };
    let (area, k) = (m.work_area(), m.scale_factor());
    let gap = 16.0;
    let height = height.min(area.size.height as f64 / k - 2.0 * gap);
    let x = area.position.x + area.size.width as i32 - ((width + gap) * k) as i32;
    let y = area.position.y + area.size.height as i32 - ((height + gap) * k) as i32;
    // Twice, because moving to a monitor with another scale also changes the size.
    for _ in 0..2 {
        let _ = w.set_position(PhysicalPosition::new(x, y));
        let _ = w.set_size(LogicalSize::new(width, height));
    }
}

fn show_panel(app: &AppHandle) {
    hide(app, "toast");
    if let Some(w) = app.get_webview_window("panel") {
        if !w.is_visible().unwrap_or(false) {
            app.state::<App>().before_panel.store(platform::front(), SeqCst);
        }
        corner(app, &w, PANEL.0, PANEL.1);
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to("panel", "items", ());
    }
}

fn toggle_panel(app: &AppHandle) {
    let a = app.state::<App>();
    if a.busy.load(SeqCst) {
        return;
    }
    // A click on the tray icon first takes the focus away, which hides the panel.
    if !hide(app, "panel") && a.panel_hidden.lock().unwrap().elapsed() > Duration::from_millis(350) {
        show_panel(app);
    }
}

fn toast(app: &AppHandle, t: Toast, secs: u64) {
    let a = app.state::<App>();
    let no = a.toast_no.fetch_add(1, SeqCst) + 1;
    *a.toast.lock().unwrap() = t;
    if let Some(w) = app.get_webview_window("toast") {
        let _ = app.emit_to("toast", "toast", ());
        corner(app, &w, TOAST.0, TOAST.1);
        let _ = w.show();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs));
        if app.state::<App>().toast_no.load(SeqCst) == no {
            hide(&app, "toast");
        }
    });
}

fn say(app: &AppHandle, title: &str, body: &str) {
    toast(app, Toast { title: title.into(), body: body.into(), ..Default::default() }, 4);
}

fn open_window(app: &AppHandle, label: &str, title: &str, w: f64, h: f64) -> R<()> {
    let win = match app.get_webview_window(label) {
        Some(x) => x,
        None => window(app, label, title).inner_size(w, h).min_inner_size(720.0, 460.0).center().build().map_err(s)?,
    };
    let _ = win.unminimize();
    win.show().map_err(s)?;
    win.set_focus().map_err(s)
}

// ---------- capture ----------

/// Keys that choose the mode while capturing.
const MODE_KEYS: [&str; 8] = ["1", "2", "3", "4", "5", "6", "7", "8"];

fn begin(app: &AppHandle, mode: &str, delay: u64) {
    let (app, mode) = (app.clone(), mode.to_string());
    std::thread::spawn(move || {
        let a = app.state::<App>();
        // The last capture may still be flying. That takes less than a second.
        let mut tries = 0;
        while a.busy.swap(true, SeqCst) {
            tries += 1;
            if tries > 45 || a.session.lock().unwrap().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // One thing at a time: while recording, a snip is fine but another recording is not.
        if mode == "record" && a.rec.lock().unwrap().is_some() {
            a.busy.store(false, SeqCst);
            return;
        }
        if let Err(e) = prepare(&app, &a, mode, delay) {
            end(&app);
            say(&app, "That did not work.", &e);
        }
    });
}

fn prepare(app: &AppHandle, a: &App, mode: String, delay: u64) -> R<()> {
    rec::drawing_off(app);
    // Windows leaves most of our own windows out of every picture, so only the others need time to go away.
    // This must be asked before hiding: Windows forgets it for as long as a window is hidden.
    let seen = |label: &str| app.get_webview_window(label).is_some_and(|w| w.is_visible().unwrap_or(false) && !platform::left_out(&w));
    let mut wait = seen("panel") | seen("float") | seen("fly");
    hide(app, "panel");
    hide(app, "float");
    fly::stop(app);
    for left in (1..=delay).rev() {
        toast(app, Toast { title: "Get your screen ready".into(), body: "Open the menu or window you need.".into(), count: Some(left), ..Default::default() }, 20);
        std::thread::sleep(Duration::from_secs(1));
    }
    a.toast_no.fetch_add(1, SeqCst);
    wait |= seen("toast");
    hide(app, "toast");
    if wait {
        // Let Windows finish removing our own windows from the screen.
        std::thread::sleep(Duration::from_millis(180));
    }
    let monitors = app.available_monitors().map_err(s)?;
    let here = cursor_monitor(app).map(|m| *m.position());
    let mut shots = vec![];
    let took = Instant::now();
    for m in &monitors {
        let (p, z) = (m.position(), m.size());
        shots.push((p.x, p.y, Arc::new(platform::capture(p.x, p.y, z.width, z.height)?)));
    }
    timing::note("freezing the screens", took.elapsed(), &format!("{} screens", shots.len()));
    if shots.is_empty() {
        return Err("No screen was found".into());
    }
    let active = monitors.iter().position(|m| Some(*m.position()) == here).unwrap_or(0);
    // These two need no choice, so they do not open the capture screen.
    let repeat = *a.last_area.lock().unwrap();
    let direct = match (mode.as_str(), repeat) {
        ("full", _) => Some((active, [0, 0, i32::MAX, i32::MAX])),
        ("repeat", Some((x, y, r))) => shots.iter().position(|q| (q.0, q.1) == (x, y)).map(|i| (i, r)),
        _ => None,
    };
    if let Some((i, rect)) = direct {
        let cut = shot::cut(&shots[i].2, rect, None).ok_or("That area is no longer on the screen")?;
        end(app);
        return take_snip(app, cut, Some((shots[i].0 + rect[0].max(0), shots[i].1 + rect[1].max(0))));
    }
    let video = mode == "record";
    let mode = if video || mode == "repeat" { "area".into() } else { mode };
    let token = a.token.fetch_add(1, SeqCst) + 1;
    let windows = platform::windows();
    *a.session.lock().unwrap() = Some(Session { token, mode, video, active, shots, windows });

    // Esc must work even if another program still has the keyboard.
    let _ = app.global_shortcut().on_shortcut("Escape", |app, _, e| {
        if e.state == ShortcutState::Pressed {
            let app = app.clone();
            std::thread::spawn(move || end(&app));
        }
    });
    for key in MODE_KEYS {
        let _ = app.global_shortcut().on_shortcut(key, move |app, _, e| {
            if e.state == ShortcutState::Pressed {
                let _ = app.emit_to(format!("overlay-{active}"), "key", key);
            }
        });
    }
    overlays(app, monitors.len()).map_err(s)?;
    for (i, m) in monitors.iter().enumerate() {
        let label = format!("overlay-{i}");
        if let Some(w) = app.get_webview_window(&label) {
            for _ in 0..2 {
                let _ = w.set_position(*m.position());
                let _ = w.set_size(*m.size());
            }
            let _ = app.emit_to(&label, "capture", ());
        }
    }
    if video {
        rec::warm(app);
    }
    // If the capture screen never appears, do not leave the app stuck.
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(8));
        let a = app.state::<App>();
        let same = a.session.lock().unwrap().as_ref().is_some_and(|x| x.token == token);
        let seen = (0..9).any(|i| app.get_webview_window(&format!("overlay-{i}")).is_some_and(|w| w.is_visible().unwrap_or(false)));
        if same && !seen {
            end(&app);
            say(&app, "Could not open the capture screen.", "Please try again.");
        }
    });
    Ok(())
}

/// Closes the capture screens and hands over the frozen picture.
fn end(app: &AppHandle) -> Option<Session> {
    let ses = lift(app);
    tidy(app, ses.is_some());
    ses
}

/// The part of `end` that the person sees.
fn lift(app: &AppHandle) -> Option<Session> {
    let ses = app.state::<App>().session.lock().unwrap().take();
    for (label, w) in app.webview_windows() {
        if label.starts_with("overlay-") {
            let _ = w.hide();
        }
    }
    ses
}

/// The part of `end` that takes time. A new capture waits for it.
fn tidy(app: &AppHandle, keys: bool) {
    if keys {
        for key in MODE_KEYS.iter().chain(&["Escape"]) {
            let _ = app.global_shortcut().unregister(*key);
        }
    }
    app.state::<App>().busy.store(false, SeqCst);
    show_float(app);
}

#[derive(Serialize)]
struct OverlayState {
    token: u64,
    mode: String,
    video: bool,
    active: bool,
    windows: Vec<WinRect>,
    /// Number of screens, to offer each one for a recording
    screens: usize,
}

#[tauri::command]
fn overlay_state(index: usize, a: State<App>) -> Option<OverlayState> {
    let g = a.session.lock().unwrap();
    let ses = g.as_ref()?;
    let (ox, oy, img) = ses.shots.get(index)?;
    let windows = ses.windows.iter().filter_map(|w| shot::on_monitor(w, *ox, *oy, img.width() as i32, img.height() as i32)).collect();
    Some(OverlayState { token: ses.token, mode: ses.mode.clone(), video: ses.video, active: index == ses.active, windows, screens: ses.shots.len() })
}

#[tauri::command]
fn overlay_ready(app: AppHandle, win: WebviewWindow, index: usize, token: u64, a: State<App>) {
    let active = match a.session.lock().unwrap().as_ref() {
        Some(x) if x.token == token => x.active == index,
        _ => return,
    };
    let _ = win.show();
    if let Some(m) = app.available_monitors().ok().and_then(|m| m.into_iter().nth(index)) {
        let _ = win.set_position(*m.position());
        let _ = win.set_size(PhysicalSize::new(m.size().width, m.size().height));
    }
    if active {
        let _ = win.set_focus();
    }
}

#[tauri::command(async)]
fn start_capture(app: AppHandle, mode: String, delay: u64, a: State<App>) {
    let open = a.session.lock().unwrap().is_some();
    if open {
        end(&app);
    }
    begin(&app, &mode, delay.min(60));
}

#[tauri::command(async)]
fn cancel_capture(app: AppHandle) {
    end(&app);
}

/// `points` is the outline of a freeform snip, in pixels of that monitor.
#[tauri::command(async)]
fn finish_region(app: AppHandle, index: usize, rect: [i32; 4], points: Option<Vec<[f32; 2]>>, read_text: bool) -> R<()> {
    let Some(ses) = lift(&app) else { return Ok(()) };
    show_float(&app);
    let h = app.clone();
    std::thread::spawn(move || {
        // Letting go of the keys is instant on Windows. Elsewhere it stops the animation for a moment, so it waits.
        if cfg!(not(windows)) {
            std::thread::sleep(fly::FLIGHT + Duration::from_millis(550));
        }
        tidy(&h, true);
    });
    let (x, y, img) = ses.shots.get(index).ok_or("That screen is gone")?;
    if points.is_none() && !read_text {
        *app.state::<App>().last_area.lock().unwrap() = Some((*x, *y, rect));
    }
    let Some(cut) = shot::cut(img, rect, points.as_deref()) else { return Ok(()) };
    let at = (x + rect[0].max(0), y + rect[1].max(0));
    let r = if read_text { take_text(&app, &cut, at) } else { take_snip(&app, cut, Some(at)) };
    if let Err(e) = &r {
        say(&app, "That did not work.", e);
    }
    r
}

/// The reader runs inside the clipboard window, which is always there. It answers with `text_done`.
fn take_text(app: &AppHandle, cut: &RgbaImage, at: (i32, i32)) -> R<()> {
    let a = app.state::<App>();
    let wait = fly::fly(app, cut, at.0, at.1, cut.width(), cut.height());
    if let Some(code) = fly::qr(cut) {
        keep_text(app, "text", &code)?;
        std::thread::sleep(wait);
        toast(app, code_toast(code, None), 8);
        return Ok(());
    }
    let mut file = std::io::Cursor::new(vec![]);
    cut.write_to(&mut file, image::ImageFormat::Png).map_err(s)?;
    *a.to_read.lock().unwrap() = file.into_inner();
    a.reading.store(true, SeqCst);
    app.emit_to("panel", "read", ()).map_err(s)?;
    std::thread::sleep(wait);
    if a.reading.load(SeqCst) {
        say(app, "Reading the text", "This takes a moment.");
    }
    Ok(())
}

/// The picture that is waiting to be read
#[tauri::command(async)]
fn text_job(a: State<App>) -> tauri::ipc::Response {
    tauri::ipc::Response::new(std::mem::take(&mut *a.to_read.lock().unwrap()))
}

#[tauri::command(async)]
fn text_done(app: AppHandle, text: String, error: String) {
    app.state::<App>().reading.store(false, SeqCst);
    let r = if !error.is_empty() {
        Err(error)
    } else if text.trim().is_empty() {
        return say(&app, "No text found.", "Try a larger or clearer area.");
    } else {
        keep_text(&app, "text", &text)
    };
    match r {
        Ok(()) => say(&app, "Text copied.", "Press Ctrl + V to paste it."),
        Err(e) => say(&app, "That did not work.", &e),
    }
}

fn language_path(app: &AppHandle, code: &str) -> R<PathBuf> {
    if code.is_empty() || code.len() > 12 || !code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        return Err("This language is not known".into());
    }
    Ok(app.path().app_local_data_dir().map_err(s)?.join("languages").join(format!("{code}.gz")))
}

/// English, Hindi and Marathi are part of the app. Others are downloaded once, when the person adds them.
#[tauri::command(async)]
fn add_language(app: AppHandle, code: String) -> R<()> {
    let path = language_path(&app, &code)?;
    if path.exists() {
        return Ok(());
    }
    let mut from = "https://cdn.jsdelivr.net/npm/@tesseract.js-data".to_string();
    if cfg!(debug_assertions) {
        from = std::env::var("SNIP_LANGUAGES").unwrap_or(from);
    }
    let url = format!("{from}/{code}@1.0.0/4.0.0_best_int/{code}.traineddata.gz");
    // On a thread of its own: this kind of request may not run where Tauri runs commands.
    let get = move || -> reqwest::Result<Vec<u8>> {
        let web = reqwest::blocking::Client::builder().connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(180)).build()?;
        Ok(web.get(url).send()?.error_for_status()?.bytes()?.to_vec())
    };
    let data = std::thread::spawn(get).join().ok().and_then(|r| r.ok()).ok_or("The language could not be downloaded. Check your internet connection and try again.")?;
    if !data.starts_with(&[0x1f, 0x8b]) {
        return Err("The downloaded language is damaged. Try again.".into());
    }
    std::fs::create_dir_all(path.parent().unwrap()).map_err(s)?;
    let part = path.with_extension("part");
    std::fs::write(&part, &data).map_err(s)?;
    std::fs::rename(part, path).map_err(s)
}

#[tauri::command(async)]
fn language(app: AppHandle, code: String) -> R<tauri::ipc::Response> {
    std::fs::read(language_path(&app, &code)?).map(tauri::ipc::Response::new).map_err(|_| "A language is missing. Remove it in Settings and add it again.".into())
}

fn keep_text(app: &AppHandle, kind: &str, text: &str) -> R<()> {
    let a = app.state::<App>();
    a.put(Content::Text(text.into()))?;
    let set = a.settings();
    let id = if set.save_text { a.store.lock().unwrap().add_text(kind, text, set.limit)? } else { 0 };
    a.current.store(id, SeqCst);
    changed(app);
    Ok(())
}

fn code_toast(code: String, id: Option<i64>) -> Toast {
    let button = if fly::is_link(&code) { "Open" } else { "Copy text" };
    let title = if id.is_none() { "QR code copied." } else { "QR code found." };
    Toast { title: title.into(), body: code.chars().take(120).collect(), button: button.into(), id, code, ..Default::default() }
}

/// `at` is the place of the snip on the desktop, to start the flight there.
fn take_snip(app: &AppHandle, cut: RgbaImage, at: Option<(i32, i32)>) -> R<()> {
    let size = (cut.width(), cut.height());
    take_picture(app, cut, at, size)
}

/// `size` is how large it was on the screen. A scrolling capture is longer than that.
fn take_picture(app: &AppHandle, cut: RgbaImage, at: Option<(i32, i32)>, size: (u32, u32)) -> R<()> {
    let a = app.state::<App>();
    let cut = Arc::new(cut);
    // It starts to fly at once. Copying and saving happen meanwhile.
    let started = Instant::now();
    let wait = at.map_or(Duration::ZERO, |(x, y)| fly::fly(app, &cut, x, y, size.0, size.1));
    let look = cut.clone();
    let code = std::thread::spawn(move || fly::qr(&look));
    let set = a.settings();
    // Nothing is copied before private details are covered. When nobody could look, the person decides.
    let covered = if set.hide_private { cover(app, &cut, wait) } else { Ok(None) };
    let (covered, unsure) = match covered {
        Ok(c) => (c, None),
        Err(e) => (None, Some(e)),
    };
    let places = covered.as_ref().map_or(0, |c| c.places);
    let (shapes, view) = covered.map_or((None, cut.clone()), |c| (Some(c.shapes), Arc::new(c.view)));
    // Clipboard first: it should be ready to paste before anything else happens.
    if unsure.is_none() {
        a.put(Content::Picture(view.clone()))?;
    }
    let id = if set.save_snips { Some(Store::add_picture(&a.store, "snip", &cut, set.limit)?) } else { None };
    if let (Some(id), Some(shapes)) = (id, &shapes) {
        a.store.lock().unwrap().save_markup(id, shapes, &view)?;
    }
    if unsure.is_none() {
        a.current.store(id.unwrap_or(0), SeqCst);
    }
    *a.last_cut.lock().unwrap() = Some((view.clone(), id, at));
    changed(app);
    let button = if id.is_some() { "Mark up" } else { "" };
    if let Some(e) = unsure {
        eprintln!("private details: {e}");
        toast(app, Toast { title: "The snip was not copied.".into(), body: "It could not be checked for private details.".into(), id, button: button.into(), ..Default::default() }, 8);
        return Ok(());
    }
    let no = a.toast_no.load(SeqCst);
    let mut body = "Press Ctrl + V to paste it.".to_string();
    match places {
        0 => {}
        1 => body = "1 place hidden.".into(),
        n => body = format!("{n} places hidden."),
    }
    if set.save_file {
        let hidden = places > 0;
        body = match save_to_pictures(app, &view) {
            Ok(()) if hidden => body,
            Ok(()) => "Also saved in your Pictures folder.".into(),
            Err(e) => format!("The file could not be saved: {e}"),
        };
    }
    let code = code.join().unwrap_or_default();
    std::thread::sleep(wait.saturating_sub(started.elapsed()));
    // Another message or the next capture came in the meantime.
    if a.toast_no.load(SeqCst) != no || a.session.lock().unwrap().is_some() {
        return Ok(());
    }
    match code {
        Some(c) if places == 0 => toast(app, code_toast(c, id), 8),
        _ => toast(app, Toast { title: "Snip copied.".into(), body, id, button: button.into(), ..Default::default() }, 5),
    }
    Ok(())
}

/// Looks for phone numbers and emails in a new snip and covers them. The reader runs inside the clipboard window,
/// as for `take_text`. `None` when there is nothing to cover.
fn cover(app: &AppHandle, cut: &RgbaImage, flight: Duration) -> R<Option<Covered>> {
    let a = app.state::<App>();
    let _one = a.covering.lock().unwrap();
    let mut file = std::io::Cursor::new(vec![]);
    cut.write_to(&mut file, image::ImageFormat::Png).map_err(s)?;
    let (tx, rx) = std::sync::mpsc::channel();
    let no = a.token.fetch_add(1, SeqCst) + 1;
    *a.cover.lock().unwrap() = Some(CoverJob { no, png: file.into_inner(), answer: Some(tx) });
    app.emit_to("panel", "cover", no).map_err(s)?;
    // Most snips take a second or two. Long ones are read in parts.
    let parts = cut.width() as u64 * cut.height() as u64 / 2_000_000;
    let end = Instant::now() + Duration::from_secs(40 + 12 * parts);
    let r = match rx.recv_timeout(flight + Duration::from_millis(400)) {
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            if a.session.lock().unwrap().is_none() {
                toast(app, Toast { title: "Looking for private details".into(), body: "The snip is copied in a moment.".into(), ..Default::default() }, 150);
            }
            rx.recv_timeout(end.saturating_duration_since(Instant::now()))
        }
        r => r,
    };
    *a.cover.lock().unwrap() = None;
    r.map_err(|_| "The text reader did not answer".to_string())?
}

/// The picture to look at, for the job with this number
#[tauri::command(async)]
fn cover_job(no: u64, a: State<App>) -> R<tauri::ipc::Response> {
    let mut g = a.cover.lock().unwrap();
    let job = g.as_mut().filter(|j| j.no == no).ok_or("This snip is no longer waiting")?;
    Ok(tauri::ipc::Response::new(std::mem::take(&mut job.png)))
}

/// Headers: `x-no`, `x-places` and `x-error`. Body, when there is something to cover: as for `save_markup`.
#[tauri::command(async)]
fn cover_done(app: AppHandle, req: tauri::ipc::Request<'_>) -> R<()> {
    let head = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let places: u32 = head("x-places").parse().unwrap_or(0);
    let answer = if !head("x-error").is_empty() {
        Err(head("x-error"))
    } else if places == 0 {
        Ok(None)
    } else {
        finished(&req).map(|(shapes, view)| Some(Covered { shapes: shapes.into(), view, places }))
    };
    let a = app.state::<App>();
    let mut g = a.cover.lock().unwrap();
    if let Some(tx) = g.as_mut().filter(|j| j.no.to_string() == head("x-no")).and_then(|j| j.answer.take()) {
        let _ = tx.send(answer);
    }
    Ok(())
}

fn save_to_pictures(app: &AppHandle, img: &RgbaImage) -> R<()> {
    let dir = app.path().picture_dir().map_err(s)?.join("Ovisha Snip");
    std::fs::create_dir_all(&dir).map_err(s)?;
    img.save(free_path(&dir, &file_name("Snip", "png"))).map_err(s)
}

fn file_name(what: &str, ext: &str) -> String {
    format!("{what} {}.{ext}", chrono::Local::now().format("%Y-%m-%d %H.%M.%S"))
}

/// Asks where to save. `None` when the person cancels.
fn ask_where(app: &AppHandle, win: &WebviewWindow, name: &str) -> R<Option<PathBuf>> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("SNIP_SAVE_DIR") {
        return Ok(Some(PathBuf::from(dir).join(name)));
    }
    let ext = name.rsplit('.').next().unwrap_or("");
    let kind = match ext {
        "png" => "PNG picture",
        "mp4" => "MP4 video",
        "gif" => "GIF",
        "pdf" => "PDF",
        "docx" => "Word document",
        "pptx" => "PowerPoint presentation",
        _ => "Web page",
    };
    let set = app.state::<App>().settings();
    let tr = |t: &str| lang::tr(lang::of(&set), t);
    let path = app.dialog().file().set_parent(win).set_title(tr("Save")).set_file_name(name).add_filter(tr(kind), &[ext]).blocking_save_file();
    path.map(|p| p.into_path().map_err(s)).transpose()
}

/// A path that is not taken yet: `name.png`, `name (2).png`, and so on.
fn free_path(dir: &std::path::Path, name: &str) -> PathBuf {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    (1..).map(|i| dir.join(if i == 1 { name.to_string() } else { format!("{stem} ({i}).{ext}") })).find(|p| !p.exists()).unwrap()
}

#[tauri::command(async)]
fn finish_color(app: AppHandle, hex: String) -> R<()> {
    end(&app);
    keep_text(&app, "color", &hex)?;
    fly::catch(&app);
    say(&app, "Color copied.", &hex);
    Ok(())
}

// ---------- history ----------

fn changed(app: &AppHandle) {
    let _ = app.emit("items", ());
}

/// Runs after another program changes the clipboard.
fn clipboard_changed(app: &AppHandle) {
    let a = app.state::<App>();
    let content = {
        let mut clip = a.clip.lock().unwrap();
        let seq = platform::clip_seq();
        if cfg!(windows) && seq == clip.own_seq {
            return;
        }
        clip.own_seq = seq;
        if platform::clip_private() {
            clip.last = None;
            None
        } else {
            let mut found = None;
            for _ in 0..5 {
                if clip.board.is_none() {
                    clip.board = arboard::Clipboard::new().ok();
                }
                let Some(b) = clip.board.as_mut() else { break };
                // Text first: spreadsheets put a picture next to the text.
                found = match b.get_text() {
                    Ok(t) if !t.is_empty() => Some(Content::Text(t)),
                    _ => b.get_image().ok().and_then(|i| RgbaImage::from_raw(i.width as u32, i.height as u32, i.bytes.into_owned())).map(|i| Content::Picture(Arc::new(i))),
                };
                if found.is_some() || !cfg!(windows) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            if !cfg!(windows) && found == clip.last {
                return;
            }
            clip.last = found.clone();
            found
        }
    };
    let set = a.settings();
    let blocked = platform::clip_sources().iter().any(|x| set.blocked.iter().any(|b| b.eq_ignore_ascii_case(x)));
    let id = match content {
        _ if blocked => Ok(0),
        Some(Content::Text(t)) if set.save_text && !t.trim().is_empty() && t.len() <= 1_000_000 => a.store.lock().unwrap().add_text("text", &t, set.limit),
        Some(Content::Picture(p)) if set.save_images && p.width() > 0 && p.height() > 0 => Store::add_picture(&a.store, "image", &p, set.limit),
        _ => Ok(0),
    };
    a.current.store(id.unwrap_or(0), SeqCst);
    changed(app);
}

#[derive(Serialize)]
struct Items {
    items: Vec<Item>,
    current: i64,
    folders: Vec<store::Folder>,
}

#[tauri::command(async)]
fn list_items(a: State<App>) -> R<Items> {
    let st = a.store.lock().unwrap();
    Ok(Items { items: st.list()?, current: a.current.load(SeqCst), folders: st.folders()? })
}

#[tauri::command(async)]
fn folder(app: AppHandle, what: String, id: i64, name: String, a: State<App>) -> R<i64> {
    let r = a.store.lock().unwrap().folder(&what, id, &name)?;
    changed(&app);
    let _ = app.emit("guides", ());
    Ok(r)
}

#[tauri::command(async)]
fn sort_items(app: AppHandle, items: Vec<i64>, guides: Vec<i64>, folder: Option<i64>, tag: Option<String>, on: bool, a: State<App>) -> R<()> {
    a.store.lock().unwrap().sort(&items, &guides, folder, tag.as_deref(), on)?;
    changed(&app);
    let _ = app.emit("guides", ());
    Ok(())
}

#[tauri::command(async)]
fn edit_text(app: AppHandle, id: i64, text: String, a: State<App>) -> R<()> {
    a.store.lock().unwrap().edit_text(id, &text)?;
    changed(&app);
    Ok(())
}

/// Where suggestions and bug reports go.
const MAILBOX: &str = "akshaylokhande2124@gmail.com";
/// Longer web addresses are cut by some browsers.
const LONGEST_URL: usize = 7000;

#[tauri::command]
fn mailbox() -> &'static str {
    MAILBOX
}

fn web_escape(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Opens an email in Gmail or the mail app, ready to send. When the message is too long for a web address,
/// it is copied instead, and the result is false.
#[tauri::command(async)]
fn write_email(app: AppHandle, subject: String, body: String, gmail: bool) -> R<bool> {
    let head = if gmail { format!("https://mail.google.com/mail/?view=cm&fs=1&to={}&su={}", web_escape(MAILBOX), web_escape(&subject)) } else { format!("mailto:{MAILBOX}?subject={}", web_escape(&subject)) };
    let with_body = format!("{head}&body={}", web_escape(&body));
    let fits = with_body.len() <= LONGEST_URL;
    if !fits {
        app.state::<App>().put(Content::Text(body))?;
    }
    platform::open_url(if fits { &with_body } else { &head })?;
    Ok(fits)
}

/// Opens Google Translate in the browser. A long text is cut, and the result is then false.
#[tauri::command(async)]
fn translate(text: String, to: String) -> R<bool> {
    let head = format!("https://translate.google.com/?sl=auto&tl={}&op=translate&text=", web_escape(&to));
    let mut cut = text.trim().to_string();
    let mut whole = true;
    while head.len() + web_escape(&cut).len() > LONGEST_URL {
        whole = false;
        let keep = cut.char_indices().nth(cut.chars().count() * 9 / 10).map_or(0, |(i, _)| i);
        cut.truncate(keep);
    }
    platform::open_url(&format!("{head}{}", web_escape(&cut)))?;
    Ok(whole)
}

/// The size from Measure is copied as text, such as `320 × 48`.
#[tauri::command(async)]
fn finish_measure(app: AppHandle, text: String) -> R<()> {
    end(&app);
    keep_text(&app, "text", &text)?;
    say(&app, "Size copied.", &text);
    Ok(())
}

#[tauri::command(async)]
fn copy_item(app: AppHandle, id: i64, a: State<App>) -> R<()> {
    let (item, content) = {
        let st = a.store.lock().unwrap();
        let it = st.get(id)?;
        let c = match &it.text {
            Some(t) => Content::Text(t.clone()),
            None if it.kind == "video" => Content::File(rec::shared_copy(&app, &st, &it)?),
            None => Content::Picture(Arc::new(st.picture(id)?)),
        };
        (it, c)
    };
    a.put(content)?;
    a.current.store(id, SeqCst);
    a.store.lock().unwrap().touch(id)?;
    changed(&app);
    hide(&app, "panel");
    let title = match item.kind.as_str() {
        "text" => "Text copied.",
        "color" => "Color copied.",
        "image" => "Picture copied.",
        "video" => "Video copied.",
        _ => "Snip copied.",
    };
    say(&app, title, "Press Ctrl + V to paste it.");
    Ok(())
}

/// A picture to look for text in, when nothing more important is going on.
#[tauri::command(async)]
fn next_unread(a: State<App>) -> Option<i64> {
    if !a.settings().read_pictures || a.busy.load(SeqCst) || a.rec.lock().unwrap().is_some() {
        return None;
    }
    a.store.lock().unwrap().unread()
}

#[tauri::command(async)]
fn set_found(app: AppHandle, id: i64, text: String, a: State<App>) -> R<()> {
    let short: String = text.chars().take(6000).collect();
    a.store.lock().unwrap().set_found(id, &short)?;
    let _ = app.emit_to("main", "items", ());
    Ok(())
}

#[tauri::command(async)]
fn pin_item(app: AppHandle, id: i64, on: bool, a: State<App>) -> R<()> {
    a.store.lock().unwrap().pin(id, on)?;
    changed(&app);
    Ok(())
}

#[tauri::command(async)]
fn remove_items(app: AppHandle, ids: Vec<i64>, a: State<App>) -> R<()> {
    a.store.lock().unwrap().remove(&ids)?;
    changed(&app);
    Ok(())
}

#[tauri::command(async)]
fn clear_items(app: AppHandle, a: State<App>) -> R<usize> {
    let n = a.store.lock().unwrap().clear()?;
    changed(&app);
    Ok(n)
}

#[tauri::command(async)]
fn undo_remove(app: AppHandle, a: State<App>) -> R<()> {
    a.store.lock().unwrap().undo()?;
    changed(&app);
    Ok(())
}

// ---------- mark up ----------

/// Opens something as a tab of the main window. `home` only shows the window.
fn open_tab(app: &AppHandle, kind: &str, id: i64) -> R<()> {
    hide(app, "toast");
    hide(app, "panel");
    app.state::<App>().tabs.lock().unwrap().push((kind.into(), id));
    open_window(app, "main", "Ovisha Snip", 1040.0, 680.0)?;
    let _ = app.emit_to("main", "tabs", ());
    Ok(())
}

#[tauri::command(async)]
fn take_tabs(a: State<App>) -> Vec<(String, i64)> {
    std::mem::take(&mut *a.tabs.lock().unwrap())
}

#[tauri::command(async)]
fn open_editor(app: AppHandle, id: i64, a: State<App>) -> R<()> {
    let kind = a.store.lock().unwrap().get(id)?.kind;
    open_tab(&app, if kind == "video" { "video" } else { "snip" }, id)
}

#[tauri::command(async)]
fn get_item(id: i64, a: State<App>) -> R<Item> {
    a.store.lock().unwrap().get(id)
}

#[tauri::command(async)]
fn storage(a: State<App>) -> u64 {
    a.store.lock().unwrap().size()
}

#[tauri::command(async)]
fn copy_text(app: AppHandle, text: String) -> R<()> {
    keep_text(&app, "text", &text)
}

/// Small things the screens keep: saved replies, the logo and color for guides, and the text of the teleprompter.
const KEPT: [&str; 3] = ["replies", "brand", "script"];

#[tauri::command(async)]
fn get_kept(what: String, a: State<App>) -> Option<String> {
    a.store.lock().unwrap().note(&what).filter(|_| KEPT.contains(&what.as_str()))
}

#[tauri::command(async)]
fn set_kept(app: AppHandle, what: String, value: String, a: State<App>) -> R<()> {
    if !KEPT.contains(&what.as_str()) || value.len() > 3_000_000 {
        return Err("This is too large to keep".into());
    }
    a.store.lock().unwrap().set_note(&what, &value)?;
    let _ = app.emit("kept", what);
    Ok(())
}

/// Puts a saved reply into the program that was used before the clipboard opened.
#[tauri::command(async)]
fn paste_reply(app: AppHandle, text: String, a: State<App>) -> R<()> {
    a.put(Content::Text(text))?;
    a.current.store(0, SeqCst);
    changed(&app);
    hide(&app, "panel");
    platform::paste(a.before_panel.load(SeqCst));
    fly::catch(&app);
    Ok(())
}

#[tauri::command(async)]
fn load_markup(id: i64, a: State<App>) -> R<Option<String>> {
    let st = a.store.lock().unwrap();
    st.get(id)?;
    st.shapes(id)
}

/// Shapes and the finished picture, from the body of a request.
fn finished<'a>(req: &'a tauri::ipc::Request<'_>) -> R<(&'a str, RgbaImage)> {
    let tauri::ipc::InvokeBody::Raw(body) = req.body() else { return Err("The picture did not arrive".into()) };
    let n = body.get(..4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or("The picture did not arrive")?;
    let shapes = body.get(4..4 + n).and_then(|b| std::str::from_utf8(b).ok()).ok_or("The picture did not arrive")?;
    Ok((shapes, image::load_from_memory(&body[4 + n..]).map_err(s)?.to_rgba8()))
}

/// Body: 4 bytes with the length of the shapes, the shapes as JSON, then the finished PNG.
/// Headers: `x-id`, and `x-then` = `copy` or `file`. Answers whether it was done (a save can be cancelled).
#[tauri::command(async)]
fn save_markup(app: AppHandle, win: WebviewWindow, req: tauri::ipc::Request<'_>) -> R<bool> {
    let head = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let id: i64 = head("x-id").parse().map_err(|_| "Unknown snip")?;
    let (shapes, view) = finished(&req)?;

    let a = app.state::<App>();
    a.store.lock().unwrap().save_markup(id, shapes, &view)?;
    changed(&app);
    if head("x-then") == "file" {
        let Some(path) = ask_where(&app, &win, &file_name("Snip", "png"))? else { return Ok(false) };
        view.save_with_format(path, image::ImageFormat::Png).map_err(s)?;
        return Ok(true);
    }
    if head("x-then") == "copy" {
        a.put(Content::Picture(Arc::new(view)))?;
        a.current.store(id, SeqCst);
        changed(&app);
    }
    Ok(true)
}

// ---------- settings ----------

#[tauri::command(async)]
fn get_settings(a: State<App>) -> serde_json::Value {
    let set = a.settings();
    json!({ "lang": lang::of(&set), "settings": set, "defaults": Settings::default(), "keyErrors": *a.key_errors.lock().unwrap(), "tab": *a.settings_tab.lock().unwrap() })
}

#[tauri::command(async)]
fn set_settings(app: AppHandle, settings: Settings) -> R<()> {
    apply(&app, settings)
}

/// Title bars and, through the web view, everything that follows Windows.
fn theme(app: &AppHandle, name: &str) {
    app.set_theme(match name {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    });
}

fn apply(app: &AppHandle, settings: Settings) -> R<()> {
    let a = app.state::<App>();
    let old = a.settings();
    let limit = settings.limit.clamp(5, 2000);
    let new = Settings { limit, ..settings };
    a.store.lock().unwrap().set_settings(&new)?;
    if new.start_with_windows != old.start_with_windows {
        autostart(app, new.start_with_windows);
    }
    if new.keys != old.keys {
        shortcuts(app);
    }
    if new.float_on != old.float_on {
        let menu = a.float_menu.lock().unwrap().clone();
        if let Some(m) = menu {
            let _ = m.set_checked(new.float_on);
        }
    }
    if lang::of(&new) != lang::of(&old) {
        if let Some(t) = app.tray_by_id("tray") {
            let _ = tray_menu(app).map(|m| t.set_menu(Some(m)));
        }
    }
    if new.theme != old.theme {
        theme(app, &new.theme);
    }
    let _ = app.emit("settings", ());
    if (new.float_on, new.float_vertical) != (old.float_on, old.float_vertical) {
        show_float(app);
    }
    changed(app);
    Ok(())
}

/// While a new shortcut is being chosen, the current ones must not react.
#[tauri::command(async)]
fn pause_keys(app: AppHandle, on: bool) {
    if on {
        let _ = app.global_shortcut().unregister_all();
    } else {
        shortcuts(&app);
    }
}

#[tauri::command(async)]
fn running_apps() -> Vec<String> {
    platform::running_apps()
}

#[tauri::command(async)]
fn open_settings(app: AppHandle, tab: Option<String>) -> R<()> {
    hide(&app, "panel");
    if let Some(t) = tab {
        *app.state::<App>().settings_tab.lock().unwrap() = t.clone();
        let _ = app.emit_to("main", "tab", t);
    }
    open_tab(&app, "settings", 0)
}

#[tauri::command]
fn toast_state(a: State<App>) -> Toast {
    a.toast.lock().unwrap().clone()
}

#[tauri::command(async)]
fn hide_window(app: AppHandle, win: WebviewWindow) {
    hide(&app, win.label());
}

/// A test build must not add itself to the programs that start with Windows.
fn autostart(app: &AppHandle, on: bool) {
    if !cfg!(debug_assertions) {
        let m = app.autolaunch();
        let _ = if on { m.enable() } else { m.disable() };
    }
}

fn shortcuts(app: &AppHandle) {
    let a = app.state::<App>();
    let set = a.settings();
    let keys = app.global_shortcut();
    let _ = keys.unregister_all();
    let mut errors = HashMap::new();
    for (name, _) in ACTIONS {
        let Some(key) = set.keys.get(name).filter(|k| !k.is_empty()) else { continue };
        let r = keys.on_shortcut(key.as_str(), move |app, _, e| {
            if e.state == ShortcutState::Pressed {
                act(app, name);
            }
        });
        if r.is_err() {
            errors.insert(name.to_string(), "Another program already uses this shortcut. Choose a different one.".to_string());
        }
    }
    *a.key_errors.lock().unwrap() = errors;
}

fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let set = app.state::<App>().settings();
    let tr = |t: &str| lang::tr(lang::of(&set), t);
    let item = |id: &str, t: &str| MenuItem::with_id(app, id, tr(t), true, None::<&str>);
    let float = CheckMenuItem::with_id(app, "float", tr("Floating button"), true, set.float_on, None::<&str>)?;
    let line = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&item("home", "Open Ovisha Snip")?, &item("area", "New snip")?, &item("record", "Record")?, &item("steps", "Make a guide from clicks")?, &item("scroll", "Scrolling capture")?, &item("text", "Copy text from screen")?, &item("pin", "Pin last snip to the screen")?, &item("panel", "Open clipboard")?, &line, &float, &item("settings", "Settings")?, &item("quit", "Quit")?])?;
    *app.state::<App>().float_menu.lock().unwrap() = Some(float);
    Ok(menu)
}

fn tray(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id("tray")
        .icon(app.default_window_icon().expect("the app has an icon").clone())
        .tooltip("Ovisha Snip")
        .menu(&tray_menu(app)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "panel" => show_panel(app),
            "quit" => rec::finish_and_quit(app),
            id => act(app, id),
        })
        .on_tray_icon_event(|t, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                toggle_panel(t.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// Pictures for the screens: `shot/<monitor>` while capturing, `item/<id>/<orig|view|thumb>` from the history.
fn picture(app: &AppHandle, path: &str) -> Option<(&'static str, Vec<u8>)> {
    let a = app.state::<App>();
    let mut p = path.trim_start_matches('/').split('/');
    match p.next()? {
        "shot" => {
            let i: usize = p.next()?.parse().ok()?;
            let img = a.session.lock().unwrap().as_ref()?.shots.get(i)?.2.clone();
            Some(("image/bmp", shot::bmp(&img)))
        }
        "fly" => Some(("image/bmp", fly::picture(&a, p.next()?.parse().ok()?)?)),
        "pin" => Some(("image/bmp", fly::pin_picture(&a, p.next()?.parse().ok()?)?)),
        "item" => {
            let id: i64 = p.next()?.parse().ok()?;
            let what = p.next().filter(|w| ["orig", "view", "thumb"].contains(w))?;
            let (file, orig) = {
                let st = a.store.lock().unwrap();
                (st.file(id, what), st.file(id, "orig"))
            };
            // A picture without mark-up has only the original.
            let data = std::fs::read(file).or_else(|e| if what == "view" { std::fs::read(orig) } else { Err(e) });
            Some(("image/png", data.ok()?))
        }
        _ => None,
    }
}

pub fn run() {
    let hidden = std::env::args().any(|x| x == "--hidden");
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            // The installer asks the running app to close.
            // `--do record` (or any other action) starts it, for scripts and tests.
            let action = args.iter().position(|x| x == "--do").and_then(|i| args.get(i + 1));
            if args.iter().any(|x| x == "--quit") { rec::finish_and_quit(app) } else if let Some(what) = action { act(app, what) } else { act(app, "home") }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("snip", |ctx, req, done| {
            let app = ctx.app_handle().clone();
            std::thread::spawn(move || {
                let r = tauri::http::Response::builder().header("Access-Control-Allow-Origin", "*").header("Cache-Control", "no-store");
                if let Some(id) = req.uri().path().strip_prefix("/video/").and_then(|p| p.parse().ok()) {
                    let range = req.headers().get("range").and_then(|v| v.to_str().ok());
                    return done.respond(rec::serve(&app, id, range));
                }
                done.respond(match picture(&app, req.uri().path()) {
                    Some((kind, data)) => r.header("Content-Type", kind).body(data).unwrap(),
                    None => r.status(404).body(vec![]).unwrap(),
                });
            });
        })
        .invoke_handler(tauri::generate_handler![
            overlay_state, overlay_ready, start_capture, cancel_capture, finish_region, finish_color, list_items, copy_item, pin_item, remove_items, clear_items, undo_remove, open_editor, load_markup, text_job, text_done, cover_job, cover_done, add_language, language, copy_text, get_kept, set_kept, paste_reply, fly::fly_state, fly::fly_ready, fly::fly_landed, fly::use_code, fly::pin_to_screen, fly::pin_do, save_markup, get_settings,
            set_settings, pause_keys, running_apps, take_tabs, get_item, storage, rec::choose_recording, rec::rec_state, rec::rec_do, rec::cam_do, rec::keys_size, rec::island_size, phone::phone_open, phone::phone_answer, next_unread, set_found, rec::edit_video, rec::stop_edit, folder, sort_items, edit_text, mailbox, write_email, translate, finish_measure, rec::save_video, rec::add_frame, rec::gif_start, rec::gif_frame, rec::gif_end, guide::list_guides, guide::get_guide, guide::new_guide, guide::save_guide, guide::remove_guide, guide::add_steps, guide::export_guide, guide::copy_guide, guide::open_guide, update::update_state, update::check_update, update::install_update, open_settings, do_action, open_float, drag_float, toast_state, hide_window
        ])
        .on_window_event(|w, e| {
            if let (WindowEvent::Focused(false), "panel") = (e, w.label()) {
                if std::env::var_os("SNIP_KEEP_PANEL").is_none() {
                    let _ = w.hide();
                    *w.state::<App>().panel_hidden.lock().unwrap() = Instant::now();
                }
            }
        })
        .on_window_event(|w, e| {
            // Closed while choosing a shortcut: bring the shortcuts back.
            if let (WindowEvent::Destroyed, Some(n)) = (e, w.label().strip_prefix("pin-").and_then(|n| n.parse::<u32>().ok())) {
                w.state::<App>().pins.lock().unwrap().remove(&n);
            }
            if let (WindowEvent::Destroyed, "main") = (e, w.label()) {
                let app = w.app_handle().clone();
                std::thread::spawn(move || shortcuts(&app));
            }
        })
        .setup(move |app| {
            if std::env::args().any(|x| x == "--quit") {
                std::process::exit(0); // nothing was running
            }
            let data = app.path().app_local_data_dir()?;
            timing::start(data.clone());
            let store = Store::open(&data)?;
            let start = store.settings().start_with_windows;
            let float_at = store.note("float").and_then(|v| serde_json::from_str(&v).ok());
            app.manage(App {
                store: Mutex::new(store),
                clip: Mutex::new(Clip { board: None, own_seq: platform::clip_seq(), last: None }),
                session: Mutex::new(None),
                toast: Mutex::default(),
                key_errors: Mutex::default(),
                current: AtomicI64::new(0),
                token: AtomicU64::new(0),
                toast_no: AtomicU64::new(0),
                busy: AtomicBool::new(false),
                panel_hidden: Mutex::new(Instant::now()),
                before_panel: AtomicI64::new(0),
                last_area: Mutex::default(),
                float_at: Mutex::new(float_at),
                float_grab: Mutex::default(),
                float_menu: Mutex::default(),
                settings_tab: Mutex::default(),
                tabs: Mutex::default(),
                rec: Mutex::default(),
                gif: Mutex::default(),
                to_read: Mutex::default(),
                reading: AtomicBool::new(false),
                cover: Mutex::default(),
                covering: Mutex::default(),
                fly: Mutex::default(),
                pins: Mutex::default(),
                phone: Mutex::default(),
                last_cut: Mutex::default(),
            });
            let h = app.handle().clone();
            autostart(&h, start);
            shortcuts(&h);
            app.manage(update::Updates::default());
            tray(&h)?;
            theme(&h, &h.state::<App>().settings().theme);
            helper_windows(&h)?;
            show_float(&h);
            let w = h.clone();
            platform::watch_clipboard(move || clipboard_changed(&w));
            update::watch(&h, hidden);
            if !hidden {
                act(&h, "home");
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Ovisha Snip could not start");
    app.run(|_, e| {
        // Closing a window keeps the app in the tray. Only Quit ends it.
        if let tauri::RunEvent::ExitRequested { api, code: None, .. } = e {
            api.prevent_exit();
        }
    });
}

#[cfg(test)]
mod speed {
    //! `cargo test --release speed -- --ignored --nocapture --test-threads 1` prints how long the work of one snip takes.
    use super::*;

    /// Looks like a real screen: flat areas, lines of small "text", and a photo-like corner.
    fn screen(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let n = (x.wrapping_mul(2654435761) ^ (y / 2).wrapping_mul(40503)).wrapping_mul(2246822519) >> 24;
            image::Rgba(if x > w * 3 / 4 && y > h / 2 { [(x / 5 + n / 16) as u8, (y / 4 + n / 20) as u8, (n / 8 + 90) as u8, 255] } else if y % 22 < 11 && x % 400 < 330 && n > 120 { [40, 42, 50, 255] } else { [246, 247, 250, 255] })
        })
    }
    fn time<T>(what: &str, mut f: impl FnMut() -> T) -> T {
        let mut all = vec![];
        let mut r = f();
        for _ in 0..7 {
            let t = Instant::now();
            r = f();
            all.push(t.elapsed());
        }
        all.sort();
        println!("{what:<44} {:>8.1} ms", all[3].as_secs_f64() * 1000.0);
        r
    }

    #[test]
    #[ignore = "only measures"]
    fn work_of_one_snip() {
        for (w, h) in [(1920, 1080), (3840, 2160)] {
            println!("--- {w}x{h}");
            let img = screen(w, h);
            let d = tempfile::tempdir().unwrap();
            let st = Mutex::new(Store::open(d.path()).unwrap());
            time("picture for the capture screen", || shot::bmp(&img));
            time("cut all of it", || shot::cut(&img, [0, 0, w as i32, h as i32], None));
            time("look for a QR code", || fly::qr(&img));
            time("save in the history", || Store::add_picture(&st, "snip", &img, 50).unwrap());
            let st = st.into_inner().unwrap();
            println!("file: {} KB", std::fs::metadata(st.file(st.list().unwrap()[0].id, "orig")).unwrap().len() / 1024);
        }
    }
}
