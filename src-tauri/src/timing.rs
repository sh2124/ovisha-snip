//! How long slow work takes, written to `timing.log` next to the history, so that slow steps show up in tests
//! and in reports from users instead of being guessed.
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn start(dir: PathBuf) {
    let path = dir.join("timing.log");
    // Keeps the file small: it starts again once it is larger than 256 KB.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::remove_file(&path);
    }
    *FILE.lock().unwrap() = Some(path);
}

/// `what` took `took`. `detail` says how much work it was, such as the number of frames.
pub fn note(what: &str, took: Duration, detail: &str) {
    let line = format!("{} {what}: {:.1} ms {detail}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), took.as_secs_f64() * 1000.0);
    eprint!("{line}");
    if let Some(p) = FILE.lock().unwrap().as_ref() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}
