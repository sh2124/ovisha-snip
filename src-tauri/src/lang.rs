//! The language of the menus. The words are in `src/lang/*.json`, the same files that the screens use.
//! Messages are written in English here and translated where they are shown. Only what the web view does not show
//! needs `tr`: the tray menu, the window for saving, steps of a guide and the page on the phone.
use crate::store::Settings;
use std::collections::HashMap;
use std::sync::OnceLock;

type Sheet = HashMap<String, String>;

fn sheet(lang: &str) -> Option<&'static Sheet> {
    static HI: OnceLock<Sheet> = OnceLock::new();
    static MR: OnceLock<Sheet> = OnceLock::new();
    let read = |t: &str| serde_json::from_str(t).unwrap_or_default();
    match lang {
        "hi" => Some(HI.get_or_init(|| read(include_str!("../../src/lang/hi.json")))),
        "mr" => Some(MR.get_or_init(|| read(include_str!("../../src/lang/mr.json")))),
        _ => None,
    }
}

/// `en`, `hi` or `mr`: the choice in Settings, or the language of the computer when there are words for it.
pub fn of(set: &Settings) -> &'static str {
    let wish = if set.ui_language == "system" { sys_locale::get_locale().unwrap_or_default() } else { set.ui_language.clone() };
    match wish.split(['-', '_', '.']).next().unwrap_or("") {
        "hi" => "hi",
        "mr" => "mr",
        _ => "en",
    }
}

pub fn tr(lang: &str, text: &str) -> String {
    sheet(lang).and_then(|s| s.get(text)).cloned().unwrap_or_else(|| text.into())
}

/// The words that a page of our own needs, as JSON that is safe inside a script.
pub fn words_in(lang: &str, page: &str) -> String {
    let used: HashMap<&String, &String> = sheet(lang).into_iter().flatten().filter(|(k, _)| k.len() > 3 && page.contains(k.as_str())).collect();
    serde_json::to_string(&used).unwrap_or("{}".into()).replace('<', "\\u003c")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_languages_have_the_same_words() {
        let (hi, mr) = (sheet("hi").unwrap(), sheet("mr").unwrap());
        assert!(hi.len() > 300, "{}", hi.len());
        for k in hi.keys() {
            assert!(mr.contains_key(k), "{k}");
        }
        assert_eq!(hi.len(), mr.len());
        assert_ne!(tr("mr", "Quit"), "Quit");
        assert_eq!(tr("en", "Quit"), "Quit");
        assert_eq!(tr("hi", "not a known text"), "not a known text");
    }

    #[test]
    fn the_choice_counts() {
        let set = |l: &str| Settings { ui_language: l.into(), ..Default::default() };
        assert_eq!((of(&set("mr")), of(&set("hi")), of(&set("en")), of(&set("xx"))), ("mr", "hi", "en", "en"));
    }
}
