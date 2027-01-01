//! What happens right after a capture: it flies into the floating button. Also QR codes, and snips pinned to the screen.
use crate::*;

pub struct Fly {
    token: u64,
    img: Arc<RgbaImage>,
    /// Left, top, width and height in its window, in pixels
    from: [f64; 4],
    to: [f64; 2],
    scale: f64,
    /// The floating button is there to catch it
    caught: bool,
}

#[derive(Serialize)]
pub struct FlyState {
    token: u64,
    from: [f64; 4],
    to: [f64; 2],
}

/// How long the flight takes, until the message may appear.
pub const FLIGHT: Duration = Duration::from_millis(640);
/// Larger pictures are made smaller first. They are moving, so nobody sees the difference.
const SHARP: f64 = 1400.0;

pub fn make_window(app: &AppHandle) -> tauri::Result<()> {
    crate::window(app, "fly", "Ovisha Snip flight").inner_size(100.0, 100.0).min_inner_size(10.0, 10.0).decorations(false).resizable(cfg!(target_os = "linux")).skip_taskbar(true).always_on_top(true).transparent(true).shadow(false).focused(false).focusable(false).content_protected(true).build()?;
    // Not click-through on Windows: such a window may stay invisible there. A click ends the flight instead.
    Ok(())
}

/// The floating button shows that something arrived.
pub fn catch(app: &AppHandle) {
    let _ = app.emit_to("float", "caught", ());
}

/// Sends a picture from its place on the screen to the floating button, or to the corner of the messages.
/// Answers how long to wait before saying something.
pub fn fly(app: &AppHandle, img: &RgbaImage, x: i32, y: i32, w: u32, h: u32) -> Duration {
    let a = app.state::<App>();
    let set = a.settings();
    let (cx, cy) = (x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
    let at = *a.float_at.lock().unwrap();
    let (Some(m), Some(win), true) = (app.monitor_from_point(cx, cy).ok().flatten(), app.get_webview_window("fly"), set.animate) else {
        catch(app);
        return Duration::ZERO;
    };
    let (p, z, k) = (*m.position(), *m.size(), m.scale_factor());
    let half = FLOAT * k / 2.0;
    let button = at.filter(|_| set.float_on).map(|(x, y)| [x as f64 + half - p.x as f64, y as f64 + half - p.y as f64]).filter(|t| t[0] >= 0.0 && t[1] >= 0.0 && t[0] <= z.width as f64 && t[1] <= z.height as f64);
    let corner = {
        let r = m.work_area();
        [(r.position.x - p.x) as f64 + r.size.width as f64 - 180.0 * k, (r.position.y - p.y) as f64 + r.size.height as f64 - 56.0 * k]
    };
    let small = (SHARP / img.width().max(img.height()).max(1) as f64).min(1.0);
    let pic = if small < 1.0 { image::imageops::thumbnail(img, ((img.width() as f64 * small) as u32).max(1), ((img.height() as f64 * small) as u32).max(1)) } else { img.clone() };
    let token = a.token.fetch_add(1, SeqCst) + 1;
    *a.fly.lock().unwrap() = Some(Fly { token, img: Arc::new(pic), from: [(x - p.x) as f64, (y - p.y) as f64, w as f64, h as f64], to: button.unwrap_or(corner), scale: k, caught: button.is_some() });
    platform::place(&win, p.x, p.y, z.width, z.height);
    let _ = app.emit_to("fly", "fly", ());
    // If the window cannot draw, nothing may stay on the screen.
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        land(&app, token);
    });
    FLIGHT
}

fn land(app: &AppHandle, token: u64) {
    let done = app.state::<App>().fly.lock().unwrap().take_if(|f| f.token == token);
    if let Some(f) = done {
        hide(app, "fly");
        if f.caught {
            catch(app);
        }
    }
}

/// A new capture starts: the screen must be free.
pub fn stop(app: &AppHandle) -> bool {
    *app.state::<App>().fly.lock().unwrap() = None;
    hide(app, "fly")
}

pub fn picture(a: &App, token: u64) -> Option<Vec<u8>> {
    let img = a.fly.lock().unwrap().as_ref().filter(|f| f.token == token)?.img.clone();
    Some(shot::bmp(&img))
}

#[tauri::command]
pub fn fly_state(a: State<App>) -> Option<FlyState> {
    a.fly.lock().unwrap().as_ref().map(|f| FlyState { token: f.token, from: f.from.map(|v| v / f.scale), to: f.to.map(|v| v / f.scale) })
}

/// The picture is painted, so the window can be shown.
#[tauri::command]
pub fn fly_ready(win: WebviewWindow, token: u64, a: State<App>) {
    if a.fly.lock().unwrap().as_ref().is_some_and(|f| f.token == token) {
        let _ = win.show();
        if cfg!(not(windows)) {
            let _ = win.set_ignore_cursor_events(true);
        }
    }
}

#[tauri::command(async)]
pub fn fly_landed(app: AppHandle, token: u64) {
    land(&app, token);
}

// ---------- QR codes ----------

/// The text of a QR code in the picture.
pub fn qr(img: &RgbaImage) -> Option<String> {
    let side = img.width().max(img.height());
    if img.width().min(img.height()) < 21 {
        return None;
    }
    let gray = image::imageops::grayscale(img);
    let look = |k: f32| {
        let larger;
        let g = if k == 1.0 { &gray } else {
            larger = image::imageops::resize(&gray, ((img.width() as f32 * k) as u32).max(1), ((img.height() as f32 * k) as u32).max(1), image::imageops::FilterType::Triangle);
            &larger
        };
        let mut p = rqrr::PreparedImage::prepare_from_greyscale(g.width() as usize, g.height() as usize, |x, y| g.get_pixel(x as u32, y as u32).0[0]);
        let text = p.detect_grids().into_iter().find_map(|q| q.decode().ok()).map(|d| d.1).filter(|t| !t.trim().is_empty());
        text
    };
    // Small codes are read better when enlarged, and very large pictures take too long.
    let sizes: Vec<f32> = [1600.0 / side as f32, 1.0, 2.0].into_iter().filter(|k| !(*k > 1.0 && side > 900 || k * side as f32 > 4200.0)).collect();
    // All sizes at the same time, because most pictures have no code and then every size is tried.
    std::thread::scope(|s| {
        let all: Vec<_> = sizes.iter().map(|&k| { let look = &look; s.spawn(move || look(k)) }).collect();
        // All are waited for, and the first size that has one counts.
        all.into_iter().map(|t| t.join().unwrap_or_default()).collect::<Vec<_>>().into_iter().flatten().next()
    })
}

/// Only ordinary web addresses are ever opened.
pub fn is_link(t: &str) -> bool {
    (t.starts_with("https://") || t.starts_with("http://")) && t.len() < 2000 && !t.chars().any(|c| c.is_whitespace() || c.is_control() || "\"'<>|^`\\".contains(c))
}

/// The button on the message about a QR code: opens a web address, and copies anything else.
#[tauri::command(async)]
pub fn use_code(app: AppHandle, a: State<App>) -> R<()> {
    let code = a.toast.lock().unwrap().code.clone();
    hide(&app, "toast");
    if code.is_empty() {
        return Ok(());
    }
    if !is_link(&code) {
        keep_text(&app, "text", &code)?;
        say(&app, "Text copied.", "Press Ctrl + V to paste it.");
        return Ok(());
    }
    let mut c = if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    c.arg(code).spawn().map_err(s).map(|_| ())
}

// ---------- pinned to the screen ----------

pub struct Pin {
    img: Arc<RgbaImage>,
    item: Option<i64>,
    scale: f64,
}
const MOST_PINS: usize = 8;

fn open_pin(app: &AppHandle, img: Arc<RgbaImage>, item: Option<i64>, spot: Option<(i32, i32)>) -> R<()> {
    let a = app.state::<App>();
    let n = {
        let mut pins = a.pins.lock().unwrap();
        if pins.len() >= MOST_PINS {
            return Err("Close a pinned picture first. There can be eight at a time.".into());
        }
        let n = pins.keys().max().map_or(1, |n| n + 1);
        pins.insert(n, Pin { img: img.clone(), item, scale: 1.0 });
        n
    };
    let m = match spot {
        Some((x, y)) => app.monitor_from_point(x as f64 + 4.0, y as f64 + 4.0).ok().flatten(),
        None => cursor_monitor(app),
    }
    .or_else(|| app.primary_monitor().ok().flatten())
    .ok_or("No screen was found")?;
    let (r, iw, ih) = (*m.work_area(), img.width() as f64, img.height() as f64);
    let (rw, rh) = (r.size.width as f64, r.size.height as f64);
    let k = (rw * 0.7 / iw).min(rh * 0.7 / ih).min(1.0);
    let (w, h) = ((iw * k).max(48.0), (ih * k).max(48.0));
    // It stays where it was captured, unless it had to become smaller.
    let (x, y) = spot.filter(|_| k == 1.0).map_or((r.position.x as f64 + (rw - w) / 2.0, r.position.y as f64 + (rh - h) / 2.0), |(x, y)| (x as f64, y as f64));
    if let Some(p) = a.pins.lock().unwrap().get_mut(&n) {
        p.scale = k;
    }
    let win = crate::window(app, &format!("pin-{n}"), "Ovisha Snip pin").inner_size(200.0, 100.0).min_inner_size(10.0, 10.0).decorations(false).resizable(cfg!(target_os = "linux")).skip_taskbar(true).always_on_top(true).build();
    let win = match win {
        Ok(w) => w,
        Err(e) => {
            a.pins.lock().unwrap().remove(&n);
            return Err(s(e));
        }
    };
    platform::place(&win, x as i32, y as i32, w as u32, h as u32);
    let _ = win.show();
    platform::place(&win, x as i32, y as i32, w as u32, h as u32);
    Ok(())
}

/// Pins this snip, or the newest picture when there is none given.
pub fn pin(app: &AppHandle, id: Option<i64>) -> R<()> {
    let a = app.state::<App>();
    hide(app, "toast");
    hide(app, "panel");
    let last = a.last_cut.lock().unwrap().clone();
    if let Some((cut, item, spot)) = last.filter(|l| id.is_none() || l.1 == id) {
        // Marked up since then: the finished picture counts.
        let img = item.and_then(|i| a.store.lock().unwrap().picture(i).ok()).map_or(cut.clone(), Arc::new);
        let same = (img.width(), img.height()) == (cut.width(), cut.height());
        return open_pin(app, img, item, spot.filter(|_| same));
    }
    let (id, img) = {
        let st = a.store.lock().unwrap();
        let id = match id {
            Some(i) => i,
            None => st.list()?.iter().find(|i| i.kind == "snip" || i.kind == "image").map(|i| i.id).ok_or("Take a snip first. Then it can stay on the screen.")?,
        };
        (id, st.picture(id)?)
    };
    open_pin(app, Arc::new(img), Some(id), None)
}

#[tauri::command(async)]
pub fn pin_to_screen(app: AppHandle, id: Option<i64>) -> R<()> {
    pin(&app, id)
}

pub fn pin_picture(a: &App, n: u32) -> Option<Vec<u8>> {
    let img = a.pins.lock().unwrap().get(&n)?.img.clone();
    Some(shot::bmp(&img))
}

/// `drag`, `zoom` (with the factor), `copy`, `edit` or `close`.
#[tauri::command(async)]
pub fn pin_do(app: AppHandle, win: WebviewWindow, what: String, by: Option<f64>, a: State<App>) -> R<()> {
    let n: u32 = win.label().strip_prefix("pin-").and_then(|n| n.parse().ok()).ok_or("This is not a pinned picture")?;
    let (img, item, scale) = {
        let g = a.pins.lock().unwrap();
        let p = g.get(&n).ok_or("This picture is gone")?;
        (p.img.clone(), p.item, p.scale)
    };
    match what.as_str() {
        "drag" => win.start_dragging().map_err(s)?,
        "copy" => {
            a.put(Content::Picture(img))?;
            a.current.store(item.unwrap_or(0), SeqCst);
            changed(&app);
            catch(&app);
        }
        "edit" => open_editor(app.clone(), item.ok_or("This snip is no longer in your history")?, a)?,
        "zoom" => {
            let (iw, ih) = (img.width() as f64, img.height() as f64);
            let least = (60.0 / iw.min(ih)).min(1.0).max(90.0 / iw.max(ih));
            let k = (scale * by.unwrap_or(1.0)).clamp(least.min(1.0), 4.0_f64.min(6000.0 / iw.max(ih)).max(least.min(1.0)));
            let (Ok(at), Ok(size)) = (win.outer_position(), win.inner_size()) else { return Ok(()) };
            let (w, h) = (iw * k, ih * k);
            if let Some(p) = a.pins.lock().unwrap().get_mut(&n) {
                p.scale = k;
            }
            // Grows around its middle.
            platform::place(&win, at.x + ((size.width as f64 - w) / 2.0).round() as i32, at.y + ((size.height as f64 - h) / 2.0).round() as i32, w.round() as u32, h.round() as u32);
        }
        _ => {
            a.pins.lock().unwrap().remove(&n);
            win.destroy().map_err(s)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_open() {
        assert!(is_link("https://ovishatech.com/a?b=1&c=2"));
        for t in ["upi://pay?pa=x@y", "file:///c:/windows", "javascript:alert(1)", "https://a.b/ c", "https://a.b/\"&calc", "www.a.com"] {
            assert!(!is_link(t), "{t}");
        }
    }

    #[test]
    fn reads_a_code() {
        // A code for a web address, made once and kept here row by row.
        let rows = include_str!("qr_test.txt");
        let n = rows.lines().count() as u32;
        for px in [3, 8] {
            let img = RgbaImage::from_fn((n + 8) * px, (n + 8) * px, |x, y| {
                let (x, y) = ((x / px) as i32 - 4, (y / px) as i32 - 4);
                let on = x >= 0 && y >= 0 && rows.lines().nth(y as usize).is_some_and(|r| r.as_bytes().get(x as usize) == Some(&b'#'));
                image::Rgba(if on { [0, 0, 0, 255] } else { [255; 4] })
            });
            assert_eq!(qr(&img).as_deref(), Some("https://ovishatech.com"));
        }
        assert_eq!(qr(&RgbaImage::from_pixel(300, 200, image::Rgba([240; 4]))), None);
    }
}
