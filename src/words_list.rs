//! Finds every text that goes through `words`, in Rust and in the pages, and holds the translations against them.
use crate::words::Lang;
use serde_json::{Map, Value};
use std::{collections::BTreeMap, fs, path::Path};

/// Where a key is used, and whether it's a counted one.
#[derive(Default)]
struct Use {
    counted: bool,
    at: Vec<String>,
}
fn read(path: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap()
        .replace("\r\n", "\n")
}

/// A quoted text at the start of `s`.
fn quoted(s: &str) -> Option<String> {
    let quote = s.chars().next().filter(|c| "\"'".contains(*c))?;
    let mut out = String::new();
    let mut signs = s.chars().skip(1);
    while let Some(c) = signs.next() {
        match c {
            _ if c == quote => return Some(out),
            '\\' => match signs.next()? {
                'n' => out.push('\n'),
                other => out.push(other),
            },
            _ => out.push(c),
        }
    }
    None
}
/// The texts in calls of these names: `name("text"`. What isn't one text in quotes has to be marked where it stands.
fn calls(code: &str, names: &[(&str, bool)], mut found: impl FnMut(String, bool, usize)) {
    for (name, counted) in names {
        let call = format!("{name}(");
        for (at, _) in code.match_indices(&call) {
            // Another function that only ends like it, or one of its own name on something else.
            let before = code[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || "_.$".contains(c)) {
                continue;
            }
            if let Some(text) = quoted(code[at + call.len()..].trim_start()) {
                found(text, *counted, at);
            }
        }
    }
}
/// Without the blocks of tests, which have made-up texts.
fn without_tests(code: &str) -> String {
    let mut out = String::new();
    let mut rest = code;
    while let Some((before, tests)) = rest.split_once("#[cfg(test)]\nmod tests {") {
        out.push_str(before);
        rest = tests.split_once("\n}\n").map_or("", |(_, after)| after);
    }
    out + rest
}
/// What a page's own file says: its texts, tips and names, unless marked with `translate="no"`. `data-t` has the
/// key of an element whose text alone isn't clear enough.
fn page_texts(html: &str) -> Vec<String> {
    let html = html.replace("@SCENE@", "");
    let body = &html[html.find("<body").unwrap()..html.find("<script").unwrap()];
    let clear = |s: &str| s.replace("&amp;", "&");
    let mut all = vec![];
    let mut skipped = None;
    for part in body.split('<').skip(1) {
        let (tag, text) = part.split_once('>').unwrap();
        let name = tag.split([' ', '/']).next().unwrap();
        // One without another of its kind in it.
        if let Some(outer) = skipped {
            if tag.strip_prefix('/') == Some(outer) {
                skipped = None;
            }
            continue;
        }
        if tag.contains("translate=\"no\"") {
            skipped = Some(name);
            continue;
        }
        let attribute = |name: &str| {
            let from = tag.split_once(&format!(" {name}=\""))?.1;
            Some(clear(from.split_once('"')?.0))
        };
        all.extend(
            ["title", "placeholder", "aria-label"]
                .into_iter()
                .filter_map(attribute),
        );
        match attribute("data-t") {
            Some(key) => {
                assert_eq!(key.split("||").next(), Some(clear(text.trim()).as_str()));
                all.push(key);
            }
            None if text.chars().any(char::is_alphabetic) => all.push(clear(text.trim())),
            None => (),
        }
    }
    all
}

fn used() -> BTreeMap<String, Use> {
    let mut all: BTreeMap<String, Use> = BTreeMap::new();
    let mut add = |text: String, counted: bool, at: String| {
        let u = all.entry(text).or_default();
        u.counted |= counted;
        u.at.push(at);
    };
    let rust = [
        ("tr", false),
        ("fill", false),
        ("key", false),
        ("issue", false),
        ("count", true),
    ];
    let script = [("t", false), ("keyed", false), ("tn", true)];
    let mut sources = fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
        .unwrap()
        .map(|e| format!("src/{}", e.unwrap().file_name().to_str().unwrap()))
        .filter(|p| !p.contains("words") && !p.contains("_tests"))
        .collect::<Vec<_>>();
    sources.extend(["explorer/shared.rs".into(), "ui/app.js".into(), "setup/setup.js".into()]);
    for path in sources {
        let whole = read(&path);
        let (code, names) = if path.ends_with(".rs") {
            (without_tests(&whole), &rust[..])
        } else {
            (whole, &script[..])
        };
        calls(&code, names, |text, counted, _| {
            add(text, counted, path.clone())
        });
    }
    for path in ["ui/index.html", "setup/index.html"] {
        for text in page_texts(&read(path)) {
            add(text, false, path.into());
        }
    }
    all
}

fn table(l: Lang) -> Map<String, Value> {
    let name = format!("lang/{}.json", l.tag());
    serde_json::from_str(&read(&name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}
/// `{n}` and the like, in order.
fn places(text: &str) -> Vec<&str> {
    let mut all = text
        .split('{')
        .skip(1)
        .filter_map(|p| p.split_once('}'))
        .map(|p| p.0)
        .collect::<Vec<_>>();
    all.sort_unstable();
    all
}

/// What is wrong in one language's file.
fn faults(l: Lang, table: &Map<String, Value>, used: &BTreeMap<String, Use>) -> Vec<String> {
    let mut wrong = vec![];
    let mut say = |key: &str, what: &str| wrong.push(format!("{}: {key:?} {what}", l.tag()));
    for (key, value) in table {
        let Some(u) = used.get(key) else {
            say(key, "isn't used anywhere");
            continue;
        };
        let forms = match value {
            Value::String(s) if !u.counted => vec![s.as_str()],
            Value::Array(a) if u.counted => a.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        if forms.len() != if u.counted { l.forms() } else { 1 } {
            say(key, "has the wrong number of forms");
        }
        for f in forms {
            // "One page" may leave out the number.
            let same = places(key) == places(f)
                || u.counted && places(key) == [places(f), vec!["n"]].concat();
            if !same {
                say(key, &format!("has other places in {f:?}"));
            }
            if f.trim().is_empty() || f.contains("||") {
                say(key, "is empty or still has the hint");
            }
            // The space before a row of sentences or a unit, and lines, belong to how it's put together.
            if f.matches('\n').count() != key.matches('\n').count() {
                say(key, "has other lines");
            }
            // A warning may never lose its full stop, and a button never gets one.
            let stop = |s: &str| s.ends_with(['.', '。', '?', '？']);
            if stop(key.split("||").next().unwrap()) != stop(f) && !f.ends_with('…') {
                say(key, &format!("ends in another way: {f:?}"));
            }
        }
    }
    for (key, u) in used {
        if !table.contains_key(key) && (l != Lang::En || u.counted) {
            say(key, &format!("is missing ({})", u.at[0]));
        }
    }
    wrong
}

#[test]
fn every_language_has_every_text() {
    let used = used();
    assert!(used.len() > 200, "only {} texts found", used.len());
    let wrong = Lang::ALL
        .into_iter()
        .flat_map(|l| faults(l, &table(l), &used))
        .collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The folder for replaced files has one name on the drive, whatever the language. A text has to call it by that.
#[test]
fn names_on_the_drive_are_not_translated() {
    for l in Lang::ALL.into_iter().filter(|l| *l != Lang::En) {
        for (key, value) in table(l) {
            for name in ["Replaced files", "-partial", "WebView2", "FAT32", "GitHub"] {
                if key.contains(name) {
                    assert!(value.to_string().contains(name), "{}: {key:?}", l.tag());
                }
            }
        }
    }
}

/// Settings offers every language by its own name.
#[test]
fn settings_offers_every_language() {
    let html = read("ui/index.html");
    let names = [
        "English",
        "Deutsch",
        "Español",
        "Русский",
        "中文",
        "日本語",
        "한국어",
    ];
    for (l, name) in Lang::ALL.into_iter().zip(names) {
        let option = format!(
            "value=\"{0}\" lang=\"{0}\" translate=\"no\">{name}<",
            l.tag()
        );
        assert!(html.contains(&option), "{option}");
    }
}

#[test]
fn faults_are_seen() {
    let used: BTreeMap<String, Use> = [("Save {file}", false), ("{n} pages", true), ("Go.", false)]
        .map(|(k, counted)| {
            (
                k.to_owned(),
                Use {
                    counted,
                    at: vec!["x".into()],
                },
            )
        })
        .into();
    let count = |l, v: Value| faults(l, v.as_object().unwrap(), &used).len();
    let good = serde_json::json!({"Go.":"Los.","Save {file}":"{file} speichern","{n} pages":["Eine Seite","{n} Seiten"]});
    assert_eq!(count(Lang::De, good), 0);
    let bad = serde_json::json!({"Go.":"Los","Save {file}":"{name} speichern","{n} pages":["{n} Seiten"],"Gone":"Weg"});
    assert_eq!(count(Lang::De, bad), 4);
    assert_eq!(count(Lang::Ru, serde_json::json!({})), 3);
}

#[test]
fn texts_are_found() {
    let mut got = vec![];
    let code = "tr(\"One\") ctx.tr(\"No\") str(\"No\") fill(\n  \"Two \\\"{a}\\\"\", x) tr(name)";
    calls(code, &[("tr", false), ("fill", false)], |t, _, _| {
        got.push(t)
    });
    assert_eq!(got, ["One", "Two \"{a}\""]);
    let page = "<body><p title=\"Tip\">A &amp; b</p><b translate=\"no\"><i>No</i></b><b data-t=\"C||hint\">C</b> 1<script>no</script>";
    assert_eq!(page_texts(page), ["Tip", "A & b", "C||hint"]);
}

/// Writes every text down, for whoever translates.
#[test]
#[ignore = "only prints the list"]
fn print_the_list() {
    for (key, u) in used() {
        println!("{}", serde_json::json!([key, u.counted, u.at[0]]));
    }
}
