//! A bounded spelling-to-sound expansion for Russian dictation. These are
//! retrieval keys, not a pronunciation dictionary or a forced substitution.
const RU_NUM: [&str; 10] = [
    "ноль",
    "один",
    "два",
    "три",
    "четыре",
    "пять",
    "шесть",
    "семь",
    "восемь",
    "девять",
];
const EN_NUM: [&str; 10] = [
    "зиро",
    "уан",
    "ту",
    "три",
    "фор",
    "файв",
    "сикс",
    "севен",
    "эйт",
    "найн",
];
const LETTER: [&str; 26] = [
    "а", "б", "к", "д", "е", "ф", "г", "х", "и", "дж", "к", "л", "м", "н", "о", "п", "к", "р", "с",
    "т", "у", "в", "в", "кс", "и", "з",
];
const EN: [&str; 26] = [
    "эй",
    "би",
    "си",
    "ди",
    "и",
    "эф",
    "джи",
    "эйч",
    "ай",
    "джей",
    "кей",
    "эл",
    "эм",
    "эн",
    "оу",
    "пи",
    "кью",
    "ар",
    "эс",
    "ти",
    "ю",
    "ви",
    "дабл ю",
    "икс",
    "уай",
    "зи",
];
const RU: [&str; 26] = [
    "а",
    "бэ",
    "цэ",
    "дэ",
    "е",
    "эф",
    "гэ",
    "аш",
    "и",
    "джей",
    "ка",
    "эль",
    "эм",
    "эн",
    "о",
    "пэ",
    "ку",
    "эр",
    "эс",
    "тэ",
    "у",
    "вэ",
    "дубль вэ",
    "икс",
    "игрек",
    "зет",
];

fn translit(s: &str, english: bool) -> String {
    let lower = s.to_lowercase();
    let mut rest = lower.as_str();
    let mut out = String::new();
    while !rest.is_empty() {
        let pair = rest.get(..2).unwrap_or("");
        let digraph = match pair {
            "sh" => "ш",
            "ph" => "ф",
            "ch" => "ч",
            "ck" => "к",
            "th" if english => "т",
            "zh" => "ж",
            "qu" if rest.as_bytes().get(2).is_some_and(|c| b"aeiou".contains(c)) => "кв",
            "qu" => "ку",
            "au" | "aw" if english => "о",
            "ai" | "ay" if english => "эй",
            "ee" | "ea" if english => "и",
            "oo" if english => "у",
            "ou" if english => "ау",
            "ow" | "oa" if english => "оу",
            "ew" if english => "ью",
            _ => "",
        };
        if !digraph.is_empty() {
            out.push_str(digraph);
            rest = &rest[2..];
            continue;
        }
        let c = rest.chars().next().unwrap();
        rest = &rest[c.len_utf8()..];
        match c {
            'e' if english
                && rest.is_empty()
                && lower.len() > 3
                && out.chars().any(|c| "аоуыэяюёие".contains(c)) =>
            {
                ()
            }
            'c' if english && rest.starts_with(['e', 'i', 'y']) => out.push('с'),
            'g' if english && rest.starts_with(['e', 'i', 'y']) => out.push_str("дж"),
            'u' if english => out.push('а'),
            'x' if rest.starts_with('x') => (),
            'a'..='z' => out.push_str(LETTER[(c as u8 - b'a') as usize]),
            '-' | '_' | ' ' => (),
            _ => out.push(c),
        }
    }
    out
}

pub(super) fn key(s: &str) -> String {
    let mut prev = '\0';
    let mut out = String::new();
    for c in translit(s, false).chars() {
        let ch = match c {
            'э' | 'ё' => 'е',
            'ы' | 'й' => 'и',
            'ь' | 'ъ' => continue,
            _ => c,
        };
        if ch != prev {
            out.push(ch);
        }
        prev = ch;
    }
    out
}

// Keep runs of digits, words and acronyms separate (also inside camel case).
fn parts(s: &str) -> Vec<&str> {
    let mut groups = Vec::new();
    for piece in s.split([' ', '-', '_']).filter(|p| !p.is_empty()) {
        let mut start = 0;
        let mut prev = None;
        let mut chars = piece.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if prev.is_some_and(|p: char| {
                p.is_ascii_digit() != c.is_ascii_digit()
                    || c.is_ascii_uppercase()
                        && (p.is_ascii_lowercase()
                            || chars.peek().is_some_and(|(_, n)| n.is_ascii_lowercase()))
            }) {
                groups.push(&piece[start..i]);
                start = i;
            }
            prev = Some(c);
        }
        groups.push(&piece[start..]);
    }
    groups
}

/// Hints in priority order, without the original spelling. Long inputs and
/// arbitrary symbols (URLs, paths etc.) are not pronunciation sources.
pub fn pronunciations(s: &str) -> Vec<String> {
    if !super::valid(s) || !s.chars().any(|c| c.is_ascii_alphabetic()) {
        return vec![];
    }
    let groups = parts(s);
    let mut forms = Vec::new();
    let mut push = |v: String| {
        if !v.is_empty() && v.len() <= 160 && !forms.contains(&v) {
            forms.push(v)
        }
    };
    // Generate whole readings; avoid the Cartesian product of pronunciations.
    for (english, alphabet, numbers, join) in [
        (true, 0, 1, true),
        (false, 2, 0, false),
        (true, 1, 1, false),
        (false, 0, 0, false),
        (false, 0, 2, true),
        (false, 0, 1, true),
        (true, 2, 1, false),
        (true, 1, 0, false),
        (true, 0, 0, false),
        (false, 1, 1, false),
        (false, 2, 2, false),
        (true, 0, 2, false),
    ] {
        let mut words = vec![];
        for &g in &groups {
            if g.as_bytes()[0].is_ascii_digit() {
                for d in g.bytes() {
                    let i = (d - b'0') as usize;
                    let digit = match numbers {
                        0 => RU_NUM[i],
                        2 => EN_NUM[i].trim_end_matches('р'),
                        _ => EN_NUM[i],
                    };
                    words.push(digit.to_owned());
                }
            } else if alphabet != 0 && g.len() <= 6 && g.bytes().all(|c| c.is_ascii_uppercase()) {
                let letters = if alphabet == 1 { EN } else { RU };
                for c in g.bytes() {
                    words.push(letters[(c - b'A') as usize].to_owned())
                }
            } else {
                words.push(translit(g, english));
            }
        }
        push(words.join(if join { "" } else { " " }));
    }
    forms
}
