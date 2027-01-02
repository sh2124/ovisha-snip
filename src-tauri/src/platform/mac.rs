//! Mac. A Mac measures its desktop in points, and a sharp screen has two pixels in each. Everywhere else in this app
//! places are in pixels, so here every screen gets a place in one large desktop of pixels: see `Screen`.
use super::mac_video::{content, Stream};
use super::{Area, Click, Monitor, What, WinRect};
use image::RgbaImage;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::MainThreadMarker;
use objc2_app_kit::*;
use objc2_application_services::{kAXTrustedCheckOptionPrompt, AXError, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElement};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::*;
use objc2_foundation::{NSActivityOptions, NSArray, NSDictionary, NSNumber, NSObjectProtocol, NSPoint, NSProcessInfo, NSRect, NSSize, NSString};
use std::collections::{HashMap, HashSet};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

// ---------- screens ----------

/// One screen: its place in points, as the Mac counts, and in pixels, as this app counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Screen {
    pub id: u32,
    /// Left, top, width and height in points. The first screen starts at 0, 0, and y goes down.
    pub pt: [f64; 4],
    /// Left and top in pixels
    pub at: [i32; 2],
    /// Pixels in one point
    pub k: f64,
}

impl Screen {
    pub fn size(&self) -> (i32, i32) {
        ((self.pt[2] * self.k).round() as i32, (self.pt[3] * self.k).round() as i32)
    }
    fn to_px(self, x: f64, y: f64) -> (f64, f64) {
        (self.at[0] as f64 + (x - self.pt[0]) * self.k, self.at[1] as f64 + (y - self.pt[1]) * self.k)
    }
    pub fn to_pt(self, x: f64, y: f64) -> (f64, f64) {
        (self.pt[0] + (x - self.at[0] as f64) / self.k, self.pt[1] + (y - self.at[1] as f64) / self.k)
    }
    fn rect_px(self, r: [f64; 4]) -> [i32; 4] {
        let (x, y) = self.to_px(r[0], r[1]);
        [x.round() as i32, y.round() as i32, (r[2] * self.k).round() as i32, (r[3] * self.k).round() as i32]
    }
    fn rect_pt(self, [x, y, w, h]: [i32; 4]) -> [f64; 4] {
        let (x, y) = self.to_pt(x as f64, y as f64);
        [x, y, w as f64 / self.k, h as f64 / self.k]
    }
}

/// Screens keep their place next to each other. Everything starts at the points times the sharpest scale,
/// so a screen with fewer pixels leaves a gap after it, and no two can overlap.
fn spread(all: &[(u32, [f64; 4], f64)]) -> Vec<Screen> {
    let most = all.iter().map(|s| s.2).fold(1.0, f64::max);
    all.iter().map(|&(id, pt, k)| Screen { id, pt, at: [(pt[0] * most).round() as i32, (pt[1] * most).round() as i32], k }).collect()
}

fn far(v: f64, from: f64, size: f64) -> f64 {
    (from - v).max(v - from - size).max(0.0)
}
/// The screen with this place in points, or the nearest one.
fn near_pt(all: &[Screen], x: f64, y: f64) -> Option<Screen> {
    let d = |s: &Screen| far(x, s.pt[0], s.pt[2] - 0.001) + far(y, s.pt[1], s.pt[3] - 0.001);
    all.iter().copied().min_by(|a, b| d(a).total_cmp(&d(b)))
}
fn near_px(all: &[Screen], x: f64, y: f64) -> Option<Screen> {
    let d = |s: &Screen| far(x, s.at[0] as f64, s.size().0 as f64 - 0.001) + far(y, s.at[1] as f64, s.size().1 as f64 - 0.001);
    all.iter().copied().min_by(|a, b| d(a).total_cmp(&d(b)))
}

/// The main screen comes first. Kept for a moment, because a recording asks for every frame.
pub(super) fn screens() -> Vec<Screen> {
    static LAST: Mutex<Option<(Instant, Vec<Screen>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((t, s)) = last.as_ref().filter(|l| l.0.elapsed() < Duration::from_millis(300)) {
        let _ = t;
        return s.clone();
    }
    let (mut ids, mut n) = ([0u32; 16], 0u32);
    unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) };
    let all: Vec<_> = ids[..n as usize]
        .iter()
        .map(|&id| {
            let b = CGDisplayBounds(id);
            let mode = CGDisplayCopyDisplayMode(id);
            let (px, pt) = (CGDisplayMode::pixel_width(mode.as_deref()), CGDisplayMode::width(mode.as_deref()));
            (id, [b.origin.x, b.origin.y, b.size.width, b.size.height], if pt > 0 && px > 0 { px as f64 / pt as f64 } else { 1.0 })
        })
        .collect();
    let all = spread(&all);
    *last = Some((Instant::now(), all.clone()));
    all
}
pub(super) fn screen_at(x: i32, y: i32) -> Option<Screen> {
    near_px(&screens(), x as f64, y as f64)
}

/// Runs on the main thread, where a Mac wants everything with windows, and waits for the answer.
fn on_main<T: Send + 'static>(app: &tauri::AppHandle, f: impl FnOnce(MainThreadMarker) -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        if let Some(m) = MainThreadMarker::new() {
            let _ = tx.send(f(m));
        }
    })
    .ok()?;
    rx.recv().ok()
}

pub fn monitors(app: &tauri::AppHandle) -> Vec<Monitor> {
    let all = screens();
    let high = all.first().map_or(0.0, |s| s.pt[3]);
    // Without the Dock and the menu bar. Here y goes up, so it is turned around.
    let free = on_main(app, move |m| {
        NSScreen::screens(m)
            .iter()
            .filter_map(|s| {
                let id: u32 = s.deviceDescription().objectForKey(&NSString::from_str("NSScreenNumber"))?.downcast::<NSNumber>().ok()?.unsignedIntValue();
                let r = s.visibleFrame();
                Some((id, [r.origin.x, high - r.origin.y - r.size.height, r.size.width, r.size.height]))
            })
            .collect::<HashMap<u32, [f64; 4]>>()
    })
    .unwrap_or_default();
    all.iter()
        .map(|s| {
            let (w, h) = s.size();
            let [x, y, ww, wh] = s.rect_px(free.get(&s.id).copied().unwrap_or(s.pt));
            Monitor { position: PhysicalPosition::new(s.at[0], s.at[1]), size: PhysicalSize::new(w as u32, h as u32), work: Area { position: PhysicalPosition::new(x, y), size: PhysicalSize::new(ww as u32, wh as u32) }, scale: s.k }
        })
        .collect()
}
pub fn primary_monitor(app: &tauri::AppHandle) -> Option<Monitor> {
    monitors(app).into_iter().next()
}

fn pointer() -> Option<(i32, i32)> {
    let p = CGEvent::location(CGEvent::new(None).as_deref());
    let (x, y) = near_pt(&screens(), p.x, p.y)?.to_px(p.x, p.y);
    Some((x.floor() as i32, y.floor() as i32))
}
pub fn cursor_position(_: &tauri::AppHandle) -> Option<(f64, f64)> {
    pointer().map(|p| (p.0 as f64, p.1 as f64))
}

// ---------- our own windows ----------

/// Windows that are never in a picture or a video
const LEFT_OUT: [&str; 5] = ["toast", "float", "fly", "rec", "script"];
/// Their numbers, and how often that list has changed
static OUT: Mutex<Option<HashSet<u32>>> = Mutex::new(None);
pub(super) static OUT_NEWS: AtomicU64 = AtomicU64::new(0);

pub(super) fn is_out(id: u32) -> bool {
    OUT.lock().unwrap().as_ref().is_some_and(|o| o.contains(&id))
}
pub fn left_out(w: &WebviewWindow) -> bool {
    LEFT_OUT.contains(&w.label())
}

fn with_window<T: Send + 'static>(w: &WebviewWindow, f: impl FnOnce(&NSWindow) -> T + Send + 'static) -> std::sync::mpsc::Receiver<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    let h = w.clone();
    let _ = w.run_on_main_thread(move || {
        if let Ok(p) = h.ns_window() {
            // It lives at least as long as the handle.
            let win = unsafe { &*(p as *const NSWindow) };
            dress(win, h.label());
            let _ = tx.send(f(win));
        }
    });
    rx
}

/// Above the Dock, the menu bar and programs that fill the screen, and on every desktop.
fn dress(win: &NSWindow, label: &str) {
    if label == "main" {
        return;
    }
    win.setLevel(if label.starts_with("overlay-") { 1000 } else if label.starts_with("pin-") || label == "ink" { 25 } else { 26 });
    win.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::Stationary | NSWindowCollectionBehavior::IgnoresCycle);
    let n = win.windowNumber();
    if LEFT_OUT.contains(&label) && n > 0 && OUT.lock().unwrap().get_or_insert_default().insert(n as u32) {
        OUT_NEWS.fetch_add(1, SeqCst);
    }
}

pub fn rect_of(w: &WebviewWindow) -> Option<[i32; 4]> {
    let f = with_window(w, |w| w.frame()).recv().ok()?;
    let all = screens();
    let (x, y) = (f.origin.x, all.first()?.pt[3] - f.origin.y - f.size.height);
    Some(near_pt(&all, x + f.size.width / 2.0, y + f.size.height / 2.0)?.rect_px([x, y, f.size.width, f.size.height]))
}
pub fn place(w: &WebviewWindow, x: i32, y: i32, width: u32, height: u32) {
    let all = screens();
    let (Some(s), Some(first)) = (near_px(&all, x as f64 + width as f64 / 2.0, y as f64 + height as f64 / 2.0), all.first()) else { return };
    let [px, py, pw, ph] = s.rect_pt([x, y, width as i32, height as i32]);
    let to = NSRect::new(NSPoint::new(px, first.pt[3] - py - ph), NSSize::new(pw, ph));
    with_window(w, move |w| w.setFrame_display(to, true));
}
pub fn set_rect(w: &WebviewWindow, x: i32, y: i32, width: u32, height: u32) {
    place(w, x, y, width, height);
}
pub fn move_to(w: &WebviewWindow, x: i32, y: i32) {
    let all = screens();
    let Some(high) = all.first().map(|s| s.pt[3]) else { return };
    with_window(w, move |w| {
        let z = w.frame().size;
        // Which screen counts by the middle, as everywhere. The size in pixels follows from the screen.
        let Some(s) = near_px(&all, x as f64 + z.width / 2.0, y as f64 + z.height / 2.0) else { return };
        let (px, py) = s.to_pt(x as f64, y as f64);
        w.setFrameOrigin(NSPoint::new(px, high - py - z.height));
    });
}
pub fn raise(w: &WebviewWindow) {
    with_window(w, |w| w.orderFrontRegardless());
}
/// A Mac lets clicks through wherever a window is see-through.
pub fn round(_: &WebviewWindow, _: i32, _: i32, _: i32) {}

/// The program shows in the Dock only while its large window is open.
pub fn in_dock(app: &tauri::AppHandle, on: bool) {
    let _ = app.set_activation_policy(if on { tauri::ActivationPolicy::Regular } else { tauri::ActivationPolicy::Accessory });
}

// ---------- pictures ----------

const ALLOW: &str = "Allow “Ovisha Snip” in System Settings › Privacy & Security › Screen & System Audio Recording. Then quit Ovisha Snip and open it again.";

/// Asks for the permission once. After that only the settings of the Mac can change it, so they are opened.
pub(super) fn may_look() -> Result<(), String> {
    static ASKED: AtomicBool = AtomicBool::new(false);
    if CGPreflightScreenCaptureAccess() {
        return Ok(());
    }
    if CGRequestScreenCaptureAccess() {
        return Ok(());
    }
    if ASKED.swap(true, SeqCst) {
        let _ = open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture");
    }
    Err(ALLOW.into())
}

/// Every screen that this part touches gives its own piece. What is outside of them stays black.
fn picture(c: &super::mac_video::Content, [x, y, w, h]: [i32; 4]) -> Result<RgbaImage, String> {
    let mut out = RgbaImage::from_pixel(w as u32, h as u32, image::Rgba([0, 0, 0, 255]));
    for s in screens() {
        let (sw, sh) = s.size();
        let (l, t, r, b) = (x.max(s.at[0]), y.max(s.at[1]), (x + w).min(s.at[0] + sw), (y + h).min(s.at[1] + sh));
        if r <= l || b <= t {
            continue;
        }
        let part = c.shot(&s, [l - s.at[0], t - s.at[1], r - l, b - t])?;
        if (l, t, r, b) == (x, y, x + w, y + h) {
            return Ok(part);
        }
        image::imageops::replace(&mut out, &part, (l - x) as i64, (t - y) as i64);
    }
    Ok(out)
}
pub fn capture(x: i32, y: i32, w: u32, h: u32) -> Result<RgbaImage, String> {
    may_look()?;
    picture(&content()?, [x, y, w as i32, h as i32])
}
/// Pictures of all screens, in the order of `areas`.
pub fn freeze(areas: &[[i32; 4]]) -> Result<Vec<RgbaImage>, String> {
    may_look()?;
    let c = content()?;
    areas.iter().map(|a| picture(&c, *a)).collect()
}

// ---------- windows of other programs ----------

#[derive(Debug)]
struct Win {
    id: u32,
    pid: i32,
    layer: i32,
    seen: bool,
    /// In points
    r: [f64; 4],
    title: String,
    owner: String,
}

fn list(option: CGWindowListOption, id: u32) -> Vec<Win> {
    let Some(a) = CGWindowListCopyWindowInfo(option, id) else { return vec![] };
    // The two kinds of lists are the same thing in memory.
    let a: &NSArray<NSDictionary<NSString, AnyObject>> = unsafe { &*(CFRetained::as_ptr(&a).as_ptr() as *const _) };
    a.iter()
        .filter_map(|d| {
            let get = |k: &str| d.objectForKey(&NSString::from_str(k));
            let n = |k: &str| get(k).and_then(|v| v.downcast::<NSNumber>().ok());
            let t = |k: &str| get(k).and_then(|v| v.downcast::<NSString>().ok()).map_or(String::new(), |s| s.to_string());
            let b = get("kCGWindowBounds")?;
            let mut r = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
            if !unsafe { CGRectMakeWithDictionaryRepresentation(Some(&*(Retained::as_ptr(&b) as *const CFDictionary)), &mut r) } {
                return None;
            }
            let clear = n("kCGWindowAlpha").is_some_and(|a| a.doubleValue() < 0.05);
            Some(Win {
                id: n("kCGWindowNumber")?.unsignedIntValue(),
                pid: n("kCGWindowOwnerPID")?.intValue(),
                layer: n("kCGWindowLayer")?.intValue(),
                seen: n("kCGWindowIsOnscreen").is_some_and(|b| b.boolValue()) && !clear,
                r: [r.origin.x, r.origin.y, r.size.width, r.size.height],
                title: t("kCGWindowName"),
                owner: t("kCGWindowOwnerName"),
            })
        })
        .collect()
}
fn on_screen() -> Vec<Win> {
    list(CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements, 0).into_iter().filter(|w| w.seen).collect()
}
fn to_px(all: &[Screen], r: [f64; 4]) -> Option<[i32; 4]> {
    Some(near_pt(all, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)?.rect_px(r))
}

pub fn windows() -> Vec<WinRect> {
    let all = screens();
    on_screen()
        .into_iter()
        // Normal windows are on layer 0. Ours that help are higher.
        .filter(|w| w.layer == 0 && w.r[2] > 20.0 && w.r[3] > 20.0)
        .filter_map(|w| to_px(&all, w.r).map(|[x, y, ww, h]| WinRect { id: w.id as i64, x, y, w: ww, h, title: if w.title.is_empty() { w.owner } else { w.title } }))
        .collect()
}
/// Where a window is now. `None` when it was closed, `Some(None)` while it is minimised.
pub fn window_at(id: i64) -> Option<Option<(i32, i32)>> {
    let w = list(CGWindowListOption::OptionIncludingWindow, id as u32).into_iter().next()?;
    Some(if w.seen { to_px(&screens(), w.r).map(|r| (r[0], r[1])) } else { None })
}
pub fn to_front(id: i64) {
    if let Some(w) = list(CGWindowListOption::OptionIncludingWindow, id as u32).first() {
        activate(w.pid);
    }
}

fn front_app() -> Option<Retained<NSRunningApplication>> {
    NSWorkspace::sharedWorkspace().frontmostApplication()
}
fn activate(pid: i32) {
    if let Some(a) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
        a.activateWithOptions(NSApplicationActivationOptions::empty());
    }
}
fn ours() -> i32 {
    std::process::id() as i32
}
fn name(a: &NSRunningApplication) -> Option<String> {
    a.localizedName().map(|n| n.to_string())
}
pub fn running_apps() -> Vec<String> {
    let mut v: Vec<String> = NSWorkspace::sharedWorkspace().runningApplications().iter().filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular && a.processIdentifier() != ours()).filter_map(|a| name(&a)).collect();
    v.sort();
    v.dedup();
    v
}

/// The last other program that was in front. A click on one of our windows brings ours to the front.
static OTHER: AtomicI32 = AtomicI32::new(0);
/// Where `give_back` goes, or 0 to stay
static BACK: AtomicI32 = AtomicI32::new(0);

fn other_in_front() -> i32 {
    match front_app().map(|a| a.processIdentifier()) {
        Some(p) if p != ours() && p > 0 => {
            OTHER.store(p, SeqCst);
            p
        }
        _ => OTHER.load(SeqCst),
    }
}
pub fn front() -> i64 {
    other_in_front() as i64
}
pub fn remember_front(app: &tauri::AppHandle) {
    let here = app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
    BACK.store(if here { 0 } else { other_in_front() }, SeqCst);
}
pub fn give_back(_: &tauri::AppHandle) {
    let p = BACK.swap(0, SeqCst);
    if p > 0 {
        activate(p);
    }
}

// ---------- clipboard ----------

pub fn clip_seq() -> u64 {
    NSPasteboard::generalPasteboard().changeCount() as u64
}
pub fn clip_sources() -> Vec<String> {
    front_app().and_then(|a| name(&a)).into_iter().collect()
}
/// Password managers mark what they copy: http://nspasteboard.org
pub fn clip_private() -> bool {
    let marks = ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType"];
    NSPasteboard::generalPasteboard().types().is_some_and(|t| t.iter().any(|t| marks.contains(&t.to_string().as_str())))
}
/// Calls `on_change` on its own thread after each clipboard change. A Mac does not tell, so it is asked.
pub fn watch_clipboard(on_change: impl Fn() + Send + 'static) {
    // Read before the thread starts, or a copy made meanwhile would be missed.
    let mut last = clip_seq();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(250));
            objc2::rc::autoreleasepool(|_| {
                other_in_front();
                let now = clip_seq();
                if now != last {
                    last = now;
                    on_change();
                }
            });
        }
    });
}

// ---------- acting for the person ----------

/// Pressing keys and turning the wheel need a permission. `ask` shows the question of the Mac.
fn may_act(ask: bool) -> bool {
    unsafe {
        if AXIsProcessTrusted() || !ask {
            return AXIsProcessTrusted();
        }
        let d = CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(true)]);
        AXIsProcessTrustedWithOptions(Some(d.as_opaque()))
    }
}
/// Scrolling for the person
pub fn may_scroll() -> Result<(), String> {
    if may_act(true) { Ok(()) } else { Err("Allow “Ovisha Snip” in System Settings › Privacy & Security › Accessibility. Then it can scroll for you.".into()) }
}

pub fn point_at(x: i32, y: i32) {
    if let Some(s) = screen_at(x, y) {
        let (x, y) = s.to_pt(x as f64, y as f64);
        CGWarpMouseCursorPosition(CGPoint::new(x, y));
    }
}
/// Turns the wheel. Positive is down.
pub fn wheel(x: i32, y: i32, by: i32) {
    point_at(x, y);
    for _ in 0..by.abs() {
        let e = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 1, -50 * by.signum(), 0, 0);
        CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn held(b: CGMouseButton) -> bool {
    CGEventSource::button_state(CGEventSourceStateID::CombinedSessionState, b)
}
/// Goes up with each press. A tap on a trackpad can be over before anyone looks whether the button is down.
pub(super) fn presses(right: bool) -> u32 {
    CGEventSource::counter_for_event_type(CGEventSourceStateID::CombinedSessionState, if right { CGEventType::RightMouseDown } else { CGEventType::LeftMouseDown })
}

/// While this exists, the Mac does not slow this program down when no window of it is in front.
pub(super) struct Awake(Retained<ProtocolObject<dyn NSObjectProtocol>>);
unsafe impl Send for Awake {}
impl Awake {
    pub fn new() -> Self {
        let why = NSString::from_str("Following the screen");
        Self(NSProcessInfo::processInfo().beginActivityWithOptions_reason(NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical, &why))
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}

/// Where the mouse is, and whether its button is down
pub fn mouse() -> Option<(i32, i32, bool)> {
    pointer().map(|(x, y)| (x, y, held(CGMouseButton::Left)))
}

/// ⌘V in this program.
pub fn paste(to: i64) {
    // Without the permission nothing would happen. The text is on the clipboard either way.
    if !may_act(true) {
        return;
    }
    let to = to as i32;
    for _ in 0..12 {
        if to <= 0 || front_app().is_some_and(|a| a.processIdentifier() == to) {
            break;
        }
        activate(to);
        std::thread::sleep(Duration::from_millis(30));
    }
    std::thread::sleep(Duration::from_millis(90));
    for down in [true, false] {
        let e = CGEvent::new_keyboard_event(None, 9, down);
        // Only ⌘, whatever is still held from the shortcut.
        CGEvent::set_flags(e.as_deref(), CGEventFlags::MaskCommand);
        CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    std::process::Command::new("/usr/bin/open").arg(url).spawn().map(|_| ()).map_err(|_| "The browser could not be opened".into())
}

// ---------- clicks and shortcuts ----------

/// Calls `send` for every click, until `stop`. Blocks, so it needs its own thread.
pub fn watch_clicks(stop: Arc<AtomicBool>, blocked: Vec<String>, send: impl Fn(Click) + 'static) -> Result<(), String> {
    may_look()?;
    // Names of buttons need this permission. Without it the steps only have pictures.
    let names = may_act(true);
    // A menu is gone soon after a click, so the picture has to be there already.
    let mut live: HashMap<u32, Stream> = HashMap::new();
    let count = || [presses(false), presses(true)];
    let mut was = count();
    let _awake = Awake::new();
    while !stop.load(SeqCst) {
        objc2::rc::autoreleasepool(|_| -> Result<(), String> {
            let Some(p) = pointer() else { return Ok(()) };
            let Some(s) = screen_at(p.0, p.1) else { return Ok(()) };
            if !live.contains_key(&s.id) {
                live.insert(s.id, Stream::start(&s, 1.0, false)?);
            }
            let now = count();
            let new = (0..2).find(|i| now[*i] != was[*i]);
            was = now;
            if let Some(i) = new {
                if let Some(c) = look(&s, &live[&s.id], p, i == 1, &blocked, names) {
                    send(c);
                }
            }
            Ok(())
        })?;
        std::thread::sleep(Duration::from_millis(4));
    }
    Ok(())
}

fn look(s: &Screen, live: &Stream, p: (i32, i32), right: bool, blocked: &[String], names: bool) -> Option<Click> {
    let (sw, sh) = s.size();
    let whole = live.picture([0, 0, sw, sh])?;
    let pt = s.to_pt(p.0 as f64, p.1 as f64);
    let all = on_screen();
    let under = all.iter().find(|w| w.owner != "Dock" && w.owner != "Window Server" && pt.0 >= w.r[0] && pt.1 >= w.r[1] && pt.0 < w.r[0] + w.r[2] && pt.1 < w.r[1] + w.r[3]);
    if under.is_some_and(|w| blocked.iter().any(|b| b.eq_ignore_ascii_case(&w.owner))) {
        return None;
    }
    let edges = |w: &Win| {
        let [x, y, ww, h] = s.rect_px(w.r);
        [x, y, x + ww, y + h]
    };
    let screen = [s.at[0], s.at[1], s.at[0] + sw, s.at[1] + sh];
    // A menu is a window of its own. The picture then shows the program it belongs to as well.
    let with = under.filter(|w| w.layer > 0).and_then(|m| all.iter().find(|w| w.layer == 0 && w.pid == m.pid));
    let [x0, y0, x1, y1] = super::picture_area(under.map_or(screen, edges), with.map(edges), screen);
    let img = image::imageops::crop_imm(&whole, (x0 - s.at[0]) as u32, (y0 - s.at[1]) as u32, (x1 - x0) as u32, (y1 - y0) as u32).to_image();
    let (name, what) = if names { thing(pt).unwrap_or((String::new(), What::Other)) } else { (String::new(), What::Other) };
    Some(Click { img, x: p.0 - x0, y: p.1 - y0, screen: p, right, at: Instant::now(), name, what })
}

/// The name and the kind of what is at this place, as a screen reader would say it. What is written in a field is never read.
fn thing((x, y): (f64, f64)) -> Option<(String, What)> {
    unsafe {
        let all = AXUIElement::new_system_wide();
        all.set_messaging_timeout(0.25);
        let mut e: *const AXUIElement = std::ptr::null();
        if all.copy_element_at_position(x as f32, y as f32, NonNull::from(&mut e)) != AXError::Success {
            return None;
        }
        let e = CFRetained::from_raw(NonNull::new(e as *mut AXUIElement)?);
        let text = |k: &'static str| {
            let mut v: *const CFType = std::ptr::null();
            let ok = e.copy_attribute_value(&CFString::from_static_str(k), NonNull::from(&mut v)) == AXError::Success;
            let v = CFRetained::from_raw(NonNull::new(v as *mut CFType).filter(|_| ok)?);
            v.downcast::<CFString>().ok().map(|s| s.to_string().trim().to_string()).filter(|s| !s.is_empty())
        };
        let (role, kind) = (text("AXRole")?, text("AXSubrole").unwrap_or_default());
        let what = match (role.as_str(), kind.as_str()) {
            (_, "AXTabButton") => What::Tab,
            ("AXButton" | "AXMenuButton" | "AXPopUpButton" | "AXCheckBox" | "AXImage" | "AXStaticText" | "AXDisclosureTriangle", _) => What::Button,
            ("AXMenuItem" | "AXMenuBarItem" | "AXRadioButton" | "AXRow" | "AXCell" | "AXDockItem", _) => What::Choice,
            ("AXTextField" | "AXTextArea" | "AXComboBox" | "AXIncrementor", _) => What::Field,
            ("AXLink", _) => What::Link,
            _ => What::Other,
        };
        let name = text("AXTitle").or_else(|| text("AXDescription")).or_else(|| if role == "AXStaticText" { text("AXValue") } else { None });
        Some((name.unwrap_or_default(), what))
    }
}

/// Keys of a Mac, with the numbers that Windows gives them
const KEYS: [(u16, u16); 72] = [
    (0, 0x41), (11, 0x42), (8, 0x43), (2, 0x44), (14, 0x45), (3, 0x46), (5, 0x47), (4, 0x48), (34, 0x49), (38, 0x4A), (40, 0x4B), (37, 0x4C), (46, 0x4D), (45, 0x4E), (31, 0x4F), (35, 0x50), (12, 0x51), (15, 0x52), (1, 0x53), (17, 0x54), (32, 0x55), (9, 0x56), (13, 0x57), (7, 0x58), (16, 0x59), (6, 0x5A),
    (29, 0x30), (18, 0x31), (19, 0x32), (20, 0x33), (21, 0x34), (23, 0x35), (22, 0x36), (26, 0x37), (28, 0x38), (25, 0x39),
    (122, 0x70), (120, 0x71), (99, 0x72), (118, 0x73), (96, 0x74), (97, 0x75), (98, 0x76), (100, 0x77), (101, 0x78), (109, 0x79), (103, 0x7A), (111, 0x7B),
    (51, 0x08), (48, 0x09), (36, 0x0D), (76, 0x0D), (53, 0x1B), (49, 0x20), (116, 0x21), (121, 0x22), (119, 0x23), (115, 0x24), (123, 0x25), (126, 0x26), (124, 0x27), (125, 0x28), (117, 0x2E), (24, 0xBB), (69, 0xBB), (27, 0xBD), (78, 0xBD),
    (82, 0x30), (83, 0x31), (84, 0x32), (85, 0x33), (86, 0x34),
];

/// Calls `send` with shortcuts such as `⌘ C`. Ordinary typing is never looked at.
pub fn watch_keys(stop: Arc<AtomicBool>, send: impl Fn(String) + Send + 'static) {
    let from = CGEventSourceStateID::CombinedSessionState;
    let mut down: HashSet<u16> = HashSet::new();
    while !stop.load(SeqCst) {
        std::thread::sleep(Duration::from_millis(12));
        let f = CGEventSource::flags_state(from);
        let on = |m| f.contains(m);
        let (ctrl, alt, shift, cmd) = (on(CGEventFlags::MaskControl), on(CGEventFlags::MaskAlternate), on(CGEventFlags::MaskShift), on(CGEventFlags::MaskCommand));
        for (key, same) in KEYS {
            // ⌥ alone types other letters. Then, and without any of them, only keys that never type are looked at.
            if !ctrl && !cmd && !matches!(same, 0x70..=0x7B | 0x09 | 0x0D | 0x1B | 0x2E) {
                down.remove(&key);
                continue;
            }
            if !CGEventSource::key_state(from, key) {
                down.remove(&key);
            } else if down.insert(key) {
                if let Some(t) = super::key_words(same, ctrl, alt, shift, cmd) {
                    send(t);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_never_overlap() {
        // A sharp laptop, a larger plain screen on its right, and one above.
        let all = spread(&[(1, [0.0, 0.0, 1512.0, 982.0], 2.0), (2, [1512.0, -200.0, 1920.0, 1080.0], 1.0), (3, [0.0, -1080.0, 1512.0, 1080.0], 1.0)]);
        let r: Vec<[i32; 4]> = all.iter().map(|s| [s.at[0], s.at[1], s.at[0] + s.size().0, s.at[1] + s.size().1]).collect();
        assert_eq!(r[0], [0, 0, 3024, 1964]);
        assert_eq!(r[1], [3024, -400, 4944, 680]);
        for (i, a) in r.iter().enumerate() {
            for b in &r[i + 1..] {
                assert!(a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1], "{a:?} {b:?}");
            }
        }
        // There and back again
        for (x, y) in [(10.0, 20.0), (1600.0, 100.0), (700.0, -500.0)] {
            let s = near_pt(&all, x, y).unwrap();
            let (px, py) = s.to_px(x, y);
            assert_eq!((near_px(&all, px, py).unwrap(), s.to_pt(px, py)), (s, (x, y)));
        }
        // In the gap beside a plain screen the nearest one counts.
        assert_eq!(near_px(&all, 2000.0, -1500.0).unwrap().id, 3);
    }

    #[test]
    fn notices_copies_and_respects_private_ones() {
        let (tx, rx) = std::sync::mpsc::channel();
        watch_clipboard(move || {
            let _ = tx.send(());
        });
        let before = clip_seq();
        let mut c = arboard::Clipboard::new().unwrap();
        c.set_text("नमस्कार").unwrap();
        rx.recv_timeout(Duration::from_secs(3)).expect("copy is noticed");
        assert!(clip_seq() > before && !clip_private());
        assert_eq!(c.get_text().unwrap(), "नमस्कार");
        let b = NSPasteboard::generalPasteboard();
        b.clearContents();
        b.setString_forType(&NSString::from_str("secret"), &NSString::from_str("public.utf8-plain-text"));
        b.setString_forType(&NSString::from_str(""), &NSString::from_str("org.nspasteboard.ConcealedType"));
        assert!(clip_private());
        b.clearContents();
    }

    #[test]
    fn captures_the_screen() {
        if !CGPreflightScreenCaptureAccess() {
            return println!("no permission to look at the screen here");
        }
        let s = screens()[0];
        let (w, h) = s.size();
        let img = capture(0, 0, w as u32, h as u32).unwrap();
        assert_eq!(img.dimensions(), (w as u32, h as u32));
        let first = *img.get_pixel(0, 0);
        assert!(img.pixels().any(|p| *p != first), "the screen is not empty");
        // A part is exactly that part, and over the edge is black.
        let part = capture(-10, 5, 210, 100).unwrap();
        assert_eq!((part.dimensions(), part.get_pixel(3, 3).0), ((210, 100), [0, 0, 0, 255]));
        assert!(!windows().iter().any(|w| w.w <= 0));
    }
}
