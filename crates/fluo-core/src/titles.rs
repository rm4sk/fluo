//! Folder cleanup and similarity scoring shared by game discovery and VNDB matching.
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};
use unicode_normalization::UnicodeNormalization;

static BRACKETS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\([^)]*\)|\{[^}]*\}|【[^】]*】").unwrap());
static VERSIONS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(v|ver|version)\s?\d+([._]\d+)*[a-z]?\b").unwrap());
static TAGS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
    r"(?i)\b(eng|english|rus|russian|jp|jap|japanese|uncensored|censored|patched|patch|steam|gog|repack|",
    r"portable|r18|18\+|fullversion|full|complete|edition|dlc|installer|x64|x86|win|windows|translated|mtl|fix)\b"
)).unwrap()
});
static NONSPACING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Mn}").unwrap());
static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{Nd}]+").unwrap());

pub fn clean_folder_name(folder: &str) -> String {
    let untagged = BRACKETS.replace_all(folder, " ");
    let text = VERSIONS
        .replace_all(&untagged, " ")
        .replace(['_', '.'], " ");
    let mut expanded = String::new();
    let mut lower = false;
    for ch in text.chars() {
        if lower && ch.is_uppercase() {
            expanded.push(' ');
        }
        lower = ch.is_lowercase() && ch.is_alphabetic();
        expanded.push(ch);
    }
    let text = VERSIONS.replace_all(&expanded, " ");
    let result = TAGS
        .replace_all(&text, " ")
        .replace(" - ", " ")
        .trim_matches([' ', '-', '+', '~'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if result.is_empty() {
        folder.trim().to_owned()
    } else {
        result
    }
}

pub fn normalize(s: &str) -> String {
    let decomposed = s.nfkd().collect::<String>();
    let letters = NONSPACING.replace_all(&decomposed, "");
    SEPARATOR.replace_all(&letters, " ").trim().to_lowercase()
}

fn parts<'a>(tokens: &HashSet<&'a str>) -> HashSet<&'a str> {
    tokens
        .iter()
        .copied()
        .filter(|s| {
            s.chars().all(char::is_numeric)
                || matches!(
                    *s,
                    "ii" | "iii" | "iv" | "v" | "vi" | "vii" | "viii" | "ix" | "x"
                )
        })
        .collect()
}

pub fn similarity(a: &str, b: &str) -> f64 {
    let left = normalize(a);
    let right = normalize(b);
    if left.is_empty() || right.is_empty() {
        return 0.;
    }
    if left == right {
        return 1.;
    }
    let ca = left.replace(' ', "");
    let cb = right.replace(' ', "");
    if ca == cb {
        return 0.99;
    }
    let n = ca.chars().count();
    let m = cb.chars().count();
    let longest = n.max(m) as f64;
    let edit = 1. - strsim::levenshtein(&ca, &cb) as f64 / longest;
    let ta = left.split_whitespace().collect::<HashSet<_>>();
    let tb = right.split_whitespace().collect::<HashSet<_>>();
    let jaccard = ta.intersection(&tb).count() as f64 / ta.union(&tb).count() as f64;
    let mut score = edit.max(jaccard * 0.95);
    if n.min(m) >= 4 && (ca.contains(&cb) || cb.contains(&ca)) {
        score = score.max(0.75 + 0.2 * n.min(m) as f64 / longest);
    }
    if parts(&ta) != parts(&tb) {
        score -= 0.15;
    }
    score.max(0.)
}
