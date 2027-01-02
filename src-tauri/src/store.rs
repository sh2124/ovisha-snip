//! History and settings: one SQLite file, plus one PNG per picture.
use image::RgbaImage;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Everything a shortcut can do, with its first shortcut. An empty one means no shortcut.
pub const ACTIONS: [(&str, &str); 15] = [
    ("area", "Alt+Shift+S"),
    ("window", "Alt+Shift+2"),
    ("full", "Alt+Shift+3"),
    ("free", "Alt+Shift+4"),
    ("repeat", "Alt+Shift+5"),
    ("record", "Alt+Shift+1"),
    ("steps", "Alt+Shift+G"),
    ("scroll", "Alt+Shift+7"),
    ("pin", "Alt+Shift+P"),
    ("text", "Alt+Shift+T"),
    ("color", "Alt+Shift+6"),
    ("panel", "Alt+Shift+V"),
    ("replies", "Alt+Shift+R"),
    ("float", "Alt+Shift+0"),
    ("home", ""),
];

/// Programs as each system names them. What is copied in these is never kept.
#[cfg(windows)]
const PASSWORD_APPS: [&str; 4] = ["1password.exe", "bitwarden.exe", "keepass.exe", "keepassxc.exe"];
#[cfg(target_os = "macos")]
const PASSWORD_APPS: [&str; 4] = ["1Password", "Bitwarden", "KeePassXC", "Passwords"];
#[cfg(target_os = "linux")]
const PASSWORD_APPS: [&str; 4] = ["1password", "bitwarden", "keepassxc", "secrets"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub save_snips: bool,
    pub save_text: bool,
    pub save_images: bool,
    pub save_file: bool,
    /// Captures fly into the floating button
    pub animate: bool,
    pub auto_update: bool,
    /// `system`, `light` or `dark`
    pub theme: String,
    /// Languages to look for in pictures, as short codes
    pub languages: Vec<String>,
    pub start_with_windows: bool,
    pub limit: u32,
    pub blocked: Vec<String>,
    pub keys: BTreeMap<String, String>,
    /// The small button that floats above other programs
    pub float_on: bool,
    pub float_buttons: Vec<String>,
    pub float_vertical: bool,
    pub float_fade: bool,
    pub rec_mic: bool,
    pub rec_system: bool,
    pub rec_pointer: bool,
    pub rec_clicks: bool,
    /// Moves in on clicks
    pub rec_zoom: bool,
    /// Shows shortcuts that are pressed
    pub rec_keys: bool,
    pub rec_cam: bool,
    /// Number of the camera from the web view, `phone`, or empty for the first one
    pub cam: String,
    /// 0 small, 1 medium, 2 large
    pub cam_size: u8,
    /// Seconds to count down before a recording starts
    pub rec_wait: u8,
    /// Shows a teleprompter while recording. It is never in the video.
    pub rec_script: bool,
    /// Looks for text in new pictures, so that search finds it
    pub read_pictures: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            save_snips: true,
            save_text: true,
            save_images: true,
            save_file: false,
            animate: true,
            auto_update: true,
            theme: "system".into(),
            languages: ["eng", "hin", "mar"].map(String::from).to_vec(),
            start_with_windows: true,
            limit: 50,
            blocked: PASSWORD_APPS.map(String::from).to_vec(),
            keys: ACTIONS.iter().map(|(a, k)| (a.to_string(), k.to_string())).collect(),
            float_on: true,
            float_buttons: ["record", "window", "text", "panel"].map(String::from).to_vec(),
            float_vertical: false,
            float_fade: true,
            rec_mic: false,
            rec_system: true,
            rec_pointer: true,
            rec_clicks: true,
            rec_zoom: false,
            rec_keys: false,
            rec_cam: false,
            cam: String::new(),
            cam_size: 1,
            rec_wait: 3,
            rec_script: false,
            read_pictures: true,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub id: i64,
    /// `snip`, `image` (copied in another app), `video`, `text`, `color`, or `step` (a picture in a guide, not in the history)
    pub kind: String,
    pub text: Option<String>,
    pub w: u32,
    pub h: u32,
    /// Length of a video, in thousandths of a second
    pub ms: i64,
    pub created: i64,
    pub pinned: bool,
    pub marked: bool,
    /// Changes when the picture changes, so the screen never shows an old one.
    pub rev: i64,
    /// Text that was read in a picture
    pub found: Option<String>,
    /// 0 when it is in no folder
    pub folder: i64,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Folder {
    pub id: i64,
    pub name: String,
}

/// Tags are kept one per line. 0.8 may also have written them with commas, or as a JSON list.
pub fn read_tags(t: &str) -> Vec<String> {
    let t = t.trim();
    let list: Vec<String> = if t.starts_with('[') {
        serde_json::from_str(t).unwrap_or_default()
    } else if t.contains('\n') {
        t.lines().map(String::from).collect()
    } else {
        t.split(',').map(String::from).collect()
    };
    let mut out: Vec<String> = Vec::new();
    for x in list.into_iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&x)) {
            out.push(x);
        }
    }
    out
}
fn write_tags(t: &[String]) -> String {
    t.join("\n")
}

/// Things in a live folder or with a tag are never removed by the item limit or by Clear.
const KEPT: &str = "(tags<>'' OR folder IN (SELECT id FROM folders WHERE deleted=0))";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Step {
    pub title: String,
    pub text: String,
    pub item: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Guide {
    pub id: i64,
    pub title: String,
    pub intro: String,
    pub steps: Vec<Step>,
    pub changed: i64,
    pub folder: i64,
    pub tags: Vec<String>,
}

impl Guide {
    fn row(r: &rusqlite::Row) -> rusqlite::Result<Self> {
        let steps: String = r.get(3)?;
        let tags: String = r.get(6)?;
        Ok(Self { id: r.get(0)?, title: r.get(1)?, intro: r.get(2)?, steps: serde_json::from_str(&steps).unwrap_or_default(), changed: r.get(4)?, folder: r.get(5)?, tags: read_tags(&tags) })
    }
}

pub struct Store {
    db: Connection,
    dir: PathBuf,
}

type R<T> = Result<T, String>;
fn s<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

impl Store {
    pub fn open(dir: &Path) -> R<Self> {
        let pics = dir.join("captures");
        std::fs::create_dir_all(&pics).map_err(s)?;
        let db = Connection::open(dir.join("history.db")).map_err(s)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS items(
               id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, text TEXT, w INTEGER NOT NULL DEFAULT 0, h INTEGER NOT NULL DEFAULT 0,
               created INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, shapes TEXT, marked INTEGER NOT NULL DEFAULT 0, rev INTEGER NOT NULL DEFAULT 0, deleted INTEGER NOT NULL DEFAULT 0);
             CREATE INDEX IF NOT EXISTS items_created ON items(deleted, created);
             CREATE TABLE IF NOT EXISTS guides(id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, intro TEXT NOT NULL DEFAULT '', steps TEXT NOT NULL DEFAULT '[]', changed INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS settings(k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS folders(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0);",
        )
        .map_err(s)?;
        // Added in version 0.3
        let _ = db.execute("ALTER TABLE items ADD COLUMN ms INTEGER NOT NULL DEFAULT 0", []);
        // Added in version 0.7. NULL means that nobody looked yet.
        let _ = db.execute("ALTER TABLE items ADD COLUMN found TEXT", []);
        // Added in version 0.8
        for t in ["items", "guides"] {
            let _ = db.execute(&format!("ALTER TABLE {t} ADD COLUMN folder INTEGER NOT NULL DEFAULT 0"), []);
            let _ = db.execute(&format!("ALTER TABLE {t} ADD COLUMN tags TEXT NOT NULL DEFAULT ''"), []);
        }
        db.execute("DELETE FROM folders WHERE deleted=1", []).map_err(s)?;
        let st = Self { db, dir: pics };
        st.drop_where("deleted>0")?; // also recordings that were never finished
        st.tidy_guides()?;
        Ok(st)
    }

    pub fn settings(&self) -> Settings {
        self.db
            .query_row("SELECT v FROM settings WHERE k='all'", [], |r| r.get::<_, String>(0))
            .ok()
            .and_then(|v| read_settings(&v))
            .unwrap_or_default()
    }

    /// Small things to remember that are not a choice in Settings, like where the floating button is.
    pub fn note(&self, k: &str) -> Option<String> {
        self.db.query_row("SELECT v FROM settings WHERE k=?1", [k], |r| r.get(0)).ok()
    }

    pub fn set_note(&self, k: &str, v: &str) -> R<()> {
        self.db.execute("INSERT OR REPLACE INTO settings VALUES(?1, ?2)", [k, v]).map_err(s).map(|_| ())
    }

    pub fn set_settings(&self, v: &Settings) -> R<()> {
        self.db.execute("INSERT OR REPLACE INTO settings VALUES('all', ?1)", [serde_json::to_string(v).map_err(s)?]).map_err(s)?;
        self.prune(v.limit)
    }

    /// `orig` is the untouched capture, `view` has the mark-up drawn in, `thumb` is the small one.
    pub fn file(&self, id: i64, what: &str) -> PathBuf {
        self.dir.join(format!("{id}.{what}.{}", if what == "video" { "mp4" } else { "png" }))
    }

    pub fn list(&self) -> R<Vec<Item>> {
        let mut q = self.db.prepare("SELECT id,kind,text,w,h,created,pinned,marked,rev,ms,found,folder,tags FROM items WHERE deleted=0 AND kind<>'step' ORDER BY created DESC, id DESC").map_err(s)?;
        let rows = q.query_map([], Self::row).map_err(s)?;
        rows.collect::<Result<_, _>>().map_err(s)
    }

    pub fn get(&self, id: i64) -> R<Item> {
        self.db.query_row("SELECT id,kind,text,w,h,created,pinned,marked,rev,ms,found,folder,tags FROM items WHERE id=?1", [id], Self::row).map_err(|_| "That item is no longer in the history".into())
    }

    fn row(r: &rusqlite::Row) -> rusqlite::Result<Item> {
        Ok(Item { id: r.get(0)?, kind: r.get(1)?, text: r.get(2)?, w: r.get(3)?, h: r.get(4)?, created: r.get(5)?, pinned: r.get(6)?, marked: r.get(7)?, rev: r.get(8)?, ms: r.get(9)?, found: r.get(10)?, folder: r.get(11)?, tags: read_tags(&r.get::<_, String>(12)?) })
    }

    /// Never gives the same time twice, so the newest item is always first, even within one millisecond.
    fn now() -> i64 {
        use std::sync::atomic::{AtomicI64, Ordering};
        static LAST: AtomicI64 = AtomicI64::new(0);
        let t = chrono::Utc::now().timestamp_millis();
        let mut last = LAST.load(Ordering::Relaxed);
        loop {
            let next = t.max(last + 1);
            match LAST.compare_exchange_weak(last, next, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => return next,
                Err(v) => last = v,
            }
        }
    }

    /// Copying the same text twice moves it to the top instead of adding it again.
    pub fn add_text(&self, kind: &str, text: &str, limit: u32) -> R<i64> {
        let old: Option<i64> = self.db.query_row("SELECT id FROM items WHERE deleted=0 AND kind=?1 AND text=?2", [kind, text], |r| r.get(0)).optional().map_err(s)?;
        if let Some(id) = old {
            self.db.execute("UPDATE items SET created=?2 WHERE id=?1", params![id, Self::now()]).map_err(s)?;
            return Ok(id);
        }
        self.db.execute("INSERT INTO items(kind,text,created) VALUES(?1,?2,?3)", params![kind, text, Self::now()]).map_err(s)?;
        let id = self.db.last_insert_rowid();
        self.prune(limit)?;
        Ok(id)
    }

    /// For a store that other threads also use. It is free while the files are written, which takes most of the time.
    pub fn add_picture(shared: &Mutex<Self>, kind: &str, img: &RgbaImage, limit: u32) -> R<i64> {
        let (id, orig, small) = {
            let st = shared.lock().unwrap();
            // 2, as for a video that is not finished: Undo and a removal leave it alone.
            st.db.execute("INSERT INTO items(kind,w,h,created,deleted) VALUES(?1,?2,?3,?4,2)", params![kind, img.width(), img.height(), Self::now()]).map_err(s)?;
            let id = st.db.last_insert_rowid();
            (id, st.file(id, "orig"), st.file(id, "thumb"))
        };
        let saved = std::thread::scope(|t| {
            let small = t.spawn(|| save_thumb(img, &small));
            let orig = img.save(orig).map_err(s);
            orig.and(small.join().unwrap_or_else(|_| Err("The small picture could not be made".into())))
        });
        let st = shared.lock().unwrap();
        if let Err(e) = saved {
            let _ = st.drop_where(&format!("id={id}"));
            return Err(e);
        }
        // Shown only once its files are complete.
        st.db.execute("UPDATE items SET deleted=0 WHERE id=?1", [id]).map_err(s)?;
        st.prune(limit)?;
        Ok(id)
    }

    /// Reserves a number and a file for a video. It shows up after `add_video`.
    pub fn new_video(&self) -> R<(i64, PathBuf)> {
        self.db.execute("INSERT INTO items(kind,created,deleted) VALUES('video',?1,2)", [Self::now()]).map_err(s)?;
        let id = self.db.last_insert_rowid();
        Ok((id, self.file(id, "video")))
    }

    pub fn add_video(&self, id: i64, first: &RgbaImage, ms: i64, limit: u32) -> R<()> {
        self.thumb(id, first)?;
        self.db.execute("UPDATE items SET deleted=0, w=?2, h=?3, ms=?4, created=?5, rev=rev+1 WHERE id=?1", params![id, first.width(), first.height(), ms, Self::now()]).map_err(s)?;
        self.prune(limit)
    }

    /// Copies a picture with its mark-up, so that a guide keeps it when the history lets it go.
    pub fn copy_to_guide(&self, id: i64) -> R<Item> {
        let it = self.get(id)?;
        if !["snip", "image", "step"].contains(&it.kind.as_str()) {
            return Err("Only pictures can be a step".into());
        }
        self.db.execute("INSERT INTO items(kind,w,h,created,shapes,marked) SELECT 'step',w,h,?2,shapes,marked FROM items WHERE id=?1", params![id, Self::now()]).map_err(s)?;
        let new = self.db.last_insert_rowid();
        for what in ["orig", "view", "thumb"] {
            if self.file(id, what).exists() {
                std::fs::copy(self.file(id, what), self.file(new, what)).map_err(s)?;
            }
        }
        self.get(new)
    }

    pub fn guides(&self) -> R<Vec<Guide>> {
        let mut q = self.db.prepare("SELECT id,title,intro,steps,changed,folder,tags FROM guides WHERE deleted=0 ORDER BY changed DESC").map_err(s)?;
        let rows = q.query_map([], Guide::row).map_err(s)?;
        rows.collect::<Result<_, _>>().map_err(s)
    }

    pub fn guide(&self, id: i64) -> R<Guide> {
        self.db.query_row("SELECT id,title,intro,steps,changed,folder,tags FROM guides WHERE id=?1 AND deleted=0", [id], Guide::row).map_err(|_| "That guide was removed".into())
    }

    pub fn add_guide(&self) -> R<i64> {
        self.db.execute("INSERT INTO guides(title,changed) VALUES('',?1)", [Self::now()]).map_err(s)?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn save_guide(&self, id: i64, title: &str, intro: &str, steps: &[Step]) -> R<()> {
        self.db.execute("UPDATE guides SET title=?2, intro=?3, steps=?4, changed=?5 WHERE id=?1", params![id, title, intro, serde_json::to_string(steps).map_err(s)?, Self::now()]).map_err(s).map(|_| ())
    }

    pub fn remove_guide(&self, id: i64, gone: bool) -> R<()> {
        self.db.execute("UPDATE guides SET deleted=?2 WHERE id=?1", params![id, gone]).map_err(s).map(|_| ())
    }

    /// Removes deleted guides, and pictures that no guide uses any more.
    fn tidy_guides(&self) -> R<()> {
        self.db.execute("DELETE FROM guides WHERE deleted=1", []).map_err(s)?;
        let used: Vec<String> = self.guides()?.iter().flat_map(|g| g.steps.iter().filter_map(|x| x.item).map(|i| i.to_string())).collect();
        self.drop_where(&format!("kind='step' AND id NOT IN ({})", used.join(",")))
    }

    /// Bytes used by pictures and videos.
    pub fn size(&self) -> u64 {
        std::fs::read_dir(&self.dir).map_or(0, |d| d.flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum())
    }

    fn thumb(&self, id: i64, img: &RgbaImage) -> R<()> {
        save_thumb(img, &self.file(id, "thumb"))
    }

    /// The picture to copy or show: with mark-up when there is any.
    pub fn picture(&self, id: i64) -> R<RgbaImage> {
        let what = if self.get(id)?.marked { "view" } else { "orig" };
        Ok(image::open(self.file(id, what)).map_err(|_| "The picture file is missing".to_string())?.to_rgba8())
    }

    pub fn shapes(&self, id: i64) -> R<Option<String>> {
        self.db.query_row("SELECT shapes FROM items WHERE id=?1", [id], |r| r.get(0)).map_err(s)
    }

    /// Saves the editable shapes and the finished picture. The untouched capture is kept.
    pub fn save_markup(&self, id: i64, shapes: &str, view: &RgbaImage) -> R<()> {
        self.get(id)?;
        view.save(self.file(id, "view")).map_err(s)?;
        self.thumb(id, view)?;
        self.db.execute("UPDATE items SET shapes=?2, marked=1, found=NULL, rev=rev+1, w=?3, h=?4 WHERE id=?1", params![id, shapes, view.width(), view.height()]).map_err(s)?;
        Ok(())
    }

    /// The newest picture whose text nobody looked for yet
    pub fn unread(&self) -> Option<i64> {
        self.db.query_row("SELECT id FROM items WHERE deleted=0 AND found IS NULL AND kind IN ('snip','image') ORDER BY created DESC, id DESC LIMIT 1", [], |r| r.get(0)).ok()
    }

    pub fn set_found(&self, id: i64, text: &str) -> R<()> {
        self.db.execute("UPDATE items SET found=?2 WHERE id=?1", params![id, text]).map_err(s).map(|_| ())
    }

    pub fn pin(&self, id: i64, on: bool) -> R<()> {
        self.db.execute("UPDATE items SET pinned=?2 WHERE id=?1", params![id, on]).map_err(s).map(|_| ())
    }

    pub fn touch(&self, id: i64) -> R<()> {
        self.db.execute("UPDATE items SET created=?2 WHERE id=?1", params![id, Self::now()]).map_err(s).map(|_| ())
    }

    /// Hidden now, gone for good at the next removal or when the app starts again. That gap is what Undo uses.
    pub fn remove(&self, ids: &[i64]) -> R<()> {
        self.purge()?;
        for id in ids {
            self.db.execute("UPDATE items SET deleted=1 WHERE id=?1", [id]).map_err(s)?;
        }
        Ok(())
    }

    pub fn clear(&self) -> R<usize> {
        self.purge()?;
        self.db.execute(&format!("UPDATE items SET deleted=1 WHERE pinned=0 AND deleted=0 AND kind<>'step' AND NOT {KEPT}"), []).map_err(s)
    }

    pub fn undo(&self) -> R<()> {
        self.db.execute("UPDATE items SET deleted=0 WHERE deleted=1", []).map_err(s).map(|_| ())
    }

    fn purge(&self) -> R<()> {
        self.drop_where("deleted=1")
    }

    fn prune(&self, limit: u32) -> R<()> {
        self.drop_where(&format!("deleted=0 AND pinned=0 AND kind<>'step' AND NOT {KEPT} AND id NOT IN (SELECT id FROM items WHERE deleted=0 AND pinned=0 AND kind<>'step' AND NOT {KEPT} ORDER BY created DESC, id DESC LIMIT {limit})"))
    }

    pub fn folders(&self) -> R<Vec<Folder>> {
        let mut q = self.db.prepare("SELECT id,name FROM folders WHERE deleted=0 ORDER BY name COLLATE NOCASE").map_err(s)?;
        let rows = q.query_map([], |r| Ok(Folder { id: r.get(0)?, name: r.get(1)? })).map_err(s)?;
        rows.collect::<Result<_, _>>().map_err(s)
    }

    /// `add`, `rename`, `remove` or `restore` a folder. Removing keeps its items: they go back to the history.
    pub fn folder(&self, what: &str, id: i64, name: &str) -> R<i64> {
        let name = name.trim();
        if matches!(what, "add" | "rename") {
            if name.is_empty() {
                return Err("Type a name for the folder".into());
            }
            let same: Option<i64> = self.db.query_row("SELECT id FROM folders WHERE deleted=0 AND name=?1 COLLATE NOCASE AND id<>?2", params![name, id], |r| r.get(0)).optional().map_err(s)?;
            if same.is_some() {
                return Err("Another folder has this name".into());
            }
        }
        match what {
            "add" => {
                self.db.execute("DELETE FROM folders WHERE deleted=1", []).map_err(s)?;
                self.db.execute("INSERT INTO folders(name) VALUES(?1)", [name]).map_err(s)?;
                Ok(self.db.last_insert_rowid())
            }
            "rename" => self.db.execute("UPDATE folders SET name=?2 WHERE id=?1", params![id, name]).map(|_| id).map_err(s),
            "remove" | "restore" => self.db.execute("UPDATE folders SET deleted=?2 WHERE id=?1", params![id, what == "remove"]).map(|_| id).map_err(s),
            _ => Err(format!("Unknown folder action {what}")),
        }
    }

    /// Puts items and guides in a folder (0 takes them out), or adds or removes a tag.
    pub fn sort(&self, items: &[i64], guides: &[i64], folder: Option<i64>, tag: Option<&str>, on: bool) -> R<()> {
        let tx = self.db.unchecked_transaction().map_err(s)?;
        for (table, ids) in [("items", items), ("guides", guides)] {
            for &id in ids {
                if let Some(f) = folder {
                    tx.execute(&format!("UPDATE {table} SET folder=?2 WHERE id=?1"), params![id, f]).map_err(s)?;
                }
                if let Some(t) = tag.map(str::trim).filter(|t| !t.is_empty()) {
                    let old: String = tx.query_row(&format!("SELECT tags FROM {table} WHERE id=?1"), [id], |r| r.get(0)).map_err(s)?;
                    let mut list: Vec<String> = read_tags(&old).into_iter().filter(|x| !x.eq_ignore_ascii_case(t)).collect();
                    if on {
                        list.push(t.to_string());
                    }
                    tx.execute(&format!("UPDATE {table} SET tags=?2 WHERE id=?1"), params![id, write_tags(&list)]).map_err(s)?;
                }
            }
        }
        tx.commit().map_err(s)
    }

    /// A new item made from another one, such as an edited video, goes in the same folder with the same tags.
    pub fn same_place(&self, from: i64, to: i64) -> R<()> {
        self.db.execute("UPDATE items SET folder=(SELECT folder FROM items WHERE id=?1), tags=(SELECT tags FROM items WHERE id=?1) WHERE id=?2", [from, to]).map(|_| ()).map_err(s)
    }

    pub fn edit_text(&self, id: i64, text: &str) -> R<()> {
        if text.trim().is_empty() {
            return Err("Type some text, or remove the item".into());
        }
        self.db.execute("UPDATE items SET text=?2, rev=rev+1 WHERE id=?1 AND kind='text'", params![id, text]).map(|_| ()).map_err(s)
    }

    fn drop_where(&self, cond: &str) -> R<()> {
        let mut q = self.db.prepare(&format!("SELECT id FROM items WHERE {cond}")).map_err(s)?;
        let ids: Vec<i64> = q.query_map([], |r| r.get(0)).map_err(s)?.collect::<Result<_, _>>().map_err(s)?;
        for id in ids {
            for what in ["orig", "view", "thumb", "video"] {
                let _ = std::fs::remove_file(self.file(id, what));
            }
            self.db.execute("DELETE FROM items WHERE id=?1", [id]).map_err(s)?;
        }
        Ok(())
    }
}

fn save_thumb(img: &RgbaImage, to: &Path) -> R<()> {
    let k = (704.0 / img.width() as f32).min(280.0 / img.height() as f32).min(1.0);
    let (w, h) = (((img.width() as f32 * k) as u32).max(1), ((img.height() as f32 * k) as u32).max(1));
    image::imageops::thumbnail(img, w, h).save(to).map_err(s)
}

/// Reads saved settings. Version 0.1 had three separate shortcuts, and later versions may add actions.
fn read_settings(json: &str) -> Option<Settings> {
    let old: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut v: Settings = serde_json::from_str(json).ok()?;
    if old.get("keys").is_none() {
        for (from, to) in [("keySnip", "area"), ("keyText", "text"), ("keyPanel", "panel")] {
            if let Some(k) = old[from].as_str() {
                v.keys.remove(to);
                for other in v.keys.values_mut().filter(|o| *o == k) {
                    other.clear();
                }
                v.keys.insert(to.into(), k.into());
            }
        }
    }
    // Recording came in 0.3.
    if !v.keys.contains_key("record") && !v.float_buttons.iter().any(|b| b == "record") {
        v.float_buttons.push("record".into());
    }
    for (a, k) in ACTIONS {
        if !v.keys.contains_key(a) {
            let free = !v.keys.values().any(|x| x == k);
            v.keys.insert(a.into(), if free { k.into() } else { String::new() });
        }
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn open() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        (d, s)
    }

    fn with_picture(s: Store, img: &RgbaImage) -> (Store, i64) {
        let s = Mutex::new(s);
        let id = Store::add_picture(&s, "snip", img, 50).unwrap();
        (s.into_inner().unwrap(), id)
    }

    /// The history stays usable while a picture is written, and what others do then does not touch the picture.
    #[test]
    fn saving_a_picture_does_not_block_the_history() {
        let (_d, s) = open();
        let s = Mutex::new(s);
        let img = RgbaImage::from_fn(2400, 1600, |x, y| image::Rgba([x as u8, (x * y) as u8, y as u8, 255]));
        let mut between = 0;
        let id = std::thread::scope(|t| {
            let saving = t.spawn(|| Store::add_picture(&s, "snip", &img, 2000).unwrap());
            while !saving.is_finished() {
                let st = s.lock().unwrap();
                let gone = st.add_text("text", &between.to_string(), 2000).unwrap();
                st.remove(&[gone]).unwrap();
                st.undo().unwrap();
                assert!(st.list().unwrap().iter().all(|i| i.kind == "text" || st.file(i.id, "thumb").exists()));
                drop(st);
                between += 1;
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            saving.join().unwrap()
        });
        assert!(between > 1);
        let st = s.lock().unwrap();
        assert_eq!(st.picture(id).unwrap(), img);
        assert!(st.list().unwrap().iter().any(|i| i.id == id));
    }

    #[test]
    fn a_picture_that_cannot_be_saved_leaves_nothing() {
        let (d, s) = open();
        std::fs::remove_dir_all(d.path().join("captures")).unwrap();
        let s = Mutex::new(s);
        assert!(Store::add_picture(&s, "snip", &RgbaImage::new(9, 9), 50).is_err());
        let st = s.lock().unwrap();
        st.undo().unwrap();
        assert!(st.list().unwrap().is_empty());
    }

    #[test]
    fn same_text_moves_to_top() {
        let (_d, s) = open();
        let a = s.add_text("text", "one", 50).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        s.add_text("text", "दोन", 50).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        assert_eq!(s.add_text("text", "one", 50).unwrap(), a);
        let l = s.list().unwrap();
        assert_eq!((l.len(), l[0].id), (2, a));
    }

    #[test]
    fn limit_keeps_pinned_and_deletes_files() {
        let (_d, s) = open();
        let img = RgbaImage::from_pixel(30, 20, image::Rgba([9, 8, 7, 255]));
        let s = Mutex::new(s);
        let first = Store::add_picture(&s, "snip", &img, 2).unwrap();
        s.lock().unwrap().pin(first, true).unwrap();
        let second = Store::add_picture(&s, "snip", &img, 2).unwrap();
        let s = s.into_inner().unwrap();
        for i in 0..3 {
            s.add_text("text", &i.to_string(), 2).unwrap();
        }
        let l = s.list().unwrap();
        assert_eq!(l.len(), 3);
        assert!(l.iter().any(|i| i.id == first));
        assert!(s.file(first, "orig").exists() && !s.file(second, "orig").exists() && !s.file(second, "thumb").exists());
    }

    #[test]
    fn undo_brings_back_only_the_last_removal() {
        let (_d, s) = open();
        let a = s.add_text("text", "a", 50).unwrap();
        let b = s.add_text("text", "b", 50).unwrap();
        s.remove(&[a]).unwrap();
        s.remove(&[b]).unwrap();
        s.undo().unwrap();
        let l = s.list().unwrap();
        assert_eq!((l.len(), l[0].id), (1, b));
        s.pin(b, true).unwrap();
        s.add_text("text", "c", 50).unwrap();
        assert_eq!(s.clear().unwrap(), 1);
        assert_eq!(s.list().unwrap().len(), 1);
    }

    #[test]
    fn markup_keeps_the_original() {
        let (_d, s) = open();
        let img = RgbaImage::from_pixel(30, 20, image::Rgba([9, 8, 7, 255]));
        let (s, id) = with_picture(s, &img);
        let view = RgbaImage::from_pixel(10, 10, image::Rgba([200, 0, 0, 255]));
        s.save_markup(id, "{}", &view).unwrap();
        assert_eq!(s.picture(id).unwrap(), view);
        assert_eq!(image::open(s.file(id, "orig")).unwrap().to_rgba8(), img);
        assert_eq!((s.get(id).unwrap().w, s.get(id).unwrap().rev), (10, 1));
    }

    #[test]
    fn settings_survive_and_old_files_get_defaults() {
        let (d, s) = open();
        let mut v = Settings::default();
        v.save_text = false;
        v.limit = 100;
        s.set_settings(&v).unwrap();
        drop(s);
        let s = Store::open(d.path()).unwrap();
        assert_eq!(s.settings(), v);
        s.db.execute("UPDATE settings SET v='{\"saveText\":false}'", []).unwrap();
        assert!(!s.settings().save_text && s.settings().limit == 50);
    }

    #[test]
    fn guides_keep_their_pictures() {
        let (d, s) = open();
        let img = RgbaImage::from_pixel(30, 20, image::Rgba([9, 8, 7, 255]));
        let (s, a) = with_picture(s, &img);
        let (used, spare) = (s.copy_to_guide(a).unwrap().id, s.copy_to_guide(a).unwrap().id);
        let g = s.add_guide().unwrap();
        s.save_guide(g, "मार्गदर्शक", "", &[Step { title: "One".into(), text: String::new(), item: Some(used) }]).unwrap();
        s.clear().unwrap();
        s.add_text("text", "x", 5).unwrap();
        assert_eq!(s.list().unwrap().len(), 1);
        drop(s);
        let s = Store::open(d.path()).unwrap();
        assert_eq!((s.guide(g).unwrap().title.as_str(), s.picture(used).unwrap()), ("मार्गदर्शक", img));
        assert!(!s.file(spare, "orig").exists() && !s.file(a, "orig").exists() && s.get(spare).is_err());
        s.remove_guide(g, true).unwrap();
        assert!(s.guides().unwrap().is_empty());
        s.remove_guide(g, false).unwrap();
        assert_eq!(s.guides().unwrap().len(), 1);
    }

    #[test]
    fn unfinished_videos_are_removed() {
        let (d, s) = open();
        let (a, file) = s.new_video().unwrap();
        std::fs::write(&file, b"x").unwrap();
        s.add_text("text", "x", 50).unwrap();
        s.undo().unwrap();
        assert_eq!(s.list().unwrap().len(), 1);
        s.add_video(a, &RgbaImage::new(64, 48), 1500, 50).unwrap();
        assert_eq!((s.get(a).unwrap().ms, s.list().unwrap()[0].id), (1500, a));
        let (_, half) = s.new_video().unwrap();
        std::fs::write(&half, b"x").unwrap();
        drop(s);
        let s = Store::open(d.path()).unwrap();
        assert!(file.exists() && !half.exists() && s.list().unwrap().len() == 2);
    }

    #[test]
    fn shortcuts_from_the_first_version_are_kept() {
        let v = read_settings(r#"{"limit":25,"keySnip":"Alt+Shift+2","keyText":"","keyPanel":"Alt+Shift+V"}"#).unwrap();
        assert_eq!((v.keys["area"].as_str(), v.keys["text"].as_str(), v.keys["window"].as_str(), v.keys["full"].as_str(), v.limit), ("Alt+Shift+2", "", "", "Alt+Shift+3", 25));
        let v = read_settings(r#"{"keys":{"area":"","text":"Alt+Shift+0"}}"#).unwrap();
        assert_eq!((v.keys["area"].as_str(), v.keys["float"].as_str(), v.keys.len()), ("", "", ACTIONS.len()));
    }
}
