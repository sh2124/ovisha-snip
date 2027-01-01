//! Copies the screen through the graphics card (DXGI desktop duplication).
//! Much quicker than GDI, it does not make the pointer flicker, and windows that ask to be left out
//! of captures (the recording controls) are left out.
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

type R<T> = Result<T, String>;
fn why(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{what} ({:#010x})", e.code().0)
}

pub struct Dup {
    ctx: ID3D11DeviceContext,
    dup: IDXGIOutputDuplication,
    /// The last picture of the whole screen, kept on the card
    last: ID3D11Texture2D,
    /// The part that is read, in memory the processor can see
    stage: ID3D11Texture2D,
    /// Corner of the screen on the desktop, and its size
    screen: (i32, i32, i32, i32),
    size: (u32, u32),
    ready: bool,
    held: bool,
}

/// The screen that holds the whole area, if one does.
fn output_for(x: i32, y: i32, w: u32, h: u32) -> Option<(IDXGIAdapter1, IDXGIOutput, (i32, i32, i32, i32))> {
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for i in 0.. {
            let Ok(a) = f.EnumAdapters1(i) else { break };
            for j in 0.. {
                let Ok(o) = a.EnumOutputs(j) else { break };
                let Ok(d) = o.GetDesc() else { continue };
                let r = d.DesktopCoordinates;
                let turned = d.Rotation != DXGI_MODE_ROTATION_IDENTITY && d.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED;
                if d.AttachedToDesktop.as_bool() && !turned && x >= r.left && y >= r.top && x + w as i32 <= r.right && y + h as i32 <= r.bottom {
                    return Some((a, o, (r.left, r.top, r.right - r.left, r.bottom - r.top)));
                }
            }
        }
        None
    }
}

impl Dup {
    /// Fails when the area is not on one screen, or when Windows does not allow it (some remote sessions).
    pub fn new(x: i32, y: i32, w: u32, h: u32) -> R<Self> {
        let (adapter, output, screen) = output_for(x, y, w, h).ok_or("The area is not on one screen")?;
        unsafe {
            let (mut device, mut ctx) = (None, None);
            D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx)).map_err(why("No graphics device"))?;
            let (device, ctx): (ID3D11Device, ID3D11DeviceContext) = (device.ok_or("No graphics device")?, ctx.ok_or("No graphics device")?);
            let dup = output.cast::<IDXGIOutput1>().map_err(why("Old Windows"))?.DuplicateOutput(&device).map_err(why("Windows did not share the screen"))?;
            let tex = |w: u32, h: u32, stage: bool| -> R<ID3D11Texture2D> {
                let d = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: if stage { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
                    BindFlags: 0,
                    CPUAccessFlags: if stage { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
                    MiscFlags: 0,
                };
                let mut t = None;
                device.CreateTexture2D(&d, None, Some(&mut t)).map_err(why("No graphics memory"))?;
                t.ok_or_else(|| "No graphics memory".into())
            };
            let last = tex(screen.2 as u32, screen.3 as u32, false)?;
            let stage = tex(w, h, true)?;
            Ok(Self { ctx, dup, last, stage, screen, size: (w, h), ready: false, held: false })
        }
    }

    /// Whether the area at x, y still fits on this screen.
    pub fn fits(&self, x: i32, y: i32) -> bool {
        let s = self.screen;
        x >= s.0 && y >= s.1 && x + self.size.0 as i32 <= s.0 + s.2 && y + self.size.1 as i32 <= s.1 + s.3
    }

    /// Takes the newest picture of the screen. Answers whether it is a new one.
    /// An error means the copy has to be made again (the screen changed, or the desktop switched).
    pub fn look(&mut self) -> R<bool> {
        let mut news = false;
        unsafe {
            if self.held {
                let _ = self.dup.ReleaseFrame();
                self.held = false;
            }
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            // Waits only for the very first picture. After that, no news means the screen did not change.
            match self.dup.AcquireNextFrame(if self.ready { 0 } else { 500 }, &mut info, &mut res) {
                Ok(()) => {
                    self.held = true;
                    if info.LastPresentTime != 0 || !self.ready {
                        if let Some(t) = res.and_then(|r| r.cast::<ID3D11Texture2D>().ok()) {
                            self.ctx.CopyResource(&self.last, &t);
                            self.ready = true;
                            news = true;
                        }
                    }
                }
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
                Err(e) => return Err(why("The screen changed")(e)),
            }
            if !self.ready {
                return Err("No picture from the screen yet".into());
            }
        }
        Ok(news)
    }

    /// Writes blue, green, red, unused for each pixel of the area into `out`, from the picture that `look` took.
    pub fn read(&mut self, x: i32, y: i32, out: &mut [u8]) -> R<()> {
        unsafe {
            let (w, h) = self.size;
            let (l, t) = ((x - self.screen.0) as u32, (y - self.screen.1) as u32);
            let b = D3D11_BOX { left: l, top: t, front: 0, right: l + w, bottom: t + h, back: 1 };
            self.ctx.CopySubresourceRegion(&self.stage, 0, 0, 0, 0, &self.last, 0, Some(&b));
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&self.stage, 0, D3D11_MAP_READ, 0, Some(&mut m)).map_err(why("Could not read the screen"))?;
            let row = w as usize * 4;
            let src = std::slice::from_raw_parts(m.pData as *const u8, m.RowPitch as usize * (h as usize - 1) + row);
            for (i, o) in out.chunks_exact_mut(row).take(h as usize).enumerate() {
                let s = i * m.RowPitch as usize;
                o.copy_from_slice(&src[s..s + row]);
            }
            self.ctx.Unmap(&self.stage, 0);
            Ok(())
        }
    }
}

impl Drop for Dup {
    fn drop(&mut self) {
        if self.held {
            unsafe {
                let _ = self.dup.ReleaseFrame();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quick copy must give the same pixels as the slow one. Some test machines have no screen to share; they only say so.
    #[test]
    fn quick_copy_matches_gdi() {
        let (x, y, w, h) = (10, 20, 320, 200);
        let mut d = match Dup::new(x, y, w, h) {
            Ok(d) => d,
            Err(e) => return println!("quick copy not available here: {e}"),
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let t = std::time::Instant::now();
        d.look().unwrap();
        d.read(x, y, &mut px).unwrap();
        let first = t.elapsed();
        let t = std::time::Instant::now();
        for _ in 0..30 {
            d.look().unwrap();
            d.read(x, y, &mut px).unwrap();
        }
        println!("quick copy: first {first:?}, then {:?} each", t.elapsed() / 30);
        let slow = super::super::capture(x, y, w, h).unwrap();
        let same = slow.pixels().zip(px.chunks_exact(4)).filter(|(a, b)| a[0].abs_diff(b[2]) <= 2 && a[1].abs_diff(b[1]) <= 2 && a[2].abs_diff(b[0]) <= 2).count();
        println!("{same} of {} pixels match", w * h);
        assert!(same as f64 >= (w * h) as f64 * 0.98);
        assert!(!d.fits(-100000, 0));
    }

    /// Temporary: what Windows says after a change, for different ways of asking.
    #[test]
    fn aa_look_closer() {
        use windows::core::w;
        use windows::Win32::Foundation::*;
        use windows::Win32::Graphics::Gdi::*;
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let m = GetModuleHandleW(None).unwrap();
            let win = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("STATIC"), w!("closer"), WS_POPUP | WS_VISIBLE, 200, 200, 300, 150, None, None, Some(m.into()), None).unwrap();
            let fill = |c: u32| {
                let dc = GetDC(Some(win));
                let b = CreateSolidBrush(COLORREF(c));
                FillRect(dc, &RECT { left: 0, top: 0, right: 300, bottom: 150 }, b);
                let _ = GdiFlush();
                let _ = DeleteObject(b.into());
                ReleaseDC(Some(win), dc);
                let mut g = MSG::default();
                while PeekMessageW(&mut g, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&g);
                }
            };
            for (name, wait, pause) in [("0 ms, every 5", 0u32, 5u64), ("0 ms, every 33", 0, 33), ("1 ms, every 5", 1, 5), ("20 ms, every 5", 20, 5), ("20 ms, every 33", 20, 33)] {
                let Ok(mut d) = Dup::new(200, 200, 300, 150) else { return println!("no quick copy") };
                let mut px = vec![0u8; 300 * 150 * 4];
                d.look().unwrap();
                for (n, c) in [0x112233u32, 0x445566, 0x778899].into_iter().enumerate() {
                    fill(c);
                    let t = std::time::Instant::now();
                    let mut log = String::new();
                    while t.elapsed().as_millis() < 400 {
                        if d.held {
                            let _ = d.dup.ReleaseFrame();
                            d.held = false;
                        }
                        let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
                        match d.dup.AcquireNextFrame(wait, &mut info, &mut res) {
                            Ok(()) => {
                                d.held = true;
                                let tex = res.and_then(|r: IDXGIResource| r.cast::<ID3D11Texture2D>().ok());
                                let has = tex.is_some();
                                if let Some(x) = tex {
                                    d.ctx.CopyResource(&d.last, &x);
                                }
                                d.read(200, 200, &mut px).unwrap();
                                log += &format!(" [{} ms present {} mouse {} frames {} meta {} tex {has} px {:02x}{:02x}{:02x}]", t.elapsed().as_millis(), info.LastPresentTime != 0, info.LastMouseUpdateTime != 0, info.AccumulatedFrames, info.TotalMetadataBufferSize, px[0], px[1], px[2]);
                            }
                            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
                            Err(e) => log += &format!(" [{:#x}]", e.code().0),
                        }
                        std::thread::sleep(std::time::Duration::from_millis(pause));
                    }
                    println!("CLOSER {name} #{n} {c:06x}:{log}");
                }
            }
            let _ = DestroyWindow(win);
        }
    }
}
