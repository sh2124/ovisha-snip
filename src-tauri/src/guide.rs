//! Guides: steps with a title, text and a picture.
use crate::store::{Guide, Step};
use crate::*;

fn guides_changed(app: &AppHandle) {
    let _ = app.emit("guides", ());
}

#[tauri::command(async)]
pub fn list_guides(a: State<App>) -> R<Vec<Guide>> {
    a.store.lock().unwrap().guides()
}

#[tauri::command(async)]
pub fn get_guide(id: i64, a: State<App>) -> R<Guide> {
    a.store.lock().unwrap().guide(id)
}

/// Makes a guide with these pictures as its steps, and opens it.
#[tauri::command(async)]
pub fn new_guide(app: AppHandle, items: Vec<i64>, a: State<App>) -> R<()> {
    let id = {
        let st = a.store.lock().unwrap();
        let id = st.add_guide()?;
        let steps = copies(&st, &items)?;
        st.save_guide(id, "", "", &steps)?;
        id
    };
    guides_changed(&app);
    open_tab(&app, "guide", id)
}

fn copies(st: &Store, items: &[i64]) -> R<Vec<Step>> {
    items.iter().map(|&i| Ok(Step { title: String::new(), text: String::new(), item: Some(st.copy_to_guide(i)?.id) })).collect()
}

#[tauri::command(async)]
pub fn add_steps(items: Vec<i64>, a: State<App>) -> R<Vec<Step>> {
    copies(&a.store.lock().unwrap(), &items)
}

#[tauri::command(async)]
pub fn save_guide(app: AppHandle, id: i64, title: String, intro: String, steps: Vec<Step>, a: State<App>) -> R<()> {
    a.store.lock().unwrap().save_guide(id, &title, &intro, &steps)?;
    guides_changed(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn remove_guide(app: AppHandle, id: i64, gone: bool, a: State<App>) -> R<()> {
    a.store.lock().unwrap().remove_guide(id, gone)?;
    guides_changed(&app);
    Ok(())
}

/// Body: the finished file. Header `x-name`: its name, percent-encoded.
#[tauri::command(async)]
pub fn export_guide(app: AppHandle, win: WebviewWindow, req: tauri::ipc::Request<'_>) -> R<bool> {
    let name = req.headers().get("x-name").and_then(|v| v.to_str().ok()).unwrap_or("Guide.pdf");
    let mut bytes = vec![];
    let mut c = name.bytes();
    while let Some(b) = c.next() {
        let hex = |c: &mut std::str::Bytes| c.next().and_then(|x| (x as char).to_digit(16)).unwrap_or(0) as u8;
        bytes.push(if b == b'%' { hex(&mut c) << 4 | hex(&mut c) } else { b });
    }
    // Characters that Windows does not allow in a name
    let name: String = String::from_utf8_lossy(&bytes).chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '-' } else { c }).collect();
    let tauri::ipc::InvokeBody::Raw(data) = req.body() else { return Err("The file did not arrive".into()) };
    let Some(to) = ask_where(&app, &win, &name)? else { return Ok(false) };
    std::fs::write(to, data).map_err(s)?;
    Ok(true)
}

#[tauri::command(async)]
pub fn copy_guide(app: AppHandle, html: String, text: String, a: State<App>) -> R<()> {
    a.put(Content::Html(html, text))?;
    a.current.store(0, SeqCst);
    changed(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn open_guide(app: AppHandle, id: i64) -> R<()> {
    open_tab(&app, "guide", id)
}

/// Words for a step: what to do with the thing that was clicked.
pub fn words(name: &str, what: platform::What, verb: &str) -> String {
    use platform::What::*;
    let name = name.lines().next().unwrap_or("").trim();
    if name.is_empty() {
        return format!("{verb} here");
    }
    let short: String = if name.chars().count() > 60 { name.chars().take(57).collect::<String>().trim_end().to_string() + "..." } else { name.into() };
    match what {
        _ if verb != "Click" => format!("{verb} “{short}”"),
        Choice => format!("Choose “{short}”"),
        Field => format!("Click the “{short}” field"),
        Tab => format!("Open the “{short}” tab"),
        Link => format!("Open “{short}”"),
        Button => format!("Click “{short}”"),
        // A large area has the name of a whole page. That would be misleading.
        Other => format!("{verb} here"),
    }
}

/// A picture of the click with a ring on it. The ring can be moved or removed in mark up.
pub fn step_from(app: &AppHandle, c: &platform::Click) -> R<Step> {
    let u = (c.img.width().max(c.img.height()) as f32 / 890.0).clamp(0.8, 4.0);
    let mut view = c.img.clone();
    spot(&mut view, c.x as f32, c.y as f32, u);
    let shapes = json!({ "shapes": [{ "id": 1, "tool": "spot", "style": "line", "color": "#FF6A13", "w": 4.0 * u, "u": u, "text": "", "pts": [{ "x": c.x, "y": c.y }] }], "crop": null }).to_string();
    let a = app.state::<App>();
    let limit = a.settings().limit;
    let id = Store::add_picture(&a.store, "step", &c.img, limit)?;
    a.store.lock().unwrap().save_markup(id, &shapes, &view)?;
    Ok(Step { title: words(&c.name, c.what, if c.right { "Right-click" } else { "Click" }), text: String::new(), item: Some(id) })
}

/// The same ring as `spot` in `draw.ts`.
fn spot(img: &mut RgbaImage, cx: f32, cy: f32, u: f32) {
    let (r, w) = (22.0 * u, 4.0 * u);
    let reach = (r + w) as i32 + 1;
    for y in (cy as i32 - reach).max(0)..(cy as i32 + reach).min(img.height() as i32) {
        for x in (cx as i32 - reach).max(0)..(cx as i32 + reach).min(img.width() as i32) {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let line = (w / 2.0 + 0.5 - (d - r).abs()).clamp(0.0, 1.0);
            let fill = if d < r { 0.16 } else { 0.0 };
            let a = line.max(fill);
            let p = img.get_pixel_mut(x as u32, y as u32);
            for (v, o) in p.0.iter_mut().zip([255.0, 106.0, 19.0]) {
                *v = (*v as f32 * (1.0 - a) + o * a).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use platform::What::*;

    #[test]
    fn words_of_a_step() {
        assert_eq!(words("Export", Button, "Click"), "Click “Export”");
        assert_eq!(words("Save as...", Choice, "Click"), "Choose “Save as...”");
        assert_eq!(words("नाव", Field, "Click"), "Click the “नाव” field");
        assert_eq!(words("Report.docx", Choice, "Double-click"), "Double-click “Report.docx”");
        assert_eq!(words("Inbox - Mail", Other, "Click"), "Click here");
        assert_eq!(words("  ", Button, "Right-click"), "Right-click here");
        assert!(words(&"a".repeat(200), Button, "Click").chars().count() < 70);
    }

    #[test]
    fn the_picture_shows_the_program_behind_a_menu() {
        let screen = [0, 0, 1920, 1080];
        assert_eq!(platform::picture_area([100, 100, 900, 700], None, screen), [100, 100, 900, 700]);
        assert_eq!(platform::picture_area([850, 130, 1100, 400], Some([100, 100, 900, 700]), screen), [100, 100, 1100, 700]);
        assert_eq!(platform::picture_area([-8, -8, 1928, 1040], None, screen), [0, 0, 1920, 1040]);
        // The taskbar alone is only a strip.
        assert_eq!(platform::picture_area([0, 1040, 1920, 1080], None, screen), screen);
    }

    #[test]
    fn the_ring_stays_inside_the_picture() {
        let mut i = RgbaImage::from_pixel(100, 80, image::Rgba([255; 4]));
        spot(&mut i, 2.0, 78.0, 1.0);
        assert_eq!(i.get_pixel(24, 78).0, [255, 106, 19, 255]);
        assert_eq!(i.get_pixel(60, 20).0, [255; 4]);
    }
}
