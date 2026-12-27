//! What a Japanese word means, from jisho.org (free, no key).

use super::web::encode;
use crate::core::config;
use crate::core::data::{self, Value};
use crate::core::item::{Icon, Item, Outcome, Task, Tone, rank};
use crate::core::map::Map;
use crate::core::provider::{Provider, Query};
use crate::platform::{self, clipboard, http, shell};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Only what stays unchanged this long is looked up, not every letter on the way.
const PAUSE: Duration = Duration::from_millis(300);
/// Longer than this is a sentence, which a dictionary cannot answer.
const LONGEST: usize = 20;
/// Words that sound the same are common, so one is not enough.
const SHOWN: usize = 3;
/// Looked-up texts kept in memory.
const KEPT: usize = 200;

#[derive(Debug, PartialEq)]
struct Word {
    /// Its name in the address of its page.
    slug: String,
    text: String,
    /// Empty if the word is written the way it is read.
    reading: String,
    /// "Noun"
    class: String,
    /// "cute, adorable", most common first. Never empty.
    senses: Vec<String>,
}

#[derive(Default)]
pub struct Words(Arc<Mutex<Desk>>);

#[derive(Default)]
struct Desk {
    known: Map<Arc<Vec<Word>>>,
    wanted: String,
    /// Not tried again until something else is typed or the palette is opened anew.
    failed: String,
    /// A thread is working on `wanted`.
    busy: bool,
}

/// Only Japanese is ever sent anywhere, and a single kana is just the start of a word.
fn japanese(s: &str) -> bool {
    let kana = |c| matches!(c, '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}' | 'ー');
    let kanji = |c| matches!(c, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '々');
    let n = s.chars().count();
    n <= LONGEST && s.chars().all(|c| kana(c) || kanji(c)) && (n > 1 || s.chars().any(kanji))
}

fn parse(b: &[u8]) -> Option<Vec<Word>> {
    Some(data::json(b)?.get("data")?.list()?.iter().filter_map(word).collect())
}

fn word(v: &Value) -> Option<Word> {
    let texts = |v: &Value, key: &str| -> Vec<String> {
        v.get(key).and_then(Value::list).unwrap_or_default().iter().filter_map(|t| Some(t.text()?.into())).collect()
    };
    let form = v.get("japanese")?.list()?.first()?;
    let reading = form.get("reading").and_then(Value::text);
    let text = form.get("word").and_then(Value::text).or(reading)?;
    let mut class = String::new();
    let mut senses = Vec::new();
    for s in v.get("senses")?.list()? {
        let classes = texts(s, "parts_of_speech");
        let meaning = texts(s, "english_definitions").join(", ");
        // These only repeat the word, or are the title of some film.
        if meaning.is_empty() || classes.iter().any(|c| c == "Wikipedia definition") {
            continue;
        }
        if senses.is_empty() {
            // "I-adjective (keiyoushi)"
            let short: Vec<&str> = classes.iter().filter_map(|c| c.split(" (").next()).collect();
            class = short.join(", ");
        }
        senses.push(meaning);
    }
    (!senses.is_empty()).then(|| Word {
        slug: v.get("slug").and_then(Value::text).unwrap_or(text).into(),
        text: text.into(),
        reading: reading.filter(|r| *r != text).unwrap_or_default().into(),
        class,
        senses,
    })
}

impl Desk {
    /// The answer, or until it is there what fits of the answer to the letters before.
    fn find(&self, text: &str) -> Vec<Item> {
        let starts = (1..=text.len()).rev().filter(|n| text.is_char_boundary(*n));
        let Some((n, words)) = starts.into_iter().find_map(|n| Some((n, self.known.get(&text[..n])?))) else {
            return Vec::new();
        };
        let fits = |w: &&Word| n == text.len() || w.text.starts_with(text) || w.reading.starts_with(text);
        words.iter().filter(fits).take(SHOWN).enumerate().map(|(n, w)| item(n, w)).collect()
    }
}

/// Looks up what is wanted, until that is known.
fn work(desk: &Mutex<Desk>) {
    loop {
        let text = desk.lock().unwrap().wanted.clone();
        std::thread::sleep(PAUSE);
        if desk.lock().unwrap().wanted != text {
            continue;
        }
        let path = format!("/api/v1/search/words?keyword={}", encode(&text));
        let words = http::get("jisho.org", &path).and_then(|b| parse(&b));
        let mut d = desk.lock().unwrap();
        match words {
            Some(words) => {
                d.known.insert(&text, Arc::new(words));
                platform::invalidate();
            }
            None => d.failed = text.clone(),
        }
        if d.wanted == text {
            d.busy = false;
            return;
        }
    }
}

fn item(n: usize, w: &Word) -> Item {
    let name = if w.reading.is_empty() { w.text.clone() } else { format!("{}  {}", w.text, w.reading) };
    let icon = Icon::Glyph('\u{e82d}', Tone::Orange);
    let id = format!("words:{}", w.slug);
    let mut item = if n == 0 {
        // The card has room for the first meaning in large, and the others below it.
        let about: Vec<&str> =
            [&w.class].into_iter().chain(&w.senses[1..]).map(String::as_str).filter(|s| !s.is_empty()).collect();
        Item::new(id, format!("{name}  \u{b7}  {}", w.senses[0]), "Dictionary", icon)
            .subtitle(about.join("  \u{b7}  "))
            .hero(name, w.senses[0].clone())
    } else {
        Item::new(id, name, "Dictionary", icon).subtitle(w.senses.join("  \u{b7}  "))
    };
    let copy = |label, s: String| {
        Task::inline(label, "copy", '\u{e8c8}', move || {
            clipboard::copy(&s);
            Outcome::Hide
        })
    };
    let url = format!("https://jisho.org/word/{}", encode(&w.slug));
    item = item
        .score(rank::LIKELY - n as i32)
        .ephemeral()
        .task(Task::detached("Open on Jisho", "open", '\u{e8a7}', move || {
            shell::open(&url);
        }))
        .task(copy("Copy meaning", w.senses.join("; ")))
        .task(copy("Copy word", w.text.clone()));
    if w.reading.is_empty() { item } else { item.task(copy("Copy reading", w.reading.clone())) }
}

impl Provider for Words {
    fn id(&self) -> &'static str {
        "words"
    }

    fn on_summon(&self) {
        let mut d = self.0.lock().unwrap();
        d.failed.clear();
        if d.known.len() > KEPT {
            d.known = Map::default();
        }
    }

    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        if q.is_empty() || !japanese(&q.text) || !config::get().dictionary {
            return;
        }
        let mut d = self.0.lock().unwrap();
        out.extend(d.find(&q.text));
        if d.known.get(&q.text).is_some() || d.failed == q.text {
            return;
        }
        d.wanted = q.text.clone();
        if !d.busy {
            d.busy = true;
            let desk = self.0.clone();
            platform::spawn("words", move || work(&desk));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"meta":{"status":200},"data":[
        {"slug":"可愛い","is_common":true,"japanese":[{"word":"可愛い","reading":"かわいい"}],"senses":[
            {"english_definitions":["cute","adorable"],"parts_of_speech":["I-adjective (keiyoushi)"]},
            {"english_definitions":["dear"],"parts_of_speech":["I-adjective (keiyoushi)"]},
            {"english_definitions":["Kawaii"],"parts_of_speech":["Wikipedia definition"]}]},
        {"slug":"51","japanese":[{"word":"可愛い映画"}],"senses":[
            {"english_definitions":["Some Film"],"parts_of_speech":["Wikipedia definition"]}]},
        {"slug":"かわうそ","japanese":[{"reading":"かわうそ"}],"senses":[
            {"english_definitions":["otter"],"parts_of_speech":[]}]}]}"#;

    #[test]
    fn only_japanese_words() {
        for yes in ["あどけ", "可愛い", "犬", "ワンピース", "人々"] {
            assert!(japanese(yes), "{yes}");
        }
        for no in ["か", "easel", "あどk", "2万円", "犬 猫", "يهسؤخقي", "メモ.txt", &"あ".repeat(21)] {
            assert!(!japanese(no), "{no}");
        }
    }
    #[test]
    fn answer_of_the_server() {
        let words = parse(ANSWER.as_bytes()).unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!((words[0].text.as_str(), words[0].reading.as_str()), ("可愛い", "かわいい"));
        assert_eq!((words[0].class.as_str(), words[0].senses.join("|")), ("I-adjective", "cute, adorable|dear".into()));
        assert_eq!((words[1].text.as_str(), words[1].reading.as_str()), ("かわうそ", ""));
        assert_eq!(parse(br#"{"data":[]}"#), Some(vec![]));
        assert_eq!(parse(b"<html>"), None);
    }
    #[test]
    fn stays_while_typing_on() {
        let mut d = Desk::default();
        d.known.insert("かわ", Arc::new(parse(ANSWER.as_bytes()).unwrap()));
        let found = |t: &str| d.find(t).iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        assert_eq!(found("かわ"), ["words:可愛い", "words:かわうそ"]);
        assert_eq!(found("かわう"), ["words:かわうそ"]);
        assert!(found("かわら").is_empty() && found("か").is_empty());
        assert_eq!(d.find("かわ")[0].hero.as_ref().unwrap().output, "cute, adorable");
    }
}
