//! Sparse, session-local prefix bias for the greedy RNN-T. Each prefix
//! is a node regardless of how its spelling was split into model pieces.
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Hints {
    nodes: Vec<Node>,
}

#[derive(Default)]
struct Node {
    depth: usize,
    edges: Vec<(usize, usize)>,
}

impl Hints {
    pub fn compile<'a>(vocab: &[String], phrases: impl IntoIterator<Item = &'a str>) -> Self {
        let mut phrases = phrases
            .into_iter()
            .take(64)
            .filter(|s| {
                s.len() <= 256
                    && s.chars().count() <= 80
                    && s.chars().filter(|c| c.is_alphanumeric()).count() >= 3
            })
            .peekable();
        if phrases.peek().is_none() {
            return Self::default();
        }
        // Exclude <unk> and <blk>. Reject entire unencodable strings so
        // they do not leave dangling, misleading prefixes in the graph.
        let ids: HashMap<_, _> = vocab
            .iter()
            .enumerate()
            .take(1024)
            .skip(1)
            .map(|(i, piece)| (piece.as_str(), i))
            .collect();
        let longest = ids.keys().map(|s| s.len()).max().unwrap_or(0);
        let mut nodes = vec![Node::default()];
        let mut prefixes = HashMap::from([(String::new(), 0usize)]);
        for phrase in phrases {
            let spelling = format!(
                " {}",
                phrase.split_whitespace().collect::<Vec<_>>().join(" ")
            );
            if !spelling
                .char_indices()
                .all(|(i, c)| ids.contains_key(&spelling[i..i + c.len_utf8()]))
            {
                continue;
            }
            let mut depth = 0;
            for (i, c) in spelling.char_indices() {
                let prefix = &spelling[..i + c.len_utf8()];
                depth += usize::from(c.is_alphanumeric());
                if prefixes.contains_key(prefix) {
                    continue;
                }
                let dest = nodes.len();
                for (j, _) in prefix.char_indices().rev() {
                    if prefix.len() - j > longest {
                        break;
                    }
                    if let Some(&id) = ids.get(&prefix[j..]) {
                        nodes[prefixes[&prefix[..j]]].edges.push((id, dest));
                    }
                }
                nodes.push(Node {
                    depth,
                    edges: Vec::new(),
                });
                prefixes.insert(prefix.to_owned(), dest);
            }
        }
        if nodes.len() == 1 {
            Self::default()
        } else {
            Self { nodes }
        }
    }

    // Called only for non-blank emissions. Never create or remove a
    // word boundary. Any unrelated continuation drops the prefix.
    pub fn choose(
        &self,
        state: &mut usize,
        vocab: &[String],
        scores: &[f32; 1025],
        raw: usize,
        first: bool,
    ) -> usize {
        if self.nodes.is_empty() {
            return raw;
        }
        let word_start = vocab[raw].starts_with(' ');
        if !word_start && first {
            // Node 1 is the implicit leading SentencePiece space.
            *state = 1;
        }
        let current = *state;
        *state = 0;
        if current == 0 && !word_start {
            return raw;
        }
        let mut best = raw;
        let mut high = scores[raw];
        let can_change = vocab[raw]
            .trim_start()
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric);
        // Match a continuation first, then allow a new word to restart.
        let paths = if current != 0 && word_start { 2 } else { 1 };
        for &idx in &[current, 0][..paths] {
            let node = &self.nodes[idx];
            // The score difference is a log probability ratio. Require
            // nearly tied scores at onset, then relax after more evidence.
            let margin = match node.depth {
                0 => 0.18,
                1 => 0.35,
                2 => 0.70,
                _ => 1.10,
            };
            for &(id, dest) in &node.edges {
                if id == raw {
                    *state = dest;
                    return raw;
                }
                let score = scores[id] + margin;
                if !can_change
                    || !score.is_finite()
                    || score <= high
                    || vocab[id].starts_with(' ') != word_start
                {
                    continue;
                }
                let Some(c) = vocab[id].trim_start().chars().next() else {
                    continue;
                };
                if !c.is_alphanumeric() || (node.depth == 0 && !c.is_ascii()) {
                    continue;
                }
                high = score;
                best = id;
                *state = dest;
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vocab() -> Vec<String> {
        // Only the pieces exercised in these examples. No model download needed.
        [
            "<unk>", " M", "ar", " ", "M", "a", "r", "b", "l", " М", "а", "р", "л", "я", "и", "i",
            "o", " B", "?", "x", "y", "B", "М", "n", " R",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    // Controlled raw score gaps and alternative tokenizations.
    fn pick(v: &[String], h: &Hints, before: &[&str], raw: &str, other: &str, gap: f32) -> String {
        let id = |s: &str| v.iter().position(|p| p == s).unwrap();
        let mut state = 0;
        let mut scores = [-100.; 1025];
        for (i, p) in before.iter().enumerate() {
            let token = id(p);
            scores[token] = 0.;
            assert_eq!(h.choose(&mut state, v, &scores, token, i == 0), token);
            scores[token] = -100.;
        }
        scores[id(raw)] = 0.;
        scores[id(other)] = -gap;
        v[h.choose(&mut state, v, &scores, id(raw), before.is_empty())].clone()
    }

    #[test]
    fn accepts_equivalent_tokenizations() {
        let v = vocab();
        let h = Hints::compile(&v, ["Marlo", "Марли", "Marlin"]);
        for path in [&[" M", "ar"][..], &[" ", "M", "a", "r"], &["M", "ar"]] {
            assert_eq!(pick(&v, &h, path, "b", "l", 0.9), "l");
        }
        assert_eq!(pick(&v, &h, &[" М", "а", "р", "л"], "я", "и", 0.6), "и");
        assert_eq!(pick(&v, &h, &[" M", "ar", "l"], "i", "o", 0.1), "i");
    }

    #[test]
    fn honors_confidence_boundaries_and_reset() {
        let v = vocab();
        let h = Hints::compile(&v, ["Marlo", "Marlo", "Marlo Bay"]);
        assert_eq!(pick(&v, &h, &[], " B", " M", 0.1), " M");
        assert_eq!(pick(&v, &h, &[], " B", " M", 0.3), " B");
        assert_eq!(pick(&v, &h, &[" M", "ar"], "b", "l", 1.3), "b");
        assert_eq!(pick(&v, &h, &[" M", "ar"], " B", "l", 0.01), " B");
        assert_eq!(pick(&v, &h, &[" M", "ar"], "?", "l", 0.01), "?");
        assert_eq!(pick(&v, &h, &[" M", "ar", "x"], "b", "l", 0.01), "b");
        assert_eq!(pick(&v, &h, &[" M", "ar", "l", "o"], " R", " B", 0.5), " B");
    }

    #[test]
    fn ignores_neutral_and_unrepresentable_hints() {
        let v = vocab();
        for phrase in ["", "ab", "Marlo🦊"] {
            let h = Hints::compile(&v, [phrase]);
            assert!(h.nodes.is_empty());
            assert_eq!(pick(&v, &h, &[" M", "ar"], "b", "l", 0.01), "b");
        }
    }
}
