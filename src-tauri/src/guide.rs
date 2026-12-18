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
