//! Looks for a new version on GitHub, downloads it in the background, and installs it when asked.
//! Only files signed with our own key are accepted; the key is in `tauri.conf.json`.
use crate::*;
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Clone, Serialize, Default)]
pub struct Status {
    /// `` (nothing known), `checking`, `latest`, `ready` or `failed`
    stage: &'static str,
    version: String,
    current: String,
}

#[derive(Default)]
pub struct Updates {
    status: Mutex<Status>,
    ready: Mutex<Option<(Update, Vec<u8>)>>,
    /// Started by Windows and nobody has opened the app yet
    quiet: AtomicBool,
}

fn set(app: &AppHandle, stage: &'static str, version: &str) {
    *app.state::<Updates>().status.lock().unwrap() = Status { stage, version: version.into(), current: String::new() };
    let _ = app.emit("update", ());
}

/// Looks shortly after the start and then every six hours.
pub fn watch(app: &AppHandle, hidden: bool) {
    app.state::<Updates>().quiet.store(hidden, SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(if cfg!(debug_assertions) { 5 } else { 25 }));
        loop {
            if app.state::<App>().settings().auto_update {
                tauri::async_runtime::block_on(look(&app, false));
            }
            app.state::<Updates>().quiet.store(false, SeqCst);
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

async fn look(app: &AppHandle, asked: bool) {
    let u = app.state::<Updates>();
    {
        let mut st = u.status.lock().unwrap();
        if st.stage == "checking" || st.stage == "ready" {
            return;
        }
        st.stage = "checking";
    }
    let _ = app.emit("update", ());
    match find(app).await {
        Ok(None) => set(app, "latest", ""),
        Ok(Some((up, data))) => {
            let version = up.version.clone();
            *u.ready.lock().unwrap() = Some((up, data));
            set(app, "ready", &version);
            // A package of Linux needs the password of the computer, so it waits until someone asks.
            let silent = !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some();
            if silent && u.quiet.load(SeqCst) && idle(app) {
                // Nobody is using it: it can be replaced without anyone noticing.
                let _ = install(app);
            } else if !asked {
                toast(app, Toast { title: format!("Version {version} is ready."), body: "It takes a few seconds.".into(), button: "Restart".into(), ..Default::default() }, 12);
            }
        }
        // Without internet there is nothing to say, unless someone asked.
        Err(e) => {
            eprintln!("update: {e}");
            set(app, if asked { "failed" } else { "" }, "")
        }
    }
}

async fn find(app: &AppHandle) -> R<Option<(Update, Vec<u8>)>> {
    let b = app.updater_builder().timeout(Duration::from_secs(300));
    #[cfg(debug_assertions)]
    let b = match std::env::var("SNIP_UPDATES") {
        Ok(url) => b.endpoints(vec![url.parse().map_err(s)?]).map_err(s)?,
        Err(_) => b,
    };
    let Some(up) = b.build().map_err(s)?.check().await.map_err(s)? else { return Ok(None) };
    let data = up.download(|_, _| {}, || {}).await.map_err(s)?;
    Ok(Some((up, data)))
}

fn idle(app: &AppHandle) -> bool {
    let a = app.state::<App>();
    let free = a.rec.lock().unwrap().is_none() && a.session.lock().unwrap().is_none();
    free && app.get_webview_window("main").is_none() && !app.get_webview_window("panel").is_some_and(|w| w.is_visible().unwrap_or(false))
}

/// Closes the app, installs, and opens the app again.
fn install(app: &AppHandle) -> R<()> {
    if app.state::<App>().rec.lock().unwrap().is_some() {
        return Err("Stop the recording first".into());
    }
    let Some((up, data)) = app.state::<Updates>().ready.lock().unwrap().take() else { return Err("There is no update to install".into()) };
    rec::save_open_work(app);
    let r = up.install(&data).map_err(s);
    // On Windows the installer has closed the app by now. Elsewhere the new files are in place, and it starts again itself.
    #[cfg(not(windows))]
    if r.is_ok() {
        app.restart();
    }
    // Still here: it did not start.
    set(app, "failed", "");
    r
}

#[tauri::command(async)]
pub fn update_state(app: AppHandle, u: State<Updates>) -> Status {
    Status { current: app.package_info().version.to_string(), ..u.status.lock().unwrap().clone() }
}

#[tauri::command]
pub async fn check_update(app: AppHandle) {
    look(&app, true).await;
}

#[tauri::command(async)]
pub fn install_update(app: AppHandle) -> R<()> {
    hide(&app, "toast");
    install(&app)
}
