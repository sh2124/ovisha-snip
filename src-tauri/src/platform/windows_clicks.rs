//! Watches mouse clicks for automatic guides: a picture from just before the click, and the name of what is clicked.
use super::{windows::*, Click, What};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

type Under = Arc<Mutex<Option<(RECT, String, What)>>>;

struct Hook {
    under: Under,
    blocked: Vec<String>,
    send: Box<dyn Fn(Click)>,
}
thread_local!(static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) });

/// Calls `send` for every click outside this app, until `stop`. Blocks, so it needs its own thread.
pub fn watch_clicks(stop: Arc<AtomicBool>, blocked: Vec<String>, send: impl Fn(Click) + 'static) -> Result<(), String> {
    let under: Under = Arc::default();
    let (u, s) = (under.clone(), stop.clone());
    // Asking another program for a name can be slow, so it is done while the mouse moves and never during the click.
    std::thread::spawn(move || follow(u, s));
    HOOK.set(Some(Hook { under, blocked, send: Box::new(send) }));
    unsafe {
        let module = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(module.into()), 0).map_err(|_| "Windows did not allow watching clicks")?;
        // Wakes the loop, so that `stop` is seen.
        let timer = SetTimer(None, 0, 60, None);
        let mut m = MSG::default();
        while !stop.load(SeqCst) && GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        let _ = KillTimer(None, timer);
        let _ = UnhookWindowsHookEx(hook);
    }
    HOOK.set(None);
    Ok(())
}

unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (left, right) = (w.0 as u32 == WM_LBUTTONDOWN, w.0 as u32 == WM_RBUTTONDOWN);
    if code >= 0 && (left || right) {
        let p = (*(l.0 as *const MSLLHOOKSTRUCT)).pt;
        HOOK.with_borrow(|h| {
            if let Some(h) = h {
                if let Some(c) = look(h, p, right) {
                    (h.send)(c);
                }
            }
        });
    }
    CallNextHookEx(None, code, w, l)
}

fn frame_of(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, 16).is_err() {
            let _ = GetWindowRect(h, &mut r);
        }
    }
    r
}

/// Windows drops a hook that takes long. This only copies the screen, about 20 milliseconds.
unsafe fn look(hook: &Hook, p: POINT, right: bool) -> Option<Click> {
    let top = GetAncestor(WindowFromPoint(p), GA_ROOT);
    if top.is_invalid() || pid_of(top) == std::process::id() {
        return None;
    }
    if exe_of(top).is_some_and(|x| hook.blocked.iter().any(|b| b.eq_ignore_ascii_case(&x))) {
        return None;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut info);
    let front = GetForegroundWindow();
    // A menu is a window of its own. The picture then shows the program it belongs to as well.
    let menu = GetWindowLongW(top, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0;
    let with = (menu && !front.is_invalid() && pid_of(front) == pid_of(top)).then(|| frame_of(front));
    let t = |r: RECT| [r.left, r.top, r.right, r.bottom];
    let [x, y, x1, y1] = super::picture_area(t(frame_of(top)), with.map(t), t(info.rcMonitor));
    let img = capture(x, y, (x1 - x) as u32, (y1 - y) as u32).ok()?;
    let name = hook.under.try_lock().ok().and_then(|u| u.clone()).filter(|(r, _, _)| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom);
    let (name, what) = name.map_or((String::new(), What::Other), |(_, n, w)| (n, w));
    Some(Click { img, x: p.x - x, y: p.y - y, screen: (p.x, p.y), right, at: Instant::now(), name, what })
}

fn follow(under: Under, stop: Arc<AtomicBool>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Ok(ui) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) {
            let (mut last, mut when) = (POINT { x: i32::MIN, y: 0 }, Instant::now());
            while !stop.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(40));
                let mut p = POINT::default();
                if GetCursorPos(&mut p).is_err() || (p == last && when.elapsed() < Duration::from_millis(400)) {
                    continue;
                }
                (last, when) = (p, Instant::now());
                let found = ui.ElementFromPoint(p).ok().and_then(|e| {
                    let r = e.CurrentBoundingRectangle().ok()?;
                    let name = e.CurrentName().ok()?.to_string();
                    Some((r, name, what(e.CurrentControlType().unwrap_or_default())))
                });
                *under.lock().unwrap() = found;
            }
        }
        CoUninitialize();
    }
}

fn what(t: UIA_CONTROLTYPE_ID) -> What {
    #[allow(non_upper_case_globals)]
    match t {
        UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => What::Button,
        UIA_MenuItemControlTypeId | UIA_ListItemControlTypeId | UIA_TreeItemControlTypeId | UIA_DataItemControlTypeId | UIA_RadioButtonControlTypeId => What::Choice,
        UIA_EditControlTypeId | UIA_ComboBoxControlTypeId | UIA_SpinnerControlTypeId => What::Field,
        UIA_TabItemControlTypeId => What::Tab,
        UIA_HyperlinkControlTypeId => What::Link,
        UIA_CheckBoxControlTypeId | UIA_ImageControlTypeId | UIA_TextControlTypeId | UIA_HeaderItemControlTypeId => What::Button,
        _ => What::Other,
    }
}

// ---------- acting for the person ----------

use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub fn point_at(x: i32, y: i32) {
    unsafe {
        let _ = SetCursorPos(x, y);
    }
}

/// Turns the wheel at this place. Positive is down.
pub fn wheel(x: i32, y: i32, by: i32) {
    point_at(x, y);
    for _ in 0..by.abs() {
        let turn = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: (-120 * by.signum()) as u32, dwFlags: MOUSEEVENTF_WHEEL, ..Default::default() } } };
        unsafe { SendInput(&[turn], std::mem::size_of::<INPUT>() as i32) };
        std::thread::sleep(std::time::Duration::from_millis(6));
    }
}

/// The window that has the keyboard
pub fn front() -> i64 {
    unsafe { GetForegroundWindow().0 as i64 }
}

/// Ctrl + V in this window. Keys of the shortcut that are still held are let go first.
pub fn paste(to: i64) {
    let to = HWND(to as *mut _);
    for _ in 0..12 {
        if !to.is_invalid() && unsafe { GetForegroundWindow() } != to {
            unsafe {
                let _ = SetForegroundWindow(to);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        if to.is_invalid() || unsafe { GetForegroundWindow() } == to {
            break;
        }
    }
    // The program needs a moment to give the keyboard back to the field.
    std::thread::sleep(std::time::Duration::from_millis(90));
    let key = |k: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
    let mut all: Vec<INPUT> = [VK_SHIFT, VK_MENU, VK_LWIN].into_iter().filter(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0).map(|k| key(k, true)).collect();
    all.extend([key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)]);
    unsafe { SendInput(&all, std::mem::size_of::<INPUT>() as i32) };
}

/// Where the mouse is, and whether its button went down in a window of another program.
pub fn mouse() -> Option<(i32, i32, bool)> {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok()?;
        // The lowest bit is set when it was pressed since the last look, also very shortly.
        let down = GetAsyncKeyState(VK_LBUTTON.0 as i32) != 0;
        Some((p.x, p.y, down && pid_of(GetAncestor(WindowFromPoint(p), GA_ROOT)) != std::process::id()))
    }
}

type KeySend = Box<dyn Fn(String)>;
thread_local!(static KEYS: RefCell<Option<KeySend>> = const { RefCell::new(None) });

/// Calls `send` with shortcuts such as `Ctrl + C`. Ordinary typing is never looked at, so no password can show up in a video.
pub fn watch_keys(stop: Arc<AtomicBool>, send: impl Fn(String) + Send + 'static) {
    KEYS.set(Some(Box::new(send)));
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0) else { return };
        let timer = SetTimer(None, 0, 60, None);
        let mut m = MSG::default();
        while !stop.load(SeqCst) && GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        let _ = KillTimer(None, timer);
        let _ = UnhookWindowsHookEx(hook);
    }
    KEYS.set(None);
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && (w.0 as u32 == WM_KEYDOWN || w.0 as u32 == WM_SYSKEYDOWN) {
        let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
        let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
        // The right Alt key types letters in many languages.
        if !held(VK_RMENU) {
            if let Some(t) = super::key_words(k.vkCode as u16, held(VK_CONTROL), held(VK_MENU), held(VK_SHIFT), held(VK_LWIN) || held(VK_RWIN)) {
                KEYS.with_borrow(|s| {
                    if let Some(s) = s {
                        s(t);
                    }
                });
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}
