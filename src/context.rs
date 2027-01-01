//! Per-utterance spelling context. A second decode is evidence for one name,
//! never a replacement for the original sentence.
use regex::Regex;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;
#[path = "context/phonetics.rs"]
mod phonetics;
use phonetics::key;
pub use phonetics::pronunciations;
const LIMIT: usize = 32;
pub const RATE: usize = 16000;
pub type Mark = (usize, usize); // UTF-8 start and sample offset
static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{L}\d]+(?:[-_][\p{L}\d]+)*").unwrap());

#[derive(Clone, Deserialize, Debug, Default)]
pub struct Change {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub hits: u32,
    #[serde(default)]
    pub cues: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpeechLanguage {
    #[default]
    Ru,
    En,
}

impl SpeechLanguage {
    pub fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    pub speech_language: SpeechLanguage,
    pub enabled: bool,
    pub window_title: bool,
    pub learned: Vec<Change>,
    #[serde(skip)]
    pub heading: String,
    #[serde(skip)]
    pub candidates: Vec<String>,
    #[serde(skip)]
    pub common: Vec<String>,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            speech_language: SpeechLanguage::Ru,
            enabled: true,
            window_title: false,
            learned: vec![],
            heading: String::new(),
            candidates: vec![],
            common: vec![],
        }
    }
}
fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 48
        && s.split_whitespace().count() <= 3
        && s.chars().any(char::is_alphabetic)
        && s.chars()
            .all(|c| c.is_alphabetic() || c.is_ascii_digit() || " -_".contains(c))
        && s.chars().filter(char::is_ascii_digit).count() <= 4
}
fn near(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let mut x = a.chars().peekable();
    let mut y = b.chars().peekable();
    let n = a.chars().count();
    let m = b.chars().count();
    if n.min(m) < 5 || n.abs_diff(m) > 1 || x.peek() != y.peek() {
        return false;
    }
    let mut diff = 0;
    while x.peek().is_some() || y.peek().is_some() {
        if x.peek() == y.peek() {
            x.next();
            y.next();
            continue;
        }
        diff += 1;
        if diff > 1 {
            return false;
        }
        if n >= m {
            x.next();
        }
        if m >= n {
            y.next();
        }
    }
    true
}
fn distinctive(s: &str) -> bool {
    valid(s)
        && s.chars().count() >= 3
        && (s.chars().any(|c| c.is_ascii_alphabetic())
            || s.chars()
                .skip(1)
                .any(|c| c.is_uppercase() || c.is_ascii_digit()))
}
fn suspicious(s: &str) -> bool {
    let letters = s.chars().filter(|ch| ch.is_alphabetic()).count();
    let latin = s.chars().filter(char::is_ascii_alphabetic).count();
    letters >= 3
        && (latin > 0 && latin < letters
            || s.chars().filter(|ch| ch.is_uppercase()).count() == letters)
}
fn window(marks: &[Mark], left: usize, right: usize) -> Option<(usize, usize)> {
    let j = marks
        .partition_point(|(offset, _)| *offset <= left)
        .checked_sub(1)?;
    let start = marks[j].1;
    let finish = marks
        .iter()
        .skip(j + 1)
        .find(|(offset, _)| *offset >= right)
        .map_or(start + RATE, |p| p.1);
    (finish >= start).then_some((start, finish.min(start + 2 * RATE) + RATE / 2))
}
struct Rule {
    src: Vec<String>,
    value: String,
    cues: Vec<String>,
    hits: u32,
}
struct Candidate {
    sound: String,
    value: String,
    lower: String,
    active: bool,
}
#[derive(Default)]
pub struct Context {
    enabled: bool,
    rules: Vec<Rule>,
    names: Vec<Candidate>,
    by_sound: HashMap<String, Vec<usize>>,
    by_spelling: HashMap<String, usize>,
    // The pronouncing index is built once. Session entries are bounded
    // independently and never evict a user correction or an explicit hint.
    session_count: usize,
    pub checks: u32,
    pub applied: u32,
    next_sample: usize,
}
// These are ordinary Russian context stems, never substitutions. They
// influence only an independently matched name in this same sentence.
#[rustfmt::skip]
const TECH: &[&str] = &[
    "приложен", "сервис", "сайт", "форум", "сервер", "установ", "браузер",
    "скача", "обновл", "модел", "нейросет", "ассистент", "программ", "промпт",
    "нейронк", "редактор", "плагин", "проект", "репозитор", "верси", "ссылк",
    "платформ", "разработ", "чат", "интерфейс", "загруз", "вкладк", "авторизац",
    "домен", "запрос", "аккаунт", "авториз", "онлайн", "подписк", "парол",
    "расширен", "виджет", "хостинг", "облачн", "токен", "драйвер", "интеграц",
    "коммит", "пакетн", "скрипт", "библиотек", "фреймворк", "депло", "компил",
    "отлад", "терминал", "кодинг", "бэкенд", "фронтенд", "исходник", "функци",
    "макет", "дизайн", "рендер", "анимац", "шрифт", "логотип", "прототип",
    "экспорт", "импорт", "файл", "изображен", "текстур", "документ", "презентац",
    "мессендж", "сообщени", "канал", "уведомлен", "переписк", "звонок", "созвон",
    "конференц", "комментар", "воркспейс", "трекер", "доске", "совместн", "задач"
];
fn technical(word: &str) -> bool {
    TECH.iter().any(|stem| word.starts_with(stem))
        || matches!(
            word,
            "api"
                | "ии"
                | "sdk"
                | "ai"
                | "бот"
                | "бота"
                | "ботом"
                | "код"
                | "кода"
                | "коде"
                | "кодом"
                | "ide"
                | "3d"
                | "баг"
                | "сборка"
                | "сборку"
                | "доступ"
        )
}
// A preposition by itself is not evidence. In an active window, use the
// action that governs it, e.g. "написал коллеге в …" or "работаю над …".
fn action<'a>(prep: &str, mut nearby: impl Iterator<Item = &'a str>) -> bool {
    matches!(
        prep,
        "в" | "на" | "из" | "для" | "через" | "у" | "по" | "с" | "над" | "к" | "от"
    ) && nearby.any(|w| {
        [
            "отправ",
            "откро",
            "откры",
            "переш",
            "зайд",
            "зайти",
            "напиш",
            "напис",
            "скин",
            "работа",
            "обсуд",
            "перенес",
            "расшар",
            "подел",
            "сохран",
            "пиш",
            "ответ",
            "запуст",
            "спрос",
            "зарегистр",
            "подключ",
            "рису",
            "созда",
            "создай",
            "публику",
            "посмотр",
            "провер",
            "подпиш",
            "размест",
            "переключ",
            "загруз",
            "прочит",
        ]
        .iter()
        .any(|stem| w.starts_with(stem))
    })
}
fn component(s: &str) -> bool {
    valid(s) || s.len() <= 4 && s.bytes().all(|d| d.is_ascii_digit())
}
fn patterned(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_digit())
        || (s.chars().any(|c| c.is_lowercase()) && s.chars().skip(1).any(|c| c.is_uppercase()))
}
fn title_word(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_uppercase())
        && chars.clone().count() > 1
        && chars.all(char::is_lowercase)
}
// A consonant-final borrowed name may have a Russian case ending.
// Only remove the ending required by an adjacent preposition. The caller
// still needs the same positive topic/learning evidence as the base form.
fn uninflect<'a>(prep: &str, sound: &'a str) -> Option<&'a str> {
    let ending = match prep {
        "для" | "от" | "из" | "у" | "без" => "а",
        "в" | "на" | "о" => "е",
        "с" | "под" | "над" => "ом",
        "к" | "по" => "у",
        _ => return None,
    };
    sound.strip_suffix(ending).filter(|s| {
        s.chars().count() >= 4
            && s.chars()
                .last()
                .is_some_and(|c| "бвгджзклмнпрстфхцчшщ".contains(c))
    })
}
// Limit evidence to nearby words in this sentence. A technical sentence
// followed by an unrelated ordinary sentence must not leak its topic.
fn local<'a>(
    raw: &str,
    spans: &[regex::Match<'_>],
    words: &'a [String],
    i: usize,
    end: usize,
) -> impl Iterator<Item = &'a str> + Clone {
    let break_at =
        |j: usize| raw[spans[j - 1].end()..spans[j].start()].contains(['.', '!', '?', ';', '\n']);
    let mut left = i;
    let mut right = end;
    while left > i.saturating_sub(4) && !break_at(left) {
        left -= 1;
    }
    while right < (end + 4).min(words.len()) && !break_at(right) {
        right += 1;
    }
    words[left..i]
        .iter()
        .chain(words[end..right].iter())
        .map(String::as_str)
}
impl Rule {
    fn allows<'a>(
        &self,
        mut nearby: impl Iterator<Item = &'a str> + Clone,
        source: &str,
        person: bool,
        command: bool,
    ) -> bool {
        if self.value.to_lowercase() == source.to_lowercase() {
            return true;
        }
        if person && self.value.is_ascii() {
            return false;
        }
        let related = nearby.clone().any(|w| self.cues.iter().any(|c| c == w));
        if related {
            return true;
        }
        // A single correction transfers to a new technical context. In an
        // unrelated context only a distinctive spelling earns that shortcut.
        let regular = self.src.len() == 1 && !suspicious(source) && !patterned(source);
        if !regular {
            return true;
        }
        if !self.value.is_ascii() {
            return self.cues.is_empty() || self.hits >= 2;
        }
        if patterned(&self.value)
            && (self.cues.is_empty() || self.hits >= 2)
            && source.chars().count() >= 5
        {
            return true;
        }
        command || nearby.any(technical)
    }
}
impl Context {
    pub fn new(p: &Profile) -> Self {
        if !p.enabled {
            return Self::default();
        }
        let mut ctx = Self {
            enabled: true,
            ..Self::default()
        };
        if p.window_title {
            for m in WORD.find_iter(&p.heading).take(16) {
                ctx.remember(m.as_str(), true);
            }
        }
        for x in p.candidates.iter().take(64) {
            ctx.remember(x, true);
        }
        for r in p.learned.iter().take(128) {
            if !valid(&r.from) || !valid(&r.to) || r.from == r.to {
                continue;
            }
            let src: Vec<_> = r.from.split_whitespace().map(str::to_lowercase).collect();
            if src.is_empty() {
                continue;
            }
            let cues = r
                .cues
                .iter()
                .take(12)
                .filter(|c| valid(c) && c.chars().count() >= 3)
                .map(|w| w.to_lowercase())
                .collect();
            ctx.rules.push(Rule {
                src,
                value: r.to.clone(),
                cues,
                hits: r.hits,
            });
            ctx.remember(&r.to, r.hits >= 2);
        }
        for x in p.common.iter().take(128) {
            ctx.remember(x, false);
        }
        ctx.rules.sort_by_key(|r| std::cmp::Reverse(r.src.len()));
        ctx
    }
    fn remember(&mut self, value: &str, active: bool) -> bool {
        if !distinctive(value) {
            return false;
        }
        let lower = value.to_lowercase();
        if let Some(old) = self.names.iter_mut().find(|p| p.lower == lower) {
            old.active |= active;
            return false;
        }
        let sound = key(value);
        let id = self.names.len();
        if value.bytes().all(|c| c.is_ascii_alphanumeric()) {
            self.by_spelling.insert(lower.clone(), id);
        }
        let mut index = |k: String| {
            if k.chars().count() < 3 {
                return;
            }
            let ids = self.by_sound.entry(k).or_default();
            if ids.last() != Some(&id) {
                ids.push(id)
            }
        };
        index(sound.clone());
        for v in pronunciations(value) {
            index(key(&v))
        }
        self.names.push(Candidate {
            sound,
            value: value.to_owned(),
            lower,
            active,
        });
        true
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    // Fuzzy retrieval is never sufficient. Limit it to a short list of
    // active/session names and require acoustic confirmation in refine().
    fn fuzzy(&self, sound: &str) -> Option<&Candidate> {
        let mut names = self
            .names
            .iter()
            .filter(|n| n.active && near(&n.sound, sound));
        let best = names.next()?;
        names.next().is_none().then_some(best)
    }
    pub fn refine(
        &mut self,
        raw: String,
        marks: &[Mark],
        mut listen: impl FnMut(usize, usize, &str) -> Option<String>,
    ) -> String {
        if !self.enabled || raw.is_empty() {
            return raw;
        }
        let words: Vec<_> = WORD.find_iter(&raw).collect();
        let lower: Vec<_> = words.iter().map(|w| w.as_str().to_lowercase()).collect();
        let sounds: Vec<_> = lower.iter().map(|w| key(w)).collect();
        let mut result = String::with_capacity(raw.len());
        let (mut i, mut cursor) = (0, 0);
        let mut checked = false;
        while i < words.len() {
            let w = words[i];
            let mut end = i + 1;
            let mut choice = None;
            let source = w.as_str();
            let adjacent = i > 0 && raw[words[i - 1].end()..w.start()].trim().is_empty();
            let command = adjacent
                && (matches!(lower[i - 1].as_str(), "открой" | "запусти")
                    || (i >= 2
                        && lower[i - 1] == "у"
                        && lower[i - 2] == "спроси"
                        && raw[words[i - 2].end()..words[i - 1].start()]
                            .trim()
                            .is_empty()));
            let person = title_word(source)
                && words.get(end).is_some_and(|v| {
                    !v.as_str().is_ascii()
                        && title_word(v.as_str())
                        && raw[w.end()..v.start()].trim().is_empty()
                });
            if let Some(r) = self.rules.iter().find(|r| {
                let stop = i + r.src.len();
                stop <= words.len()
                    && lower[i..stop] == r.src
                    && raw[w.start()..words[stop - 1].end()]
                        .chars()
                        .all(|c| c.is_alphanumeric() || " -_".contains(c))
            }) {
                let stop = i + r.src.len();
                let nearby = local(&raw, &words, &lower, i, stop);
                if r.allows(
                    nearby.clone(),
                    &raw[w.start()..words[stop - 1].end()],
                    person,
                    command || (adjacent && action(&lower[i - 1], nearby)),
                ) {
                    end = stop;
                    choice = Some(r.value.clone());
                }
            } else if component(source) {
                let sound = &sounds[i];
                let mut joined = String::new();
                let mut spelled = String::new();
                let mut literal = None;
                let mut best = None;
                // Prefer a complete spoken acronym to a prefix. Never cross
                // commas, sentence boundaries or a clause break.
                for j in i..(i + 6).min(words.len()) {
                    if j > i
                        && (!raw[words[j - 1].end()..words[j].start()].trim().is_empty()
                            || !component(words[j].as_str()))
                    {
                        break;
                    }
                    joined.push_str(&sounds[j]);
                    if joined.len() > 96 {
                        break;
                    }
                    if let Some(ids) = self.by_sound.get(&joined) {
                        best = Some((ids, j + 1));
                    }
                    if source.is_ascii() {
                        spelled.push_str(&lower[j]);
                        if let Some(&id) = self.by_spelling.get(&spelled) {
                            literal = Some((id, j + 1));
                        }
                    }
                }
                if best.is_none() && adjacent && !source.is_ascii() {
                    if let Some(stem) = uninflect(&lower[i - 1], sound) {
                        best = self.by_sound.get(stem).map(|ids| (ids, i + 1));
                    }
                }
                let candidate = match best {
                    _ if literal.is_some_and(|(_, stop)| best.is_none_or(|(_, b)| stop >= b)) => {
                        let (id, stop) = literal.unwrap();
                        Some((&self.names[id], stop, true))
                    }
                    _ if person && best.is_none_or(|(_, stop)| stop == i + 1) => None,
                    Some((ids, stop)) if ids.len() == 1 => Some((&self.names[ids[0]], stop, true)),
                    Some(_) => None, // Homophones. Do not privilege insertion order.
                    None if sound.chars().count() >= 5 && !checked && !marks.is_empty() => {
                        self.fuzzy(sound).map(|p| (p, i + 1, false))
                    }
                    None => None,
                };
                let mut verify = None;
                if let Some((name, stop, exact)) = candidate {
                    let spoken = &raw[w.start()..words[stop - 1].end()];
                    let nearby = local(&raw, &words, &lower, i, stop);
                    let topic = nearby.clone().any(technical)
                        || command
                        || (name.active && adjacent && action(&lower[i - 1], nearby.clone()));
                    let learned = self.rules.iter().any(|r| {
                        r.value == name.value
                            && nearby.clone().any(|w| r.cues.iter().any(|x| x == w))
                    });
                    let compound = stop > i + 1;
                    let pronounced =
                        patterned(&name.value) && (name.active || compound || suspicious(spoken));
                    let confident = learned
                        || topic
                        || pronounced
                        || (compound && name.value.bytes().all(|b| b.is_ascii_uppercase()));
                    if literal.is_some_and(|(_, j)| stop == j)
                        || name.lower == spoken.to_lowercase()
                        || (exact
                            && confident
                            && !spoken.is_ascii()
                            && (name.value.is_ascii() || patterned(&name.value)))
                    {
                        end = stop;
                        choice = Some(name.value.clone());
                    } else if !compound
                        && name.active
                        && spoken != name.value
                        && sound.chars().count() >= 4
                        && (confident || spoken.is_ascii() || suspicious(spoken))
                    {
                        verify = Some(name.value.clone());
                    }
                } else if !person && best.is_none() && suspicious(source) {
                    verify = Some(String::new());
                }
                if let Some(hint) = verify.as_deref().filter(|_| !checked) {
                    if let Some((start, finish)) =
                        window(marks, w.start(), w.end()).filter(|p| p.0 >= self.next_sample)
                    {
                        self.next_sample = start + RATE * 6;
                        checked = true;
                        self.checks += 1;
                        if let Some(clip) = listen(start.saturating_sub(RATE / 2), finish, hint) {
                            if !hint.is_empty() {
                                let expected = key(hint);
                                if WORD.find_iter(&clip).any(|v| {
                                    v.as_str().eq_ignore_ascii_case(hint)
                                        || (&expected != sound && key(v.as_str()) == expected)
                                }) {
                                    choice = Some(hint.to_owned());
                                }
                            } else if !source.is_ascii() {
                                let mut matches =
                                    WORD.find_iter(&clip).map(|w| w.as_str()).filter(|t| {
                                        t.is_ascii()
                                            && distinctive(t)
                                            && near(&key(t), sound)
                                            && t.chars()
                                                .skip(1)
                                                .any(|c| c.is_ascii_digit() || c.is_uppercase())
                                    });
                                if let Some(c) = matches.next() {
                                    if matches.next().is_none() {
                                        choice = Some(c.to_owned())
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(name) = choice {
                let stop = words[end - 1].end();
                if raw[w.start()..stop] != name {
                    result.push_str(&raw[cursor..w.start()]);
                    result.push_str(&name);
                    cursor = stop;
                    self.applied += 1;
                }
            }
            i = end;
        }
        result.push_str(&raw[cursor..]);
        // Session-only spelling memory. No transcript or title is persisted.
        for w in WORD.find_iter(&result) {
            if self.session_count == LIMIT {
                break;
            }
            let t = w.as_str();
            if (t.chars().any(char::is_uppercase) || t.chars().any(|c| c.is_ascii_digit()))
                && self.remember(t, true)
            {
                self.session_count += 1;
            }
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn rewrite(ctx: &mut Context, raw: &str) -> String {
        ctx.refine(raw.to_owned(), &[], |_, _, _| {
            panic!("unnecessary decoder pass")
        })
    }

    #[test]
    fn bilingual_numbers_and_letters() {
        let p = Profile {
            candidates: vec!["7RX".into(), "DeltaFox".into(), "BX8".into()],
            ..Profile::default()
        };
        let mut c = Context::new(&p);
        assert_eq!(rewrite(&mut c, "Открой семь эр икс!"), "Открой 7RX!");
        assert_eq!(rewrite(&mut c, "А севен ар икс?"), "А 7RX?");
        assert_eq!(
            rewrite(&mut c, "7 rX, bx 8 и Delta Fox"),
            "7RX, BX8 и DeltaFox"
        );
        assert_eq!(rewrite(&mut c, "7, RX и 8 BX"), "7, RX и 8 BX");
        assert_eq!(rewrite(&mut c, "Дельта Фокс"), "DeltaFox");
        assert_eq!(
            rewrite(&mut c, "дельта фокс, DELTAFOX"),
            "DeltaFox, DeltaFox"
        );
        assert_eq!(rewrite(&mut c, "дельта, фокс"), "дельта, фокс");
        assert!(pronunciations("https://example.test/").is_empty());
        assert_eq!(c.checks, 0);
    }

    #[test]
    fn ordinary_word_is_not_a_brand_even_with_window_title() {
        let p = Profile {
            window_title: true,
            heading: "Blender".into(),
            ..Profile::default()
        };
        let mut c = Context::new(&p);
        assert_eq!(
            rewrite(&mut c, "скачай блендер. Мой блендер на кухне."),
            "скачай Blender. Мой блендер на кухне."
        );
        assert_eq!(
            rewrite(&mut c, "Взял блендер для супа."),
            "Взял блендер для супа."
        );
        assert_eq!(
            rewrite(&mut c, "Налей сок в блендер"),
            "Налей сок в блендер"
        );
        assert_eq!(rewrite(&mut c, "работаю в блендере"), "работаю в Blender");
        assert_eq!(rewrite(&mut c, "рендер в блендере"), "рендер в Blender");
    }

    #[test]
    fn technical_context_across_domains() {
        let p = Profile {
            candidates: vec!["Vektor".into()],
            ..Profile::default()
        };
        let mut c = Context::new(&p);
        for (src, want) in [
            (
                "отправь коллеге через вектор",
                "отправь коллеге через Vektor",
            ),
            ("коммит в вектор", "коммит в Vektor"),
            ("уведомления в векторе", "уведомления в Vektor"),
            ("наш макет в векторе", "наш макет в Vektor"),
            ("вектор движения", "вектор движения"),
            ("новый вектор развития", "новый вектор развития"),
        ] {
            assert_eq!(rewrite(&mut c, src), want);
        }
    }

    #[test]
    fn contextual_edits_and_person_names() {
        let mut p = Profile {
            learned: vec![Change {
                from: "робин".into(),
                to: "Robin".into(),
                hits: 1,
                cues: vec!["Почта".into()],
            }],
            ..Profile::default()
        };
        let mut c = Context::new(&p);
        assert_eq!(rewrite(&mut c, "Почта робин"), "Почта Robin");
        assert_eq!(rewrite(&mut c, "Почта Робин Гуда"), "Почта Робин Гуда");
        assert_eq!(rewrite(&mut c, "модель робин"), "модель Robin");
        assert_eq!(rewrite(&mut c, "приложение робин"), "приложение Robin");
        assert_eq!(rewrite(&mut c, "робин пришёл"), "робин пришёл");
        p.learned[0].hits = 2;
        let mut c = Context::new(&p);
        assert_eq!(rewrite(&mut c, "модель робин"), "модель Robin");
        assert_eq!(rewrite(&mut c, "робин пришёл"), "робин пришёл");
    }

    #[test]
    fn common_words_need_a_local_cue() {
        let mut c = Context::new(&Profile {
            common: vec!["Radar".into()],
            ..Profile::default()
        });
        assert_eq!(rewrite(&mut c, "радар на корабле"), "радар на корабле");
        assert_eq!(rewrite(&mut c, "плагин радар"), "плагин Radar");
        assert_eq!(rewrite(&mut c, "плагин для радара"), "плагин для Radar");
        assert_eq!(rewrite(&mut c, "данные с радара"), "данные с радара");
        assert_eq!(rewrite(&mut c, "радар на корабле"), "радар на корабле");
    }
    #[test]
    fn no_cues() {
        let mut c = Context::new(&Profile::default());
        let t = c.refine("ВКСА".into(), &[(0, 100)], |_, _, hint| {
            assert!(hint.is_empty());
            Some("тут VKSA".into())
        });
        assert_eq!(t, "VKSA");
    }
    #[test]
    fn exact_and_case() {
        let p = Profile {
            learned: vec![Change {
                from: "ней ро".into(),
                to: "Neyro".into(),
                ..Change::default()
            }],
            ..Profile::default()
        };
        let mut c = Context::new(&p);
        assert_eq!(
            c.refine("В ней ро, ней, ро и ней рот.".into(), &[], |_, _, _| None),
            "В Neyro, ней, ро и ней рот."
        );
        assert_eq!(c.refine("neyro!".into(), &[], |_, _, _| None), "Neyro!");
    }
    #[test]
    fn confirmation_only_for_span() {
        let p = Profile {
            heading: "QuantaBox project".into(),
            window_title: true,
            ..Profile::default()
        };
        let mut c = Context::new(&p);
        let t = "Наш Quantaboxx? Да.".to_string();
        let m = [(0, 0), (7, 18000), (19, 34000)];
        assert_eq!(c.refine(t.clone(), &m, |_, _, _| Some("другое".into())), t);
        let mut c = Context::new(&p);
        assert_eq!(
            c.refine(t, &m, |_, _, _| Some("удалено QuantaBox ещё".into())),
            "Наш QuantaBox? Да."
        );
        assert_eq!(c.checks, 1);
    }
    #[test]
    fn disabled_and_conflict() {
        let mut p = Profile {
            heading: "Piksel ПикСел".into(),
            enabled: false,
            window_title: true,
            ..Profile::default()
        };
        let t = "пиксел".to_owned();
        assert_eq!(
            Context::new(&p).refine(t.clone(), &[(0, 0)], |_, _, _| panic!()),
            t
        );
        p.enabled = true;
        assert_eq!(
            Context::new(&p).refine(t.clone(), &[(0, 0)], |_, _, _| panic!()),
            t
        );
    }
}
