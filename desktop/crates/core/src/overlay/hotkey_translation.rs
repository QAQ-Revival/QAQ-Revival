//! Chinese names for the sections of Mod scripts, from Google Translate.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Condvar, LazyLock, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::{Result, bail, ensure};
use regex::Regex;
use reqwest::StatusCode;
use serde_json::Value;

use crate::support::task;

const ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";
const TIMEOUT: Duration = Duration::from_secs(10);
const AT_ONCE: usize = 3;
const REMEMBERED: usize = 1000;
const MOST_NAMES: usize = 200;
const LONGEST_NAME: usize = 512;
const LONGEST_REQUEST: usize = 32768;

/// The words of a section name: `swp_5a3faabb_BeltColor` becomes `Belt Color`.
fn words(name: &str) -> String {
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^swp_[a-f\d]{6,}_").expect("constant"));
    let name = PREFIX.replace(name.trim(), "");
    let mut text = String::with_capacity(name.len() + 8);
    let mut before = ' ';
    for letter in name.chars() {
        if before.is_ascii_lowercase() && letter.is_ascii_uppercase() {
            text.push(' ');
        }
        if letter != '_' {
            text.push(letter);
        } else if before != '_' {
            text.push(' ');
        }
        before = letter;
    }
    text.trim().to_owned()
}

fn request(text: &str) -> Result<String> {
    let answer = crate::net::client()
        .get(ENDPOINT)
        .query(&[("client", "gtx"), ("sl", "auto"), ("tl", "zh-CN"), ("dt", "t"), ("q", text)])
        .timeout(TIMEOUT)
        .send()
        .and_then(|response| Ok((response.status(), response.bytes()?)));
    let (status, body) = match answer {
        Ok(answer) => answer,
        Err(error) if error.is_timeout() => bail!(crate::t!("backend.hotkeyTranslation.requestTimedOut")),
        Err(error) => {
            log::info!("translation: {error}");
            bail!(crate::t!("backend.hotkeyTranslation.connectionFailed"));
        }
    };
    if matches!(status, StatusCode::TOO_MANY_REQUESTS | StatusCode::FORBIDDEN) {
        bail!(crate::t!("backend.hotkeyTranslation.rateLimited"));
    }
    ensure!(status.is_success(), crate::t!("backend.hotkeyTranslation.serviceUnavailable"));
    translation(&body)
}

/// The answer is `[[[translated, source, …], …], …]`, one segment for each sentence.
fn translation(body: &[u8]) -> Result<String> {
    let answer: Value = serde_json::from_slice(body).unwrap_or_default();
    let segments = answer[0].as_array().map(Vec::as_slice).unwrap_or_default();
    let texts: Option<Vec<&str>> = segments.iter().map(|segment| segment[0].as_str()).collect();
    let text = match texts {
        Some(texts) if !texts.is_empty() => texts.concat().trim().to_owned(),
        _ => bail!(crate::t!("backend.hotkeyTranslation.invalidResponse")),
    };
    ensure!(!text.is_empty(), crate::t!("backend.hotkeyTranslation.emptyResponse"));
    Ok(text)
}

/// Remembers translations and lets two panels that ask for the same word wait for one request.
struct Translator {
    request: fn(&str) -> Result<String>,
    limit: usize,
    state: Mutex<State>,
    finished: Condvar,
}

#[derive(Default)]
struct State {
    known: HashMap<String, String>,
    /// The words of `known`, oldest first.
    order: VecDeque<String>,
    asked: HashSet<String>,
}

impl Translator {
    fn new(request: fn(&str) -> Result<String>, limit: usize) -> Self {
        Self { request, limit, state: Mutex::default(), finished: Condvar::new() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn one(&self, name: &str) -> Result<String> {
        let text = words(name);
        if !text.chars().any(char::is_alphabetic) {
            return Ok(name.to_owned());
        }
        let mut state = self.state();
        loop {
            if let Some(known) = state.known.get(&text) {
                return Ok(known.clone());
            }
            if state.asked.insert(text.clone()) {
                break;
            }
            state = self.finished.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        drop(state);
        let result = (self.request)(&text);
        let mut state = self.state();
        state.asked.remove(&text);
        if let Ok(translated) = &result {
            state.known.insert(text.clone(), translated.clone());
            state.order.push_back(text);
            if state.order.len() > self.limit
                && let Some(oldest) = state.order.pop_front()
            {
                state.known.remove(&oldest);
            }
        }
        self.finished.notify_all();
        result
    }

    fn all(&self, names: &[String]) -> Result<Vec<String>> {
        let lengths: Vec<usize> = names.iter().map(|name| name.encode_utf16().count()).collect();
        ensure!(
            names.len() <= MOST_NAMES
                && lengths.iter().all(|length| *length <= LONGEST_NAME)
                && lengths.iter().sum::<usize>() <= LONGEST_REQUEST,
            crate::t!("backend.hotkeyTranslation.hotkeyNamesTooLarge")
        );
        // One request for each name: a text of several lines comes back with its lines moved.
        let stop = task::CancelToken::new();
        let work = names.iter().map(|name| {
            let stop = stop.clone();
            move || {
                if stop.is_canceled() {
                    return None;
                }
                Some(self.one(name).inspect_err(|_| stop.cancel()))
            }
        });
        // Names after a failure are left out, so the failure is what comes back.
        task::parallel(work.collect(), AT_ONCE).into_iter().flatten().collect()
    }
}

/// Translates names, keeping their order. A name without letters comes back as it is; results are
/// remembered for the session. Fails as a whole, and what was translated is remembered then too.
pub fn translate_names(names: &[String]) -> Result<Vec<String>> {
    static TRANSLATOR: LazyLock<Translator> = LazyLock::new(|| Translator::new(request, REMEMBERED));
    TRANSLATOR.all(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn section_names_become_words() {
        for (name, text) in [
            ("swp_5a3faabb_help", "help"),
            ("BeltColor__left", "Belt Color left"),
            ("_toggle_hat_", "toggle hat"),
            ("KEY1", "KEY1"),
            ("a&b ? #衣服", "a&b ? #衣服"),
        ] {
            assert_eq!(words(name), text);
        }
    }

    #[test]
    fn names_keep_their_order_and_are_asked_once() {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        static ACTIVE: AtomicUsize = AtomicUsize::new(0);
        static PEAK: AtomicUsize = AtomicUsize::new(0);
        let translator = Translator::new(
            |text| {
                COUNT.fetch_add(1, SeqCst);
                PEAK.fetch_max(ACTIVE.fetch_add(1, SeqCst) + 1, SeqCst);
                std::thread::sleep(Duration::from_millis(5));
                ACTIVE.fetch_sub(1, SeqCst);
                Ok(format!("<{text}>"))
            },
            10,
        );
        let asked = names(&["belt", "belt", "swp_5a3faabb_help", "", "123", "hat", "coat"]);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    let translated = translator.all(&asked).unwrap();
                    assert_eq!(translated, ["<belt>", "<belt>", "<help>", "", "123", "<hat>", "<coat>"]);
                });
            }
        });
        assert_eq!(COUNT.load(SeqCst), 4);
        assert!(PEAK.load(SeqCst) <= 2 * AT_ONCE);
    }

    #[test]
    fn a_failure_is_reported_and_asked_again() {
        static FAIL: AtomicUsize = AtomicUsize::new(1);
        let translator = Translator::new(
            |text| {
                if text == "hat" && FAIL.load(SeqCst) == 1 { bail!("busy") } else { Ok(text.to_uppercase()) }
            },
            1,
        );
        assert_eq!(translator.all(&names(&["belt", "hat"])).unwrap_err().to_string(), "busy");
        FAIL.store(0, SeqCst);
        assert_eq!(translator.all(&names(&["belt", "hat"])).unwrap(), ["BELT", "HAT"]);
        assert_eq!(translator.state().known.len(), 1);
        let long = vec!["a".repeat(LONGEST_NAME); 100];
        for refused in [vec!["a".to_owned(); MOST_NAMES + 1], names(&[&"a".repeat(LONGEST_NAME + 1)]), long] {
            assert!(translator.all(&refused).is_err());
        }
    }

    #[test]
    fn answers_are_joined_and_checked() {
        let answer = r#"[[["腰","belt",null],["带","",null]],null,"en"]"#;
        assert_eq!(translation(answer.as_bytes()).unwrap(), "腰带");
        for answer in ["{}", "not json", "[[]]", "[[[1]]]", r#"[[[" "]]]"#] {
            assert!(translation(answer.as_bytes()).is_err(), "{answer}");
        }
    }
}
