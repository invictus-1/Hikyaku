//! What Hikyaku says, in the language of whoever reads it. The English text is the key; a missing translation
//! stays English. `lang/*.json` hold the rest, `src/words_list.rs` finds every key and checks them.
//!
//! In a key, `{n}` is a place to fill, and what follows `||` is a hint for translators that nobody sees.
use std::{collections::HashMap, fmt::Display, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    De,
    Es,
    Ru,
    Zh,
    Ja,
    Ko,
}

impl Lang {
    /// As Settings lists them.
    pub const ALL: [Self; 7] = [
        Self::En,
        Self::De,
        Self::Es,
        Self::Ru,
        Self::Zh,
        Self::Ja,
        Self::Ko,
    ];
    pub fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
            Self::Es => "es",
            Self::Ru => "ru",
            Self::Zh => "zh",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }
    /// `de`, `de-AT` or `zh_Hans_CN`. None if Hikyaku doesn't speak it.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let first = tag.split(['-', '_', '.']).next().unwrap_or("");
        Self::ALL
            .into_iter()
            .find(|l| l.tag().eq_ignore_ascii_case(first))
    }
    /// The language Windows itself is shown in.
    pub fn from_windows() -> Self {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            safe fn GetUserDefaultUILanguage() -> u16;
        }
        Self::from_id(GetUserDefaultUILanguage())
    }
    fn from_id(id: u16) -> Self {
        // The lower ten bits are the language, the others where it's spoken.
        match id & 0x3ff {
            0x07 => Self::De,
            0x0a => Self::Es,
            0x19 => Self::Ru,
            0x04 => Self::Zh,
            0x11 => Self::Ja,
            0x12 => Self::Ko,
            _ => Self::En,
        }
    }
    /// The font for what Windows itself draws. The same character looks different in each of the last three.
    pub fn font(self) -> &'static str {
        match self {
            Self::Zh => "Microsoft YaHei UI",
            Self::Ja => "Yu Gothic UI",
            Self::Ko => "Malgun Gothic",
            _ => "Segoe UI",
        }
    }
    /// The file with its texts, and of English the one with its two forms for counting.
    fn file(self) -> &'static str {
        match self {
            Self::En => include_str!("../lang/en.json"),
            Self::De => include_str!("../lang/de.json"),
            Self::Es => include_str!("../lang/es.json"),
            Self::Ru => include_str!("../lang/ru.json"),
            Self::Zh => include_str!("../lang/zh.json"),
            Self::Ja => include_str!("../lang/ja.json"),
            Self::Ko => include_str!("../lang/ko.json"),
        }
    }
    /// How many forms a counted thing has, and which one belongs to `n`.
    pub fn forms(self) -> usize {
        match self {
            Self::Ru => 3,
            Self::Zh | Self::Ja | Self::Ko => 1,
            _ => 2,
        }
    }
    fn form(self, n: usize) -> usize {
        match self {
            Self::Ru if n % 10 == 1 && n % 100 != 11 => 0,
            Self::Ru if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) => 1,
            Self::Ru => 2,
            Self::Zh | Self::Ja | Self::Ko => 0,
            _ => (n != 1) as usize,
        }
    }
}

#[cfg(not(test))]
mod now {
    use super::Lang;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static NOW: AtomicUsize = AtomicUsize::new(0);
    pub fn set(l: Lang) {
        NOW.store(l as usize, Relaxed);
    }
    pub fn lang() -> Lang {
        Lang::ALL
            .get(NOW.load(Relaxed))
            .copied()
            .unwrap_or(Lang::En)
    }
}
/// Tests run side by side, so each has its own.
#[cfg(test)]
mod now {
    use super::Lang;
    use std::cell::Cell;
    thread_local!(static NOW: Cell<Lang> = const { Cell::new(Lang::En) });
    pub fn set(l: Lang) {
        NOW.set(l);
    }
    pub fn lang() -> Lang {
        NOW.get()
    }
}
/// English until it's said otherwise, also for the programs that try the engine.
pub use now::{lang, set};

/// The language that was chosen in Settings, or else the one of Windows. Anything unknown counts as not chosen.
pub fn speak(chosen: &str) {
    set(chosen_or(chosen, Lang::from_windows()));
}
fn chosen_or(chosen: &str, windows: Lang) -> Lang {
    Lang::from_tag(chosen).unwrap_or(windows)
}

enum Said {
    One(&'static str),
    Counted(Vec<&'static str>),
}
type Table = HashMap<&'static str, Said>;

/// Each read once, when its language is first used, and then kept.
fn table(l: Lang) -> &'static Table {
    static TABLES: [OnceLock<Table>; Lang::ALL.len()] =
        [const { OnceLock::new() }; Lang::ALL.len()];
    TABLES[l as usize].get_or_init(|| parse(l.file()))
}
fn parse(file: &str) -> Table {
    use serde_json::Value;
    let keep = |s: &str| -> &'static str { Box::leak(s.to_owned().into_boxed_str()) };
    let all: serde_json::Map<String, Value> = serde_json::from_str(file).unwrap_or_default();
    let said = |v: &Value| match v {
        Value::String(s) => Some(Said::One(keep(s))),
        Value::Array(a) => Some(Said::Counted(
            a.iter().filter_map(Value::as_str).map(keep).collect(),
        )),
        _ => None,
    };
    all.iter()
        .filter_map(|(k, v)| Some((keep(k), said(v)?)))
        .collect()
}

/// What is shown of a key in English.
fn plain(key: &str) -> &str {
    key.split_once("||").map_or(key, |(text, _)| text)
}
/// Marks a text that is translated later, where it's shown. So the list of all of them has it.
pub const fn key(text: &'static str) -> &'static str {
    text
}
pub fn tr(key: &'static str) -> &'static str {
    tr_in(lang(), key)
}
/// For what is said elsewhere: in the language chosen in Settings, whatever this program speaks just now.
pub fn tr_for(chosen: &str, key: &'static str) -> &'static str {
    tr_in(chosen_or(chosen, Lang::from_windows()), key)
}
fn tr_in(l: Lang, key: &'static str) -> &'static str {
    match table(l).get(key) {
        Some(Said::One(text)) if l != Lang::En => text,
        _ => plain(key),
    }
}
/// `fill("Couldn't save {file}", &[("file", &name)])`
pub fn fill(key: &'static str, with: &[(&str, &dyn Display)]) -> String {
    put(tr(key), with)
}
/// `count("{n} parts", 3)`: `{n}` is the number, and the form fits it.
pub fn count(key: &'static str, n: usize) -> String {
    count_in(lang(), key, n)
}
fn count_in(l: Lang, key: &'static str, n: usize) -> String {
    let from = |l: Lang| match table(l).get(key) {
        Some(Said::Counted(forms)) => forms.get(l.form(n)).or(forms.last()).copied(),
        _ => None,
    };
    let text = from(l).or_else(|| from(Lang::En)).unwrap_or(plain(key));
    put(text, &[("n", &n)])
}
/// Fills the places of a text. What is put in is never looked at again, a file may be called `{n}`.
fn put(text: &str, with: &[(&str, &dyn Display)]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(text.len() + 32);
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let place = rest
            .find('}')
            .and_then(|end| Some((end, with.iter().find(|w| w.0 == &rest[1..end])?)));
        match place {
            Some((end, w)) => {
                let _ = write!(out, "{}", w.1);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
/// Puts another whole sentence behind a text that may still be empty or lack its full stop.
pub fn also(text: &mut String, more: &str) {
    let dense = matches!(lang(), Lang::Zh | Lang::Ja);
    if !text.is_empty() {
        if !text.ends_with(['.', '。', '!', '?', '！', '？']) {
            text.push(if dense { '。' } else { '.' });
        }
        if !dense {
            text.push(' ');
        }
    }
    text.push_str(more);
}
/// Whole sentences, one after the other.
pub fn sentences(all: &[&str]) -> String {
    let mut text = String::new();
    for s in all {
        also(&mut text, s);
    }
    text
}
/// A number with one digit behind the point, or the comma.
pub fn tenths(n: f64) -> String {
    let text = format!("{n:.1}");
    match lang() {
        Lang::De | Lang::Es | Lang::Ru => text.replace('.', ","),
        _ => text,
    }
}

/// For a page: the language, its texts, and English's forms for counting, as JSON that can stand in a page.
pub fn json() -> String {
    json_of(lang())
}
fn json_of(l: Lang) -> String {
    let table = if l == Lang::En { "{}" } else { l.file() };
    let english = Lang::En.file();
    // `<` is only ever in a text there, where JSON may write it like this. So no text can end the script it's in.
    format!(r#"{{"lang":"{}","table":{table},"en":{english}}}"#, l.tag()).replace('<', "\\u003c")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_found() {
        for (tag, l) in [
            ("de-AT", Some(Lang::De)),
            ("zh-TW", Some(Lang::Zh)),
            ("zh_Hans_CN", Some(Lang::Zh)),
            ("KO", Some(Lang::Ko)),
            ("en-GB", Some(Lang::En)),
            ("pt-BR", None),
            ("", None),
            ("deu", None),
        ] {
            assert_eq!(Lang::from_tag(tag), l, "{tag}");
        }
        for (id, l) in [
            (0x0409, Lang::En),
            (0x0c07, Lang::De),
            (0x080a, Lang::Es),
            (0x0419, Lang::Ru),
            (0x0804, Lang::Zh),
            (0x0404, Lang::Zh),
            (0x0411, Lang::Ja),
            (0x0412, Lang::Ko),
            (0x0416, Lang::En),
        ] {
            assert_eq!(Lang::from_id(id), l, "{id:x}");
        }
        assert_eq!(chosen_or("ja", Lang::De), Lang::Ja);
        for unknown in ["", "xx", "\"ja\"", "日本語"] {
            assert_eq!(chosen_or(unknown, Lang::De), Lang::De, "{unknown}");
        }
    }

    #[test]
    fn numbers_choose_their_form() {
        let forms = [1, 21, 101, 2, 4, 22, 0, 5, 11, 12, 14, 111, 112].map(|n| Lang::Ru.form(n));
        assert_eq!(forms, [0, 0, 0, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2]);
        assert_eq!([0, 1, 2].map(|n| Lang::De.form(n)), [1, 0, 1]);
        assert_eq!([0, 1, 2].map(|n| Lang::Ja.form(n)), [0, 0, 0]);
    }

    #[test]
    fn places_are_filled_once() {
        let filled = put("{a} of {b}, {c}", &[("a", &"{b}"), ("b", &2)]);
        assert_eq!(filled, "{b} of 2, {c}");
        assert_eq!(put("100 { {}", &[]), "100 { {}");
        assert_eq!(plain("Open||button"), "Open");
    }

    #[test]
    fn sentences_are_joined_as_the_language_does() {
        assert_eq!(sentences(&["One", "Two.", "Three"]), "One. Two. Three");
        assert_eq!(tenths(1.25), "1.2");
        set(Lang::Ja);
        assert_eq!(sentences(&["一", "二。", "三"]), "一。二。三");
        set(Lang::De);
        assert_eq!(tenths(3.0), "3,0");
    }

    #[test]
    fn a_page_can_read_its_words() {
        for l in Lang::ALL {
            let text = json_of(l);
            assert!(!text.contains('<'));
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert!(v["lang"] == l.tag() && v["table"].is_object() && v["en"].is_object());
        }
    }
}
