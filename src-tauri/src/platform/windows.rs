use super::WinRect;
use image::RgbaImage;
use std::sync::{mpsc, OnceLock};
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HGLOBAL, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Copies a rectangle of the desktop, in physical pixels.
pub fn capture(x: i32, y: i32, w: u32, h: u32) -> Result<RgbaImage, String> {
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err("Windows did not give access to the screen".into());
        }
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w as i32, h as i32);
        let old = SelectObject(mem, bmp.into());
        let copied = BitBlt(mem, 0, 0, w as i32, h as i32, Some(screen), x, y, SRCCOPY | CAPTUREBLT);
        SelectObject(mem, old);

        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; w as usize * h as usize * 4];
        let rows = GetDIBits(mem, bmp, 0, h, Some(px.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);

        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        copied.map_err(|e| e.to_string())?;
        if rows == 0 {
            return Err("Windows could not read the screen".into());
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        RgbaImage::from_raw(w, h, px).ok_or_else(|| "The screen size was not valid".into())
    }
}

unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
    (*(out.0 as *mut Vec<HWND>)).push(hwnd);
    true.into()
}

/// Normal, visible windows, front-most first.
fn top_windows() -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
        all.retain(|&h| {
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                return false;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            let mut class = [0u16; 64];
            let n = GetClassNameW(h, &mut class) as usize;
            let class = String::from_utf16_lossy(&class[..n]);
            cloaked == 0 && class != "Progman" && class != "WorkerW" && !title_of(h).is_empty()
        });
    }
    all
}

fn title_of(h: HWND) -> String {
    let mut t = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut t) } as usize;
    String::from_utf16_lossy(&t[..n])
}

fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

fn exe_of(h: HWND) -> Option<String> {
    if h.is_invalid() {
        return None;
    }
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid_of(h)).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        String::from_utf16_lossy(&buf[..n as usize]).rsplit('\\').next().map(|s| s.to_lowercase())
    }
}

pub fn windows() -> Vec<WinRect> {
    top_windows()
        .into_iter()
        .filter_map(|h| unsafe {
            let mut r = RECT::default();
            // The visible frame, without the invisible resize border.
            if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, 16).is_err() {
                GetWindowRect(h, &mut r).ok()?;
            }
            let (w, hh) = (r.right - r.left, r.bottom - r.top);
            (w > 20 && hh > 20).then(|| WinRect { id: h.0 as i64, x: r.left, y: r.top, w, h: hh, title: title_of(h) })
        })
        .collect()
}

/// Program names (like `chrome.exe`) that have a window open now.
pub fn running_apps() -> Vec<String> {
    let mut v: Vec<String> = top_windows().into_iter().filter(|&h| pid_of(h) != std::process::id()).filter_map(exe_of).collect();
    v.sort();
    v.dedup();
    v
}

/// Goes up by one each time any program changes the clipboard.
pub fn clip_seq() -> u64 {
    unsafe { GetClipboardSequenceNumber() as u64 }
}

/// Programs that may have put the current content on the clipboard.
pub fn clip_sources() -> Vec<String> {
    unsafe {
        let owner = GetClipboardOwner().ok().and_then(exe_of);
        let front = exe_of(GetForegroundWindow());
        owner.into_iter().chain(front).collect()
    }
}

/// True when the program that copied asked clipboard tools not to keep it. Password managers do this.
pub fn clip_private() -> bool {
    unsafe {
        let has = |name: PCWSTR| IsClipboardFormatAvailable(RegisterClipboardFormatW(name)).is_ok();
        if has(w!("ExcludeClipboardContentFromMonitorProcessing")) || has(w!("Clipboard Viewer Ignore")) {
            return true;
        }
        if !has(w!("CanIncludeInClipboardHistory")) {
            return false;
        }
        for _ in 0..5 {
            if OpenClipboard(None).is_ok() {
                let mut private = true;
                if let Ok(data) = GetClipboardData(RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"))) {
                    let g = HGLOBAL(data.0);
                    let p = GlobalLock(g) as *const u32;
                    if !p.is_null() && GlobalSize(g) >= 4 {
                        private = p.read_unaligned() == 0;
                    }
                    let _ = GlobalUnlock(g);
                }
                let _ = CloseClipboard();
                return private;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        true // when in doubt, do not keep it
    }
}

/// Moves and resizes in one step, so that a window which grows to the left does not jump.
pub fn place(w: &tauri::WebviewWindow, x: i32, y: i32, width: u32, height: u32) {
    if let Ok(h) = w.hwnd() {
        place_raw(HWND(h.0 as _), x, y, width as i32, height as i32);
    }
}

/// Cuts the middle out of a window. Only a line around the edge is left, and clicks inside go to what is behind.
pub fn hollow(w: &tauri::WebviewWindow, width: i32, height: i32, line: i32) {
    if let Ok(h) = w.hwnd() {
        unsafe {
            let all = CreateRectRgn(0, 0, width, height);
            let middle = CreateRectRgn(line, line, width - line, height - line);
            CombineRgn(Some(all), Some(all), Some(middle), RGN_DIFF);
            let _ = DeleteObject(middle.into());
            // Windows owns `all` from here on.
            SetWindowRgn(HWND(h.0 as _), Some(all), true);
        }
    }
}

fn place_raw(h: HWND, x: i32, y: i32, width: i32, height: i32) {
    unsafe {
        // Windows does not let a window with a (hidden) title bar be narrower than about 136 pixels. A popup may be any size.
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        let popup = style & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0) | WS_POPUP.0;
        if popup != style {
            SetWindowLongW(h, GWL_STYLE, popup as i32);
        }
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, y, width, height, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
    }
}

static CHANGED: OnceLock<mpsc::Sender<()>> = OnceLock::new();

unsafe extern "system" fn listener(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        if let Some(tx) = CHANGED.get() {
            let _ = tx.send(());
        }
        return LRESULT(0);
    }
    DefWindowProcW(h, msg, w, l)
}

/// Calls `on_change` on its own thread after each clipboard change.
pub fn watch_clipboard(on_change: impl Fn() + Send + 'static) {
    let (tx, rx) = mpsc::channel();
    if CHANGED.set(tx).is_err() {
        return;
    }
    std::thread::spawn(|| unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW { lpfnWndProc: Some(listener), hInstance: module.into(), lpszClassName: w!("OvishaSnipClipboard"), ..Default::default() };
        RegisterClassW(&class);
        let Ok(h) = CreateWindowExW(Default::default(), class.lpszClassName, w!(""), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(class.hInstance), None) else { return };
        if AddClipboardFormatListener(h).is_err() {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    });
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            // Programs often change the clipboard several times for one copy.
            while rx.recv_timeout(std::time::Duration::from_millis(60)).is_ok() {}
            on_change();
        }
    });
}

/// Reads text in a picture with the text recognition that is part of Windows. Nothing leaves the computer.
pub fn read_text(img: &RgbaImage) -> Result<String, String> {
    use ::windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use ::windows::Media::Ocr::OcrEngine;
    use ::windows::Storage::Streams::DataWriter;
    use ::windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    let max = OcrEngine::MaxImageDimension().unwrap_or(2600);
    // Small screen text is recognised better when enlarged.
    let up = if img.width().max(img.height()) * 2 <= max { 2.0 } else { (max as f32 / img.width().max(img.height()) as f32).min(1.0) };
    let img = if up == 1.0 {
        img.clone()
    } else {
        image::imageops::resize(img, ((img.width() as f32 * up) as u32).max(1), ((img.height() as f32 * up) as u32).max(1), image::imageops::FilterType::CatmullRom)
    };
    std::thread::spawn(move || {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| "Windows has no text recognition language installed".to_string())?;
        let mut px = img.as_raw().clone();
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        let run = || -> ::windows::core::Result<String> {
            let writer = DataWriter::new()?;
            writer.WriteBytes(&px)?;
            let bmp = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, img.width() as i32, img.height() as i32)?;
            let found = engine.RecognizeAsync(&bmp)?.get()?;
            let mut lines = Vec::new();
            for l in found.Lines()? {
                lines.push(l.Text()?.to_string());
            }
            Ok(lines.join("\r\n"))
        };
        run().map_err(|e| format!("Windows could not read the text: {}", e.message()))
    })
    .join()
    .map_err(|_| "Windows could not read the text".to_string())?
}

#[cfg(test)]
mod tests {
    //! Run on Windows with `cargo test -- --test-threads=1`. They use the real screen and clipboard.
    use super::*;
    use std::time::Duration;

    #[test]
    fn captures_the_exact_screen_pixels() {
        unsafe {
            let dc = GetDC(None);
            for (i, c) in [0x0000FFu32, 0x00FF00, 0xFF0000].iter().enumerate() {
                let brush = CreateSolidBrush(::windows::Win32::Foundation::COLORREF(*c));
                FillRect(dc, &RECT { left: 10 + i as i32 * 10, top: 10, right: 20 + i as i32 * 10, bottom: 20 }, brush);
            }
            ReleaseDC(None, dc);
        }
        let img = capture(10, 10, 30, 10).unwrap();
        assert_eq!(img.dimensions(), (30, 10));
        assert_eq!([img.get_pixel(5, 5).0, img.get_pixel(15, 5).0, img.get_pixel(25, 5).0], [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]);
    }

    #[test]
    fn finds_windows_and_programs() {
        unsafe {
            let m = GetModuleHandleW(None).unwrap();
            let h = CreateWindowExW(Default::default(), w!("STATIC"), w!("Snip test मराठी"), WS_POPUP | WS_VISIBLE, 100, 120, 300, 200, None, None, Some(m.into()), None).unwrap();
            let found = super::windows().into_iter().find(|w| w.title == "Snip test मराठी").expect("window is listed");
            assert_eq!((found.x, found.y, found.w, found.h), (100, 120, 300, 200));
            assert!(exe_of(h).unwrap().ends_with(".exe"));
            let _ = DestroyWindow(h);
        }
    }

    #[test]
    fn floating_button_can_be_tiny() {
        unsafe {
            let m = GetModuleHandleW(None).unwrap();
            let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("STATIC"), w!("float"), WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE, 0, 0, 400, 300, None, None, Some(m.into()), None).unwrap();
            for (x, y, w, hh) in [(300, 200, 56, 56), (130, 200, 226, 56), (300, 200, 56, 56), (300, 30, 56, 226)] {
                place_raw(h, x, y, w, hh);
                let mut r = RECT::default();
                GetWindowRect(h, &mut r).unwrap();
                assert_eq!((r.left, r.top, r.right - r.left, r.bottom - r.top), (x, y, w, hh));
                assert!(IsWindowVisible(h).as_bool());
            }
            let _ = DestroyWindow(h);
        }
    }

    #[test]
    fn notices_copies_and_respects_private_ones() {
        let (tx, rx) = mpsc::channel();
        watch_clipboard(move || {
            let _ = tx.send(());
        });
        std::thread::sleep(Duration::from_millis(300));
        let mut c = arboard::Clipboard::new().unwrap();

        let before = clip_seq();
        c.set_text("नमस्कार").unwrap();
        rx.recv_timeout(Duration::from_secs(3)).expect("copy is noticed");
        assert!(clip_seq() > before && !clip_private());
        assert_eq!(c.get_text().unwrap(), "नमस्कार");

        let img = RgbaImage::from_fn(7, 5, |x, y| image::Rgba([x as u8 * 30, y as u8 * 40, 9, 255]));
        c.set_image(arboard::ImageData { width: 7, height: 5, bytes: img.as_raw().into() }).unwrap();
        rx.recv_timeout(Duration::from_secs(3)).expect("picture is noticed");
        assert_eq!(c.get_image().unwrap().bytes.as_ref(), img.as_raw().as_slice());

        // What password managers do.
        unsafe {
            OpenClipboard(None).unwrap();
            let f = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
            let g = ::windows::Win32::System::Memory::GlobalAlloc(::windows::Win32::System::Memory::GMEM_MOVEABLE, 4).unwrap();
            SetClipboardData(f, Some(::windows::Win32::Foundation::HANDLE(g.0))).unwrap();
            CloseClipboard().unwrap();
        }
        assert!(clip_private());
    }

    #[test]
    fn reading_text_never_crashes() {
        let r = read_text(&RgbaImage::from_pixel(200, 60, image::Rgba([255; 4])));
        println!("{r:?}");
    }
}
