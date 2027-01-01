use crate::context::{Context, Profile, RATE};
use crate::giga::{Giga, Phrases};
use anyhow::{anyhow, ensure, Result};
use regex::Regex;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    time::Instant,
};
use tinyasr::{Event, Models, Word};

pub struct Dictionary {
    aliases: HashMap<String, String>,
    pattern: Regex,
    hints: String,
    common: Vec<String>,
    personal: Vec<String>,
}
impl Dictionary {
    pub fn new(custom: &str, standard: bool) -> Result<Self> {
        ensure!(
            custom.chars().count() <= 3500,
            "Словарь длиннее 3500 знаков"
        );
        let mut words: BTreeMap<String, Vec<String>> = if standard {
            serde_json::from_str(include_str!("names.json").trim_start_matches('\u{feff}'))?
        } else {
            Default::default()
        };
        let mut names: Vec<_> = words.keys().cloned().collect();
        if standard {
            names.extend(["React", "Chat GPT", "VS Code"].map(String::from))
        }
        let common = names.clone();
        let mut personal = Vec::new();
        let mut aliases = HashMap::new();
        for (key, mut alts) in std::mem::take(&mut words) {
            alts.push(key.clone());
            for a in alts {
                aliases.insert(a.to_lowercase(), key.clone());
            }
        }
        for line in custom.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let (key, variants) = line.split_once('=').unwrap_or((line, ""));
            let key = key.trim();
            ensure!(
                !key.is_empty() && key.chars().count() <= 80,
                "Проверьте название в словаре"
            );
            personal.push(key.to_owned());
            for v in variants
                .split(',')
                .chain([key])
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                aliases.insert(v.to_lowercase(), key.to_string());
            }
        }
        let mut keys: Vec<_> = aliases.keys().collect();
        keys.sort_by_key(|s| (std::cmp::Reverse(s.len()), s.as_str()));
        let pattern = if keys.is_empty() {
            Regex::new(r"\b\B")?
        } else {
            Regex::new(&format!(
                "(?i){}",
                keys.into_iter()
                    .map(|s| regex::escape(s))
                    .collect::<Vec<_>>()
                    .join("|")
            ))?
        };
        Ok(Self {
            aliases,
            pattern,
            hints: names.join(", "),
            common,
            personal,
        })
    }
    fn correct(&self, s: &str) -> String {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        self.pattern
            .replace_all(s, |caps: &regex::Captures| {
                let m = caps.get(0).unwrap();
                if !s[..m.start()].chars().next_back().is_some_and(word)
                    && !s[m.end()..].chars().next().is_some_and(word)
                {
                    if let Some(t) = self.aliases.get(&m.as_str().to_lowercase()) {
                        return t.clone();
                    }
                }
                m.as_str().to_owned()
            })
            .into_owned()
    }
}
// Ephemeral vocabulary lives only in this decoder. Keep the two budgets
// separate so that a large Start menu cannot crowd out corrections.
fn session_names(dict: &Dictionary, p: &Profile) -> (Profile, Vec<String>, String) {
    let mut profile = p.clone();
    let mut seen = HashSet::new();
    let mut active = Vec::new();
    let mut add = |name: &str| {
        let name = name.trim();
        if active.len() < 32
            && (3..=64).contains(&name.chars().count())
            && name.chars().any(char::is_alphabetic)
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || " -_".contains(c))
            && seen.insert(name.to_lowercase())
        {
            active.push(name.to_owned())
        }
    };
    if p.enabled && p.window_title {
        for name in p.heading.split_whitespace().take(16) {
            if name
                .chars()
                .any(|c| c.is_ascii_alphabetic() || c.is_ascii_digit())
            {
                add(name);
            }
        }
    }
    for name in dict.personal.iter().take(12) {
        add(name)
    }
    if p.enabled {
        for name in p.candidates.iter().take(6) {
            add(name)
        }
        let mut recent: Vec<_> = p
            .learned
            .iter()
            .take(128)
            .filter(|r| {
                r.to.chars()
                    .any(|c| c.is_ascii_alphabetic() || c.is_ascii_digit())
            })
            .collect();
        recent.sort_by_key(|r| std::cmp::Reverse(r.hits.min(5).max(1)));
        for r in recent.into_iter().take(12) {
            add(&r.to)
        }
        for name in &p.candidates {
            add(name)
        }
        profile.common.clone_from(&dict.common);
        profile
            .candidates
            .splice(..0, dict.personal.iter().take(16).cloned());
    }
    for name in &dict.personal {
        add(name)
    }
    let primary = active.join(", ");
    for i in 0..active.len().min(16) {
        if !active[i].is_ascii() {
            continue;
        }
        for phon in crate::context::pronunciations(&active[i])
            .into_iter()
            .take(2)
        {
            if phon.chars().count() >= 4 && seen.insert(phon.clone()) {
                active.push(phon)
            }
        }
    }
    (profile, active, primary)
}
pub enum Engine {
    Tiny(Box<Models>),
    Giga(Box<Giga>),
}
impl Engine {
    pub fn tiny(weights: &Path, dir: &Path, threads: usize) -> Result<Self> {
        let mut m =
            Models::load_file(weights, dir.join("silero_vad.onnx")).map_err(|s| anyhow!(s))?;
        m.set_threads(threads);
        Ok(Self::Tiny(Box::new(m)))
    }

    pub fn load(path: &Path, id: &str, threads: usize, runtime: &Path) -> Result<Self> {
        match id {
            "tiny" => Self::tiny(&path.join("main.tzf"), path, threads),
            "giga" => Ok(Self::Giga(Box::new(Giga::load(path, threads, runtime)?))),
            _ => Err(anyhow!("Неизвестная модель")),
        }
    }
    pub fn configured<'a>(
        &'a mut self,
        dict: &'a Dictionary,
        live: bool,
        profile: &Profile,
    ) -> Result<Decoder<'a>> {
        let (profile, hints, primary) = session_names(dict, profile);
        // A TinyASR pack can serve several languages. Select the language for
        // this job, including any second pass over an uncertain name.
        let language = profile.speech_language.as_str();
        let ctx = [(primary.as_str(), 4.0), (dict.hints.as_str(), 2.0)];
        let mut verifier = None;
        let inner = match (self, live) {
            (Engine::Tiny(m), true) => {
                let clock = Instant::now();
                let mut s = tinyasr::Session::new(
                    m,
                    language,
                    tinyasr::Options {
                        low_cpu: true,
                        beam: 4,
                        clock: Some(Box::new(move || clock.elapsed().as_secs_f64())),
                        ..Default::default()
                    },
                )
                .map_err(|e| anyhow!(e))?;
                s.set_context(&ctx, 1.3);
                verifier = Some(&**m);
                Inner::Live(Box::new(s))
            }
            (Engine::Tiny(m), false) => {
                let mut f = tinyasr::Transcription::new(m, language, 4).map_err(|e| anyhow!(e))?;
                f.set_context(&ctx, 1.3);
                verifier = Some(&**m);
                Inner::File(Box::new(f))
            }
            (Engine::Giga(net), _) => {
                let mut phrases = Phrases::default();
                phrases.set_hints(net, &hints);
                phrases.set_language(language);
                Inner::Giga(net, phrases, live)
            }
        };
        Ok(Decoder {
            inner,
            dict,
            context: Context::new(&profile),
            recent: Recent {
                model: verifier,
                language: language.to_owned(),
                pcm: vec![],
                origin: 0,
            },
        })
    }
}
enum Inner<'a> {
    Live(Box<tinyasr::Session<'a>>),
    File(Box<tinyasr::Transcription<'a>>),
    Giga(&'a mut Giga, Phrases, bool),
}
pub struct Decoder<'a> {
    inner: Inner<'a>,
    dict: &'a Dictionary,
    pub context: Context,
    recent: Recent<'a>,
}
// A bounded audio window for acoustic verification. The live and file
// recognizers share their loaded weights with the verifier.
struct Recent<'a> {
    model: Option<&'a Models>,
    language: String,
    pcm: Vec<f32>,
    origin: usize,
}
impl Recent<'_> {
    fn push(&mut self, chunk: &[f32]) {
        if self.model.is_none() {
            return;
        }
        self.pcm.extend_from_slice(chunk);
        if self.pcm.len() > RATE * 40 {
            let drop = self.pcm.len() - RATE * 32;
            self.pcm.drain(..drop);
            self.origin += drop;
        }
    }
    fn refine(&self, ctx: &mut Context, words: Vec<Word>) -> String {
        if !ctx.enabled() {
            return render(words);
        }
        let mut marks = Vec::with_capacity(words.len() + 1);
        let mut text = String::new();
        let mut last = 0;
        for w in words {
            if !w.join && !text.is_empty() {
                text.push(' ')
            }
            marks.push((text.len(), (w.start * RATE as f32) as usize));
            last = (w.end * RATE as f32) as usize;
            text.push_str(&w.text)
        }
        marks.push((text.len(), last));
        ctx.refine(text, &marks, |b, e, name| {
            let clip = self.pcm.get(
                b.checked_sub(self.origin)?..e.checked_sub(self.origin)?.min(self.pcm.len()),
            )?;
            if clip.len() < RATE / 5 {
                return None;
            }
            let mut check = tinyasr::Transcription::new(self.model?, &self.language, 4).ok()?;
            if !name.is_empty() {
                check.set_context_phrases(&[name], 1.3);
            }
            check.push(clip);
            check.finish();
            Some(check.map(render).collect::<Vec<_>>().join(" "))
        })
    }
}

fn render(words: Vec<Word>) -> String {
    let mut s = String::new();
    for w in words {
        if !w.join && !s.is_empty() {
            s.push(' ')
        }
        s.push_str(&w.text)
    }
    s
}
impl Decoder<'_> {
    pub fn feed(
        &mut self,
        chunk: &[f32],
        end: bool,
        output: impl FnMut(String, bool),
    ) -> Result<()> {
        self.feed_metered(chunk, end, output, |_, _| {})
    }
    pub fn feed_metered(
        &mut self,
        chunk: &[f32],
        end: bool,
        mut output: impl FnMut(String, bool),
        mut meter: impl FnMut(&[f32], usize),
    ) -> Result<()> {
        let mut emit = |s: String, stable| output(self.dict.correct(&s), stable);
        if self.context.enabled() {
            self.recent.push(chunk);
        }
        match &mut self.inner {
            Inner::Live(s) => {
                let events = if end { s.finish() } else { s.push(chunk) };
                for event in events {
                    match event {
                        Event::Commit(w) => emit(self.recent.refine(&mut self.context, w), true),
                        Event::Partial { mut open, tail } => {
                            open.extend(tail);
                            emit(render(open), false)
                        }
                        _ => {}
                    }
                }
            }
            Inner::File(f) => {
                if end {
                    f.finish()
                } else {
                    meter(chunk, 0);
                    f.push(chunk)
                }
                for w in f.by_ref() {
                    emit(self.recent.refine(&mut self.context, w), true)
                }
            }
            Inner::Giga(net, p, live) => {
                p.push(net, chunk, *live, end, &mut self.context, &mut emit, meter)?
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speech_language_is_optional_and_independent_of_correction() {
        let d = Dictionary::new("", false).unwrap();
        let old: Profile = serde_json::from_str("{}").unwrap();
        assert_eq!(old.speech_language, "ru");
        let english: Profile =
            serde_json::from_str(r#"{"speechLanguage":"en","enabled":false}"#).unwrap();
        let (profile, _, _) = session_names(&d, &english);
        assert_eq!(profile.speech_language, "en");
    }

    #[test]
    fn bounded_and_local() {
        let d = Dictionary::new("Marlo", false).unwrap();
        let p = Profile {
            heading: "Quazarix — Draft".into(),
            window_title: true,
            candidates: (0..100).map(|k| format!("Tool{k}")).collect(),
            learned: vec![crate::context::Change {
                from: "неоро".into(),
                to: "Neoro".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let (_, v, primary) = session_names(&d, &p);
        assert!(v.len() <= 64 && primary.split(", ").count() <= 32);
        for expected in ["Quazarix", "Marlo", "Neoro"] {
            assert!(v.iter().any(|s| s == expected));
        }
        assert!(!v.iter().any(|s| s == "Tool99"));
        let (_, _, empty) = session_names(
            &d,
            &Profile {
                enabled: false,
                ..p
            },
        );
        assert_eq!(empty, "Marlo");
    }
    #[test]
    fn alias_boundaries() {
        let d = Dictionary::new("Company = Вай фай", true).unwrap();
        assert_eq!(
            d.correct("си плюс плюс, PowerShell и Вай фай"),
            "C++, PowerShell и Company"
        );
        assert_eq!(
            d.correct("Я ищу какую-то телеграмму."),
            "Я ищу какую-то телеграмму."
        );
        assert_eq!(d.correct("пауэр шелл и веб джи эл"), "PowerShell и WebGL");
        assert_eq!(
            Dictionary::new("", false).unwrap().correct("пауэр шелл"),
            "пауэр шелл"
        );
    }
    #[test]
    fn spelling() {
        let d = Dictionary::new("Сона = со н а,сона\nQubix = кубикс", true).unwrap();
        assert_eq!(
            d.correct("чат GPT, чат джипити. кубикс? Сона, докеризация"),
            "ChatGPT, ChatGPT. Qubix? Сона, докеризация"
        );
        assert_eq!(
            Dictionary::new("", false).unwrap().correct("чат GPT"),
            "чат GPT"
        );
    }
}
