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
}

static QUITTING: AtomicBool = AtomicBool::new(false);

/// The control bar, shadow included.
const BAR: (f64, f64) = (308.0, 64.0);
/// Width of the line around the recorded area.
const LINE: i32 = 3;

pub fn windows(app: &AppHandle) -> tauri::Result<()> {
    window(app, "rec", "Ovisha Snip recording").inner_size(BAR.0, BAR.1).min_inner_size(BAR.0, BAR.1).decorations(false).resizable(cfg!(target_os = "linux")).skip_taskbar(true).always_on_top(true).transparent(true).shadow(false).focused(false).focusable(false).content_protected(true).build()?;
    let w = window(app, "frame", "Ovisha Snip area").inner_size(100.0, 100.0).min_inner_size(10.0, 10.0).decorations(false).resizable(cfg!(target_os = "linux")).skip_taskbar(true).always_on_top(true).transparent(true).shadow(false).focused(false).focusable(false).content_protected(true).build()?;
    let _ = w;
    Ok(())
}

fn place_frame(app: &AppHandle, x: i32, y: i32, t: &Target) {
    if let Some(w) = app.get_webview_window("frame") {
        platform::place(&w, x - LINE, y - LINE, t.w + 2 * LINE as u32, t.h + 2 * LINE as u32);
        platform::hollow(&w, t.w as i32 + 2 * LINE, t.h as i32 + 2 * LINE, LINE);
    }
}

/// Below the area, or above it, or inside at the bottom when there is no room outside.
fn place_bar(app: &AppHandle, t: &Target) {
    let Some(w) = app.get_webview_window("rec") else { return };
    let (mx, my) = (t.x + t.w as i32 / 2, t.y + t.h as i32 / 2);
    let Some(m) = app.monitor_from_point(mx as f64, my as f64).ok().flatten().or_else(|| app.primary_monitor().ok().flatten()) else { return };
    let (area, k) = (m.work_area(), m.scale_factor());
    let (bw, bh) = ((BAR.0 * k) as i32, (BAR.1 * k) as i32);
    let (top, bottom) = (area.position.y, area.position.y + area.size.height as i32);
    let (below, above) = (t.y + t.h as i32 + LINE, t.y - bh - LINE);
    let y = if below + bh <= bottom { below } else if above >= top { above } else { bottom - bh - (12.0 * k) as i32 };
    let x = (mx - bw / 2).clamp(area.position.x, (area.position.x + area.size.width as i32 - bw).max(area.position.x));
    for _ in 0..2 {
        let _ = w.set_position(PhysicalPosition::new(x, y));
        let _ = w.set_size(PhysicalSize::new(bw as u32, bh as u32));
    }
    let _ = w.show();
}

fn tell(app: &AppHandle) {
    let _ = app.emit_to("rec", "rec", ());
    let _ = app.emit_to("frame", "rec", ());
}

/// The person chose what to record. Shows the line around it and the bar with Start.
#[tauri::command(async)]
pub fn choose_recording(app: AppHandle, index: usize, rect: [i32; 4], window: Option<i64>, scroll: Option<bool>) -> R<()> {
    let scroll = scroll == Some(true);
    let t = {
        let a = app.state::<App>();
        let g = a.session.lock().unwrap();
        let Some(ses) = g.as_ref() else { return Ok(()) };
        let (x, y, img) = ses.shots.get(index).ok_or("That screen is gone")?;
        let shift = ses.windows.iter().find(|w| Some(w.id) == window).map_or((0, 0), |w| (x + rect[0] - w.x, y + rect[1] - w.y));
        let full = rect[2] >= img.width() as i32 && rect[3] >= img.height() as i32;
        Target { x: x + rect[0], y: y + rect[1], w: rect[2].max(16) as u32, h: rect[3].max(16) as u32, window, shift, full }
    };
    let full = t.full;
    // Set first, so that the floating button does not come back when the capture screen closes.
    let control: Arc<Control> = Arc::default();
    *app.state::<App>().rec.lock().unwrap() = Some(Rec { target: t.clone(), control: control.clone(), stage: if scroll { "scroll" } else { "ready" }, frames: 0, note: String::new() });
    end(&app);
    if let Some(id) = window {
        platform::to_front(id);
    }
    // Only on Windows is the window with the line hollow. Elsewhere it would catch the wheel.
    if !full && (cfg!(windows) || !scroll) {
        place_frame(&app, t.x, t.y, &t);
        if let Some(w) = app.get_webview_window("frame") {
            let _ = w.show();
            // On Windows the window is hollow, so clicks inside it never reach it.
            if cfg!(not(windows)) {
                let _ = w.set_ignore_cursor_events(true);
            }
        }
    }
    tell(&app);
    place_bar(&app, &t);
    if scroll {
        scrolling(&app, t, control);
        return Ok(());
    }
    // The line goes with a window that is moved.
    if let Some(id) = window {
        std::thread::spawn(move || {
            let mut at = (t.x, t.y);
            while app.state::<App>().rec.lock().unwrap().as_ref().is_some_and(|r| r.target.window == window) {
                if let Some(Some(p)) = platform::window_at(id) {
                    let now = (p.0 + t.shift.0, p.1 + t.shift.1);
                    if now != at {
                        at = now;
                        place_frame(&app, at.0, at.1, &t);
                    }
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        });
    }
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
}

#[tauri::command]
pub fn rec_state(a: State<App>) -> Option<RecState> {
    let set = a.settings();
    a.rec.lock().unwrap().as_ref().map(|r| RecState { stage: r.stage, ms: r.control.millis.load(SeqCst), paused: r.control.paused.load(SeqCst), frames: r.frames, note: r.note.clone(), mic: set.rec_mic, system: set.rec_system })
}

/// `start`, `pause`, `frame`, `stop`, `cancel`, `mic` or `system`.
#[tauri::command(async)]
pub fn rec_do(app: AppHandle, what: String, a: State<App>) -> R<()> {
    match what.as_str() {
        "mic" | "system" => {
            let mut set = a.settings();
            if what == "mic" { set.rec_mic = !set.rec_mic } else { set.rec_system = !set.rec_system }
            apply(&app, set)?;
        }
        "start" => start(&app),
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
    *app.state::<App>().rec.lock().unwrap() = None;
    hide(app, "rec");
    hide(app, "frame");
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
    if stage == "ready" {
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
        let Some(r) = g.as_mut().filter(|r| r.stage == "ready") else { return };
        r.stage = "on";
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
    let o = Options { mic: set.rec_mic, system: set.rec_system, pointer: set.rec_pointer, clicks: set.rec_clicks };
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
            if a.store.lock().unwrap().add_picture("snip", &img, limit).is_ok() {
                if let Some(r) = a.rec.lock().unwrap().as_mut() {
                    r.frames += 1;
                }
                tell(&app);
                changed(&app);
            }
        });
    };
    let done = record::record(target, &o, control, &path, warn, frame)?;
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

/// Makes a new video of the part between `from` and `to` (thousandths of a second), and answers its number.
#[tauri::command(async)]
pub fn trim_video(app: AppHandle, id: i64, from: i64, to: i64, a: State<App>) -> R<i64> {
    let (it, source, (new, path), limit) = {
        let st = a.store.lock().unwrap();
        (st.get(id)?, st.file(id, "video"), st.new_video()?, st.settings().limit)
    };
    if to - from < 100 {
        return Err("That part is too short".into());
    }
    // On its own thread, because Windows video needs a thread without windows.
    let (w, h, p) = (it.w, it.h, path);
    std::thread::spawn(move || platform::trim(&source, &p, w, h, FPS, from * 10_000, to * 10_000)).join().map_err(|_| "The video could not be trimmed")??;
    let st = a.store.lock().unwrap();
    let first = image::open(st.file(id, "thumb")).map_err(s)?.to_rgba8();
    let first = image::imageops::resize(&first, w, h, image::imageops::FilterType::Triangle);
    st.add_video(new, &first, to - from, limit)?;
    drop(st);
    changed(&app);
    Ok(new)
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
    let id = a.store.lock().unwrap().add_picture("snip", &img, limit)?;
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
        *g = Some(Rec { target: t.clone(), control: control.clone(), stage: "steps", frames: 0, note: String::new() });
    }
    hide(app, "float");
    hide(app, "panel");
    hide(app, "toast");
    tell(app);
    place_bar(app, &t);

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
    app.webview_windows().values().any(|w| {
        let (Ok(at), Ok(size), true) = (w.outer_position(), w.outer_size(), w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false)) else { return false };
        p.0 >= at.x && p.1 >= at.y && p.0 < at.x + size.width as i32 && p.1 < at.y + size.height as i32
    })
}
