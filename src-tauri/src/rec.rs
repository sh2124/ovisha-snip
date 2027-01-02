//! Recording in the app: the two small windows, the controls, and what happens with the video.
use crate::record::{self, Control, Options, Target, FPS};
use crate::store::Store;
use crate::*;
use tauri::http::Response;

pub struct Rec {
    target: Target,
    control: Arc<Control>,
    /// `ready`, `on`, `steps` (making a guide from clicks) or `saving`
    stage: &'static str,
    /// Saved moments, or steps
    frames: u32,
    note: String,
    /// Drawing on the screen: `pen`, `arrow` or nothing
    draw: &'static str,
    ink: String,
    /// Seconds left before the recording starts
    wait: u8,
}

static QUITTING: AtomicBool = AtomicBool::new(false);

/// Size of the control island, as its page last measured it
static ISLAND: Mutex<(f64, f64)> = Mutex::new((300.0, 44.0));
/// The camera, for each size
const CAM: [f64; 3] = [150.0, 210.0, 290.0];
/// Large enough to scan the QR code in it
const CAM_CODE: f64 = 330.0;
const KEYS: (f64, f64) = (360.0, 72.0);
const SCRIPT: (f64, f64) = (440.0, 250.0);

/// Makes the control island while the person still chooses what to record, so that it is there in time.
pub fn warm(app: &AppHandle) {
    if app.get_webview_window("rec").is_none() {
        let app = app.clone();
        std::thread::spawn(move || {
            // The capture screen opens first.
            std::thread::sleep(Duration::from_millis(500));
            extra(&app, "rec");
        });
    }
}

/// These are made when a recording first needs them, so that the app starts quickly and stays small.
/// `cam`, `ink` and `keys` are part of the video, so they are not protected from it.
/// Never on the main thread, which has to make the window.
fn extra(app: &AppHandle, label: &str) -> Option<WebviewWindow> {
    // One at a time: two threads may want the same window.
    static MAKING: Mutex<()> = Mutex::new(());
    let _one = MAKING.lock().unwrap();
    if let Some(w) = app.get_webview_window(label) {
        return Some(w);
    }
    let title = format!("Ovisha Snip {}", match label { "cam" => "camera", "ink" => "drawing", "script" => "teleprompter", "rec" => "recording", _ => "keys" });
    if label == "script" {
        // Typed into, so it can take the keyboard. Like the island, it is never in the video.
        return window(app, label, &title).inner_size(SCRIPT.0, SCRIPT.1).min_inner_size(260.0, 140.0).decorations(false).resizable(true).skip_taskbar(true).always_on_top(true).shadow(true).focused(false).content_protected(true).build().ok();
    }
    if label == "rec" {
        // The control island at the top of the screen. Windows leaves it out of every capture, so it is never in a video or a snip.
        let (w, h) = *ISLAND.lock().unwrap();
        return window(app, label, &title).inner_size(w, h).min_inner_size(10.0, 10.0).decorations(false).resizable(cfg!(target_os = "linux")).skip_taskbar(true).always_on_top(true).transparent(true).shadow(false).focused(false).focusable(false).content_protected(true).build().ok();
    }
    window(app, label, &title).inner_size(100.0, 100.0).min_inner_size(10.0, 10.0).decorations(false).resizable(cfg!(target_os = "linux")).skip_taskbar(true).always_on_top(true).transparent(true).shadow(false).focused(false).focusable(false).build().ok()
}

/// At the top in the middle of the screen with the recording, like a notch.
fn place_island(app: &AppHandle, t: &Target) {
    let Some(w) = extra(app, "rec") else { return };
    let (mx, my) = (t.x + t.w as i32 / 2, t.y + t.h as i32 / 2);
    let Some(m) = platform::monitor_at(app, mx as f64, my as f64).or_else(|| platform::primary_monitor(app)) else { return };
    let (area, k) = (m.work_area(), m.scale_factor());
    let (lw, lh) = *ISLAND.lock().unwrap();
    let (iw, ih) = ((lw * k).ceil() as i32, (lh * k).ceil() as i32);
    let x = area.position.x + (area.size.width as i32 - iw) / 2;
    let y = area.position.y + (8.0 * k) as i32;
    let (x, y) = if cfg!(target_os = "linux") { beside(app, t, &m, (iw, ih), (8.0 * k) as i32).unwrap_or((x, y)) } else { (x, y) };
    platform::place(&w, x, y, iw as u32, ih as u32);
    platform::round(&w, iw, ih, ih);
    let _ = w.show();
    platform::place(&w, x, y, iw as u32, ih as u32);
}

/// A place for the island outside the recording: above it, below it, or on another screen.
/// Linux cannot leave a window out of a video, so there it is kept away when there is room.
fn beside(app: &AppHandle, t: &Target, m: &platform::Monitor, (w, h): (i32, i32), gap: i32) -> Option<(i32, i32)> {
    let (p, z) = (m.work_area().position, m.work_area().size);
    let x = (t.x + (t.w as i32 - w) / 2).clamp(p.x, (p.x + z.width as i32 - w).max(p.x));
    let (above, below) = (t.y - h - gap, t.y + t.h as i32 + gap);
    if above >= p.y {
        return Some((x, above));
    }
    if below + h <= p.y + z.height as i32 {
        return Some((x, below));
    }
    let other = platform::monitors(app).into_iter().find(|o| o.position() != m.position())?;
    let (p, z) = (other.work_area().position, other.work_area().size);
    Some((p.x + (z.width as i32 - w) / 2, p.y + gap))
}

/// The island page tells its size whenever what it shows changes.
#[tauri::command(async)]
pub fn island_size(app: AppHandle, w: f64, h: f64, a: State<App>) {
    let w = w.clamp(60.0, 900.0);
    let h = h.clamp(20.0, 200.0);
    *ISLAND.lock().unwrap() = (w, h);
    let t = a.rec.lock().unwrap().as_ref().map(|r| r.target.clone());
    if let Some(t) = t {
        place_island(&app, &t);
    }
}

/// Keeps the island above the camera and the drawing sheet.
fn raise_island(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("rec").filter(|w| w.is_visible().unwrap_or(false)) {
        platform::raise(&w);
    }
}

/// In the left bottom corner of the area, or around its middle when its size changes.
fn place_cam(app: &AppHandle, side: f64) {
    let a = app.state::<App>();
    let Some(w) = app.get_webview_window("cam") else { return };
    let Some(t) = a.rec.lock().unwrap().as_ref().map(|r| r.target.clone()) else { return };
    let mid = (t.x + t.w as i32 / 2, t.y + t.h as i32 / 2);
    let k = platform::monitor_at(app, mid.0 as f64, mid.1 as f64).map_or(1.0, |m| m.scale_factor());
    let d = (side * k).min(t.w.min(t.h) as f64 * 0.8).max(60.0) as i32;
    let shown = w.is_visible().unwrap_or(false);
    let (x, y) = match platform::rect_of(&w).filter(|_| shown) {
        Some([x, y, ww, wh]) => (x + (ww - d) / 2, y + (wh - d) / 2),
        _ => (t.x + (16.0 * k) as i32, t.y + t.h as i32 - d - (16.0 * k) as i32),
    };
    let (x, y) = (x.clamp(t.x, (t.x + t.w as i32 - d).max(t.x)), y.clamp(t.y, (t.y + t.h as i32 - d).max(t.y)));
    platform::place(&w, x, y, d as u32, d as u32);
    // Round, so that the corners around the circle never catch a click.
    platform::round(&w, d, d, d);
}

fn show_cam(app: &AppHandle, on: bool) {
    if on {
        extra(app, "cam");
        let size = app.state::<App>().settings().cam_size.min(2) as usize;
        place_cam(app, CAM[size]);
        if let Some(w) = app.get_webview_window("cam") {
            let _ = w.show();
        }
        place_cam(app, CAM[size]);
        raise_island(app);
    } else {
        hide(app, "cam");
        crate::phone::close(app);
    }
    let _ = app.emit_to("cam", "cam", on);
}

/// Under the island, unless the person has moved it.
fn show_script(app: &AppHandle, on: bool) {
    if !on {
        hide(app, "script");
        return;
    }
    let placed = app.get_webview_window("script").is_some();
    let Some(w) = extra(app, "script") else { return };
    if !placed {
        let t = app.state::<App>().rec.lock().unwrap().as_ref().map(|r| r.target.clone());
        if let Some(m) = t.and_then(|t| platform::monitor_at(app, (t.x + t.w as i32 / 2) as f64, (t.y + t.h as i32 / 2) as f64)) {
            let (area, k) = (m.work_area(), m.scale_factor());
            let (sw, sh) = ((SCRIPT.0 * k) as i32, (SCRIPT.1 * k) as i32);
            let ih = (ISLAND.lock().unwrap().1 * k) as i32;
            platform::set_rect(&w, area.position.x + (area.size.width as i32 - sw) / 2, area.position.y + ih + (20.0 * k) as i32, sw as u32, sh as u32);
        }
    }
    let _ = w.show();
    raise_island(app);
}

/// `drag`, `size` (the next one), `code` (large, for the QR code), `fit` (back to normal) or `close`.
#[tauri::command(async)]
pub fn cam_do(app: AppHandle, win: WebviewWindow, what: String, a: State<App>) -> R<()> {
    let mut set = a.settings();
    match what.as_str() {
        "drag" => win.start_dragging().map_err(s)?,
        "code" => place_cam(&app, CAM_CODE),
        "fit" => place_cam(&app, CAM[set.cam_size.min(2) as usize]),
        "size" => {
            set.cam_size = (set.cam_size + 1) % 3;
            let size = set.cam_size as usize;
            apply(&app, set)?;
            place_cam(&app, CAM[size]);
        }
        _ => {
            set.rec_cam = false;
            apply(&app, set)?;
            show_cam(&app, false);
            tell(&app);
        }
    }
    Ok(())
}

/// Size of the shown shortcut inside its window, in the units of the screen page
static KEYS_SIZE: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));

#[tauri::command]
pub fn keys_size(w: f64, h: f64) {
    *KEYS_SIZE.lock().unwrap() = (w, h);
}

/// The camera and the shown shortcut on the screen. The zoom leaves them alone.
fn fixed(app: &AppHandle) -> Vec<crate::zoom::Fixed> {
    let at = |label: &str| {
        let w = app.get_webview_window(label).filter(|w| w.is_visible().unwrap_or(false))?;
        let [x, y, ww, wh] = platform::rect_of(&w)?;
        Some((x + ww / 2, y + wh / 2, ww.min(wh) / 2, w.scale_factor().unwrap_or(1.0)))
    };
    let mut all = vec![];
    if let Some((x, y, r, _)) = at("cam") {
        all.push([x, y, r, r, r]);
    }
    if let Some((x, y, _, k)) = at("keys") {
        let (w, h) = *KEYS_SIZE.lock().unwrap();
        all.push([x, y, (w * k / 2.0) as i32, (h * k / 2.0) as i32, (13.0 * k) as i32]);
    }
    all
}

/// Turns drawing on or off. What is drawn stays on the screen until it is cleared,
/// but while drawing is off every click goes through the sheet to the programs below.
fn show_ink(app: &AppHandle, t: &Target, on: bool) {
    let _ = app.emit_to("ink", "rec", ());
    if !on {
        if let Some(w) = app.get_webview_window("ink") {
            let _ = w.set_ignore_cursor_events(true);
        }
        let _ = app.global_shortcut().unregister("Escape");
        return;
    }
    if let Some(w) = extra(app, "ink") {
        let _ = w.set_ignore_cursor_events(false);
        platform::place(&w, t.x, t.y, t.w, t.h);
        let _ = w.show();
        platform::place(&w, t.x, t.y, t.w, t.h);
    }
    if let Some(w) = app.get_webview_window("cam").filter(|w| w.is_visible().unwrap_or(false)) {
        platform::raise(&w);
    }
    raise_island(app);
    let _ = app.global_shortcut().on_shortcut("Escape", |app, _, e| {
        if e.state == ShortcutState::Pressed {
            let app = app.clone();
            std::thread::spawn(move || rec_do(app.clone(), "nodraw".into(), app.state()));
        }
    });
}

/// Ends drawing before a snip, which needs the mouse and Esc for itself.
pub fn drawing_off(app: &AppHandle) {
    let drawing = app.state::<App>().rec.lock().unwrap().as_ref().is_some_and(|r| !r.draw.is_empty());
    if drawing {
        let _ = rec_do(app.clone(), "nodraw".into(), app.state());
    }
}

/// Shortcuts that are pressed show up at the bottom of the area.
fn show_keys(app: &AppHandle, t: &Target, stop: Arc<AtomicBool>) {
    let (app, t) = (app.clone(), t.clone());
    std::thread::spawn(move || {
        let shown = Arc::new(AtomicU64::new(0));
        let h = app.clone();
        platform::watch_keys(stop, move |text| {
            let (app, t, shown) = (h.clone(), t.clone(), shown.clone());
            let no = shown.fetch_add(1, SeqCst) + 1;
            // The watcher must be quick, so the rest happens elsewhere.
            std::thread::spawn(move || {
                let Some(w) = extra(&app, "keys") else { return };
                let mid = (t.x + t.w as i32 / 2, t.y + t.h as i32 / 2);
                let k = platform::monitor_at(&app, mid.0 as f64, mid.1 as f64).map_or(1.0, |m| m.scale_factor());
                let (kw, kh) = ((KEYS.0 * k) as i32, (KEYS.1 * k) as i32);
                let _ = app.emit_to("keys", "keys", text);
                platform::place(&w, mid.0 - kw / 2, t.y + t.h as i32 - kh - (20.0 * k) as i32, kw as u32, kh as u32);
                let _ = w.show();
                std::thread::sleep(Duration::from_millis(1500));
                if shown.load(SeqCst) == no {
                    hide(&app, "keys");
                }
            });
        });
        hide(&app, "keys");
    });
}

fn tell(app: &AppHandle) {
    let _ = app.emit_to("rec", "rec", ());
    let _ = app.emit_to("ink", "rec", ());
    let _ = app.emit_to("script", "rec", ());
}

/// The person chose what to record. The island counts down, then the recording starts.
#[tauri::command(async)]
pub fn choose_recording(app: AppHandle, index: usize, rect: [i32; 4], window: Option<i64>, scroll: Option<bool>) -> R<()> {
    let scroll = scroll == Some(true);
    let t = {
        let a = app.state::<App>();
        let g = a.session.lock().unwrap();
        let Some(ses) = g.as_ref() else { return Ok(()) };
        let (x, y, img) = ses.shots.get(index).ok_or("That screen is gone")?;
        // A whole screen may be asked for with any size larger than it.
        let (iw, ih) = (img.width() as i32, img.height() as i32);
        let (rx, ry) = (rect[0].clamp(0, iw - 1), rect[1].clamp(0, ih - 1));
        let (rw, rh) = (rect[2].min(iw - rx), rect[3].min(ih - ry));
        let shift = ses.windows.iter().find(|w| Some(w.id) == window).map_or((0, 0), |w| (x + rx - w.x, y + ry - w.y));
        let full = rx == 0 && ry == 0 && rw >= iw && rh >= ih;
        let k = crate::sharpness(&app, index, img.width());
        let to = |v: i32| (v as f64 / k).round() as i32;
        Target { x: x + to(rx), y: y + to(ry), w: to(rw).max(16) as u32, h: to(rh).max(16) as u32, window, shift, full }
    };
    let set = app.state::<App>().settings();
    let wait = if scroll { 0 } else { set.rec_wait.min(10) };
    // Set first, so that the floating button does not come back when the capture screen closes.
    let control: Arc<Control> = Arc::default();
    *app.state::<App>().rec.lock().unwrap() = Some(Rec { target: t.clone(), control: control.clone(), stage: if scroll { "scroll" } else { "count" }, frames: 0, note: String::new(), draw: "", ink: INK.into(), wait });
    end(&app);
    if let Some(id) = window {
        platform::to_front(id);
    }
    tell(&app);
    place_island(&app, &t);
    if scroll {
        scrolling(&app, t, control);
        return Ok(());
    }
    if set.rec_cam {
        show_cam(&app, true);
    }
    if set.rec_script {
        show_script(&app, true);
    }
    // Ready before the start, so that nothing has to wait for them later.
    if set.rec_keys {
        extra(&app, "keys");
    }
    extra(&app, "ink");
    std::thread::spawn(move || {
        let a = app.state::<App>();
        loop {
            let left = {
                let g = a.rec.lock().unwrap();
                match g.as_ref() {
                    Some(r) if r.stage == "count" && Arc::ptr_eq(&r.control, &control) => r.wait,
                    _ => return, // cancelled, or started with the button
                }
            };
            if left == 0 {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
            if let Some(r) = a.rec.lock().unwrap().as_mut().filter(|r| Arc::ptr_eq(&r.control, &control)) {
                r.wait = r.wait.saturating_sub(1);
            }
            tell(&app);
        }
        start(&app);
    });
    Ok(())
}

#[derive(Serialize)]
pub struct RecState {
    stage: &'static str,
    ms: u64,
    paused: bool,
    frames: u32,
    note: String,
    mic: bool,
    system: bool,
    cam: bool,
    script: bool,
    draw: &'static str,
    ink: String,
    wait: u8,
}

#[tauri::command]
pub fn rec_state(a: State<App>) -> Option<RecState> {
    let set = a.settings();
    a.rec.lock().unwrap().as_ref().map(|r| RecState { stage: r.stage, ms: r.control.millis.load(SeqCst), paused: r.control.paused.load(SeqCst), frames: r.frames, note: r.note.clone(), mic: set.rec_mic, system: set.rec_system, cam: set.rec_cam, script: set.rec_script, draw: r.draw, ink: r.ink.clone(), wait: r.wait })
}

const INK: &str = "#FF6A13";

/// `start`, `pause`, `frame`, `snip`, `stop`, `cancel`, `mic`, `system`, `cam`, `pen`, `arrow`, `nodraw`, `wipe`, or a color to draw with.
#[tauri::command(async)]
pub fn rec_do(app: AppHandle, what: String, a: State<App>) -> R<()> {
    match what.as_str() {
        "mic" | "system" => {
            let mut set = a.settings();
            if what == "mic" { set.rec_mic = !set.rec_mic } else { set.rec_system = !set.rec_system }
            apply(&app, set)?;
        }
        "cam" => {
            let mut set = a.settings();
            set.rec_cam = !set.rec_cam;
            let on = set.rec_cam;
            apply(&app, set)?;
            show_cam(&app, on);
        }
        "script" => {
            let mut set = a.settings();
            set.rec_script = !set.rec_script;
            let on = set.rec_script;
            apply(&app, set)?;
            if a.rec.lock().unwrap().is_some() {
                show_script(&app, on);
            }
        }
        "pen" | "arrow" | "nodraw" => {
            let (t, was, now) = {
                let mut g = a.rec.lock().unwrap();
                let Some(r) = g.as_mut().filter(|r| r.stage == "on") else { return Ok(()) };
                let was = r.draw;
                r.draw = match what.as_str() {
                    "pen" => "pen",
                    "arrow" => "arrow",
                    _ => "",
                };
                (r.target.clone(), was, r.draw)
            };
            if was.is_empty() != now.is_empty() {
                show_ink(&app, &t, !now.is_empty());
            }
        }
        "wipe" => drop(app.emit_to("ink", "wipe", ())),
        c if c.starts_with('#') && c.len() == 7 => {
            if let Some(r) = a.rec.lock().unwrap().as_mut() {
                r.ink = c.into();
            }
        }
        "start" => start(&app),
        "snip" => {
            drawing_off(&app);
            begin(&app, "area", 0);
        }
        "stop" => {
            stop(&app);
        }
        "cancel" => {
            // Also ends the watching of clicks.
            if let Some(r) = a.rec.lock().unwrap().as_ref() {
                r.control.stop.store(true, SeqCst);
            }
            close(&app)
        }
        _ => {
            if let Some(r) = a.rec.lock().unwrap().as_ref().filter(|r| r.stage == "on" || r.stage == "steps") {
                match what.as_str() {
                    "pause" => drop(r.control.paused.fetch_xor(true, SeqCst)),
                    _ => r.control.grab.store(true, SeqCst),
                }
            }
        }
    }
    tell(&app);
    Ok(())
}

fn close(app: &AppHandle) {
    let drawing = app.state::<App>().rec.lock().unwrap().take().is_some_and(|r| !r.draw.is_empty());
    hide(app, "rec");
    hide(app, "script");
    let _ = app.emit_to("ink", "rec", ());
    let _ = app.emit_to("script", "rec", ());
    hide(app, "ink");
    if drawing {
        let _ = app.global_shortcut().unregister("Escape");
    }
    show_cam(app, false);
    show_float(app);
}

/// Answers whether there was a recording to stop. Before Start, it cancels.
pub fn stop(app: &AppHandle) -> bool {
    let stage = {
        let a = app.state::<App>();
        let mut g = a.rec.lock().unwrap();
        let Some(r) = g.as_mut() else { return false };
        if r.stage == "on" || r.stage == "steps" || r.stage == "scroll" {
            r.stage = "saving";
            r.control.stop.store(true, SeqCst);
        }
        r.stage
    };
    if stage == "ready" || stage == "count" {
        let app = app.clone();
        std::thread::spawn(move || close(&app));
    } else {
        tell(app);
    }
    true
}

pub fn finish_and_quit(app: &AppHandle) {
    QUITTING.store(true, SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        stop(&app);
        for _ in 0..150 {
            if app.state::<App>().rec.lock().unwrap().is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        save_open_work(&app);
        app.exit(0);
    });
}

/// Closes the main window the normal way, so that its tabs save what is not saved yet.
pub fn save_open_work(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.close();
        for _ in 0..30 {
            if app.get_webview_window("main").is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn start(app: &AppHandle) {
    let a = app.state::<App>();
    let (target, control) = {
        let mut g = a.rec.lock().unwrap();
        let Some(r) = g.as_mut().filter(|r| r.stage == "ready" || r.stage == "count") else { return };
        r.stage = "on";
        r.wait = 0;
        (r.target.clone(), r.control.clone())
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let r = run(&app, &target, &control);
        close(&app);
        match r {
            Ok(id) => {
                let a = app.state::<App>();
                let _ = copy_video(&app, id);
                let first = a.store.lock().unwrap().file(id, "thumb");
                let wait = image::open(first).map_or(Duration::ZERO, |i| crate::fly::fly(&app, &i.to_rgba8(), target.x, target.y, target.w, target.h));
                let saved = a.settings().save_file && save_to_videos(&app, id).is_ok();
                let body = if saved { "Also saved in your Videos folder." } else { "Ready to paste as a file." };
                std::thread::sleep(wait);
                toast(&app, Toast { title: "Recording copied.".into(), body: body.into(), id: Some(id), button: "Open".into(), ..Default::default() }, 6);
            }
            Err(e) => say(&app, "Recording failed.", &e),
        }
    });
}

fn run(app: &AppHandle, target: &Target, control: &Control) -> R<i64> {
    let a = app.state::<App>();
    let set = a.settings();
    let (id, path) = a.store.lock().unwrap().new_video()?;
    let o = Options { mic: set.rec_mic, system: set.rec_system, pointer: set.rec_pointer, clicks: set.rec_clicks, zoom: set.rec_zoom };
    let keys_off: Arc<AtomicBool> = Arc::default();
    if set.rec_keys {
        show_keys(app, target, keys_off.clone());
    }
    let warn = |what: &str| {
        if let Some(r) = a.rec.lock().unwrap().as_mut() {
            r.note = if what == "microphone" { "No mic".into() } else { "No sound".into() };
        }
        tell(app);
    };
    let frame = |img: RgbaImage, _ms: u64| {
        let (app, limit) = (app.clone(), set.limit);
        std::thread::spawn(move || {
            let a = app.state::<App>();
            if Store::add_picture(&a.store, "snip", &img, limit).is_ok() {
                if let Some(r) = a.rec.lock().unwrap().as_mut() {
                    r.frames += 1;
                }
                tell(&app);
                changed(&app);
            }
        });
    };
    let done = record::record(target, &o, control, &path, warn, frame, || fixed(app));
    keys_off.store(true, SeqCst);
    let done = done?;
    a.store.lock().unwrap().add_video(id, &done.first, done.millis as i64, set.limit)?;
    changed(app);
    Ok(id)
}

/// The same file under a name that makes sense to someone who receives it.
pub fn shared_copy(app: &AppHandle, st: &Store, it: &Item) -> R<PathBuf> {
    let dir = app.path().app_local_data_dir().map_err(s)?.join("shared");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(s)?;
    let to = free_path(&dir, &video_name(it));
    let from = st.file(it.id, "video");
    std::fs::hard_link(&from, &to).or_else(|_| std::fs::copy(&from, &to).map(|_| ())).map_err(|_| "The video file is missing")?;
    Ok(to)
}

fn video_name(it: &Item) -> String {
    let t = chrono::DateTime::from_timestamp_millis(it.created).unwrap_or_default().with_timezone(&chrono::Local);
    format!("Recording {}.mp4", t.format("%Y-%m-%d %H.%M.%S"))
}

fn copy_video(app: &AppHandle, id: i64) -> R<()> {
    let a = app.state::<App>();
    let file = {
        let st = a.store.lock().unwrap();
        shared_copy(app, &st, &st.get(id)?)?
    };
    a.put(Content::File(file))?;
    a.current.store(id, SeqCst);
    changed(app);
    Ok(())
}

fn save_to_videos(app: &AppHandle, id: i64) -> R<()> {
    let a = app.state::<App>();
    let (from, name) = {
        let st = a.store.lock().unwrap();
        (st.file(id, "video"), video_name(&st.get(id)?))
    };
    let dir = app.path().video_dir().map_err(s)?.join("Ovisha Snip");
    std::fs::create_dir_all(&dir).map_err(s)?;
    std::fs::copy(from, free_path(&dir, &name)).map_err(s).map(|_| ())
}

/// Plays in the video tab. Players ask for parts of the file.
pub fn serve(app: &AppHandle, id: i64, range: Option<&str>) -> Response<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let base = || Response::builder().header("Access-Control-Allow-Origin", "*").header("Content-Type", "video/mp4").header("Accept-Ranges", "bytes");
    let file = app.state::<App>().store.lock().unwrap().file(id, "video");
    let Ok(mut f) = std::fs::File::open(file) else { return base().status(404).body(vec![]).unwrap() };
    let size = f.metadata().map_or(0, |m| m.len());
    let (from, to) = match range.and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.split_once('-')) {
        Some(("", n)) => (size.saturating_sub(n.parse().unwrap_or(0)), size),
        Some((a, b)) => (a.parse().unwrap_or(0), b.parse::<u64>().map_or(size, |b| b + 1)),
        None => (0, size),
    };
    let to = to.min(size);
    if from >= to {
        return base().status(416).header("Content-Range", format!("bytes */{size}")).body(vec![]).unwrap();
    }
    let to = if range.is_some() { to.min(from + (4 << 20)) } else { to };
    let mut data = vec![0; (to - from) as usize];
    if f.seek(SeekFrom::Start(from)).and_then(|_| f.read_exact(&mut data)).is_err() {
        return base().status(500).body(vec![]).unwrap();
    }
    let r = if range.is_some() { base().status(206).header("Content-Range", format!("bytes {from}-{}/{size}", to - 1)) } else { base() };
    r.body(data).unwrap()
}

static EDIT_STOP: AtomicBool = AtomicBool::new(false);

/// Makes a new video from parts of recordings, and answers its number. The screen hears `edited` with the percent done.
#[tauri::command(async)]
pub fn edit_video(app: AppHandle, parts: Vec<crate::edit::Part>, a: State<App>) -> R<i64> {
    let first = parts.first().ok_or("There is nothing left to save")?.id;
    if crate::edit::length(&parts) < 1_000_000 {
        return Err("That part is too short".into());
    }
    let (it, (new, path), limit) = {
        let st = a.store.lock().unwrap();
        (st.get(first)?, st.new_video()?, st.settings().limit)
    };
    let sources: std::collections::HashMap<i64, (PathBuf, u32, u32)> = {
        let st = a.store.lock().unwrap();
        parts.iter().map(|p| st.get(p.id).map(|i| (p.id, (st.file(p.id, "video"), i.w, i.h)))).collect::<R<_>>()?
    };
    EDIT_STOP.store(false, SeqCst);
    let started = Instant::now();
    let (app2, p2, out) = (app.clone(), parts.clone(), path.clone());
    // On its own thread, because Windows video needs a thread without windows.
    let done = std::thread::spawn(move || {
        let last = std::sync::Mutex::new(-1i64);
        crate::edit::render(&p2, |id| sources.get(&id).map(|(path, w, h)| crate::edit::Source { path: path.clone(), w: *w, h: *h }).ok_or_else(|| "A video in the edit is missing".to_string()), &out, (it.w, it.h), FPS, &EDIT_STOP, |share| {
            let pct = (share * 100.0) as i64;
            let mut l = last.lock().unwrap();
            if pct != *l {
                *l = pct;
                let _ = app2.emit("edited", pct);
            }
        })
    })
    .join()
    .map_err(|_| "The video could not be saved")?;
    crate::timing::note("edit_video", started.elapsed(), &format!("{} parts, {:.1} s of video", parts.len(), crate::edit::length(&parts) as f64 / 1e7));
    if let Err(e) = done {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    let st = a.store.lock().unwrap();
    let thumb = image::open(st.file(first, "thumb")).map_err(s)?.to_rgba8();
    let thumb = image::imageops::resize(&thumb, it.w, it.h, image::imageops::FilterType::Triangle);
    st.add_video(new, &thumb, crate::edit::length(&parts) / 10_000, limit)?;
    st.same_place(first, new)?;
    drop(st);
    changed(&app);
    Ok(new)
}

/// Stops saving an edited video.
#[tauri::command]
pub fn stop_edit() {
    EDIT_STOP.store(true, SeqCst);
}

#[tauri::command(async)]
pub fn save_video(app: AppHandle, win: WebviewWindow, id: i64, a: State<App>) -> R<bool> {
    let (from, name) = {
        let st = a.store.lock().unwrap();
        (st.file(id, "video"), video_name(&st.get(id)?))
    };
    let Some(to) = ask_where(&app, &win, &name)? else { return Ok(false) };
    std::fs::copy(from, to).map_err(s)?;
    Ok(true)
}

fn raw<'a>(req: &'a tauri::ipc::Request<'_>) -> R<&'a [u8]> {
    match req.body() {
        tauri::ipc::InvokeBody::Raw(b) => Ok(b),
        _ => Err("The picture did not arrive".into()),
    }
}

/// One frame of a video as a PNG. It is copied and kept like a snip.
#[tauri::command(async)]
pub fn add_frame(app: AppHandle, req: tauri::ipc::Request<'_>) -> R<i64> {
    let img = Arc::new(image::load_from_memory(raw(&req)?).map_err(s)?.to_rgba8());
    let a = app.state::<App>();
    a.put(Content::Picture(img.clone()))?;
    let limit = a.settings().limit;
    let id = Store::add_picture(&a.store, "snip", &img, limit)?;
    a.current.store(id, SeqCst);
    changed(&app);
    Ok(id)
}

#[tauri::command(async)]
pub fn gif_start(w: u16, h: u16, a: State<App>) -> R<()> {
    *a.gif.lock().unwrap() = Some(anim::Anim::new(w, h)?);
    Ok(())
}

/// Body: red, green, blue, unused for each pixel. Header `x-time`: how long it shows, in hundredths of a second.
#[tauri::command(async)]
pub fn gif_frame(app: AppHandle, req: tauri::ipc::Request<'_>) -> R<()> {
    let time = req.headers().get("x-time").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(10);
    let a = app.state::<App>();
    let mut g = a.gif.lock().unwrap();
    g.as_mut().ok_or("The GIF was cancelled")?.add(raw(&req)?, time)
}

#[tauri::command(async)]
pub fn gif_end(app: AppHandle, win: WebviewWindow, save: bool, a: State<App>) -> R<bool> {
    let data = a.gif.lock().unwrap().take().ok_or("The GIF was cancelled")?.finish()?;
    let name = file_name("Recording", "gif");
    if save {
        let Some(to) = ask_where(&app, &win, &name)? else { return Ok(false) };
        std::fs::write(to, data).map_err(s)?;
        return Ok(true);
    }
    let dir = app.path().app_local_data_dir().map_err(s)?.join("shared");
    std::fs::create_dir_all(&dir).map_err(s)?;
    let to = free_path(&dir, &name);
    std::fs::write(&to, data).map_err(s)?;
    a.put(Content::File(to))?;
    a.current.store(0, SeqCst);
    changed(&app);
    Ok(true)
}

// ---------- scrolling capture ----------

fn scrolling(app: &AppHandle, t: Target, control: Arc<Control>) {
    let app = app.clone();
    std::thread::spawn(move || {
        // The mouse is busy, so Esc also says that it is enough.
        let enough = control.clone();
        let _ = app.global_shortcut().on_shortcut("Escape", move |_, _, e| {
            if e.state == ShortcutState::Pressed {
                enough.stop.store(true, SeqCst);
            }
        });
        let r = crate::scroll::run(&t, &control, |h| {
            if let Some(r) = app.state::<App>().rec.lock().unwrap().as_mut() {
                r.frames = h as u32;
            }
            tell(&app);
        });
        let _ = app.global_shortcut().unregister("Escape");
        let kept = app.state::<App>().rec.lock().unwrap().is_some();
        if !kept {
            return;
        }
        close(&app);
        let r = r.and_then(|img| take_picture(&app, img, Some((t.x, t.y)), (t.w, t.h)));
        if let Err(e) = r {
            say(&app, "That did not work.", &e);
        }
    });
}

// ---------- a guide from clicks ----------

/// Every click becomes a step with a picture, until the person chooses Done.
pub fn start_steps(app: &AppHandle) {
    let a = app.state::<App>();
    let Some(m) = cursor_monitor(app) else { return };
    let t = Target { x: m.position().x, y: m.position().y, w: m.size().width, h: m.size().height, window: None, shift: (0, 0), full: true };
    let control: Arc<Control> = Arc::default();
    {
        let mut g = a.rec.lock().unwrap();
        if g.is_some() {
            return;
        }
        *g = Some(Rec { target: t.clone(), control: control.clone(), stage: "steps", frames: 0, note: String::new(), draw: "", ink: INK.into(), wait: 0 });
    }
    hide(app, "float");
    hide(app, "panel");
    hide(app, "toast");
    tell(app);
    place_island(app, &t);

    let (tx, rx) = std::sync::mpsc::channel::<platform::Click>();
    let stop: Arc<AtomicBool> = Arc::default();
    let (watching, blocked, h) = (stop.clone(), a.settings().blocked, app.clone());
    std::thread::spawn(move || {
        let sender = tx;
        if let Err(e) = platform::watch_clicks(watching, blocked, move |c| drop(sender.send(c))) {
            let _ = rec_do(h.clone(), "cancel".into(), h.state());
            say(&h, "Clicks could not be captured.", &e);
        }
    });

    let app = app.clone();
    std::thread::spawn(move || {
        let mut steps: Vec<crate::store::Step> = vec![];
        let mut last: Option<((i32, i32), bool, std::time::Instant, String, platform::What)> = None;
        loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(c) => {
                    if control.paused.load(SeqCst) || (cfg!(not(windows)) && ours(&app, c.screen)) {
                        continue;
                    }
                    // The second half of a double click belongs to the step that is already there.
                    if let (Some((p, right, at, name, what)), Some(s)) = (&last, steps.last_mut()) {
                        if !c.right && !right && c.at.duration_since(*at) < Duration::from_millis(500) && (p.0 - c.screen.0).abs() + (p.1 - c.screen.1).abs() < 8 {
                            s.title = crate::guide::words(name, *what, "Double-click");
                            last = None;
                            continue;
                        }
                    }
                    match crate::guide::step_from(&app, &c) {
                        Ok(s) => steps.push(s),
                        Err(e) => eprintln!("step: {e}"),
                    }
                    last = Some((c.screen, c.right, c.at, c.name, c.what));
                    if let Some(r) = app.state::<App>().rec.lock().unwrap().as_mut() {
                        r.frames = steps.len() as u32;
                    }
                    tell(&app);
                }
                Err(_) if control.stop.load(SeqCst) => break,
                Err(_) => {}
            }
        }
        stop.store(true, SeqCst);
        let kept = app.state::<App>().rec.lock().unwrap().is_some();
        if kept {
            close(&app);
        }
        // Pictures of a cancelled guide belong to no guide, so they are removed at the next start.
        if kept && steps.is_empty() {
            say(&app, "No steps yet.", "Start again, then click through your task.");
        } else if kept {
            let id = {
                let a = app.state::<App>();
                let st = a.store.lock().unwrap();
                st.add_guide().and_then(|id| st.save_guide(id, "", "", &steps).map(|_| id))
            };
            let _ = app.emit("guides", ());
            match id {
                Ok(id) if !QUITTING.load(SeqCst) => drop(open_tab(&app, "guide", id)),
                Ok(_) => {}
                Err(e) => say(&app, "The guide could not be saved.", &e),
            }
        }
    });
}

/// On Windows the watcher itself leaves out this app.
fn ours(app: &AppHandle, p: (i32, i32)) -> bool {
    let inside = |x: i32, y: i32, w: i32, h: i32| p.0 >= x && p.1 >= y && p.0 < x + w && p.1 < y + h;
    app.webview_windows().iter().any(|(label, w)| {
        let (Some([x, y, ww, wh]), true) = (platform::rect_of(w), w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false)) else { return false };
        // The small ones are always in front. Another program can cover the large one, and then the click was for that program.
        inside(x, y, ww, wh) && (label != "main" || platform::windows().iter().find(|o| inside(o.x, o.y, o.w, o.h)).is_none_or(|o| w.title().is_ok_and(|t| t == o.title)))
    })
}
