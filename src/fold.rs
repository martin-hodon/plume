//! SEARCHING LOOSELY: letters without their diacritics (`arg` finds `ärg`, `cel` finds `čeľ`), and through welle's
//! separators inside a word, `|` and `_` (`verarg` finds `ver|ärgern`, `aufste` finds `auf_stehen`) -- both in the
//! text and in what is typed. The find bar needs it as a regular expression (GtkSourceView does the searching), the lists
//! (a dictionary's rows, quick open) as a text to compare.

use gtk::glib::{DecompositionKind, Unichar};
use std::collections::HashMap;

/// A letter without its diacritics (`Ä` -> `A`, `ł` -> `l`); any other character itself.
fn base(c: char) -> char {
    match c {
        '\0'..='\u{bf}' => c,
        'ł' => 'l',
        'Ł' => 'L',
        'đ' => 'd',
        'Đ' => 'D',
        'ø' => 'o',
        'Ø' => 'O',
        'ħ' => 'h',
        'Ħ' => 'H',
        // (Latin, Greek, Cyrillic: not Hangul, whose syllables would come apart)
        '\u{c0}'..='\u{1fff}' => c.fully_decompose(DecompositionKind::Canonical).first().copied().unwrap_or(c),
        _ => c,
    }
}

/// A diacritic written as a character of its own, after its letter.
fn is_mark(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

fn is_sep(c: char) -> bool {
    c == '|' || c == '_'
}

/// A text as the lists compare it: small letters, no diacritics, no separators.
pub fn fold(s: &str) -> String {
    s.chars().filter(|&c| !is_sep(c) && !is_mark(c)).map(base).flat_map(char::to_lowercase).filter(|&c| !is_mark(c)).collect()
}

/// What is typed into a list's search: fits(text)? (Only separators typed: those themselves.)
pub struct Query {
    folded: String,
    raw: String,
}

impl Query {
    pub fn new(s: &str) -> Query {
        Query { folded: fold(s), raw: s.to_string() }
    }
    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }
    pub fn fits(&self, text: &str) -> bool {
        if self.folded.is_empty() {
            text.contains(&self.raw)
        } else {
            fold(text).contains(&self.folded)
        }
    }
}

thread_local! {
    /// a letter -> the letters it is the base of
    static VARIANTS: HashMap<char, String> = {
        let mut m: HashMap<char, String> = HashMap::new();
        for c in ('\u{c0}'..='\u{52f}').chain('\u{1e00}'..='\u{1fff}') {
            let b = base(c);
            if b != c {
                m.entry(b).or_default().push(c);
            }
        }
        m
    };
}

/// What is typed into the find bar, as a regular expression that finds it loosely. (Only separators typed: those
/// themselves.)
pub fn pattern(s: &str) -> String {
    let lit = |c: char| if c.is_alphanumeric() || c.is_whitespace() || !c.is_ascii() { c.to_string() } else { format!("\\{c}") };
    let cs: Vec<char> = s.chars().filter(|&c| !is_sep(c) && !is_mark(c)).map(base).collect();
    if cs.is_empty() {
        return s.chars().map(lit).collect();
    }
    let one = |c: &char| VARIANTS.with(|v| v.get(c).map_or_else(|| lit(*c), |more| format!("[{c}{more}]")));
    let mut out = cs.iter().map(one).collect::<Vec<_>>().join(r"[|_\x{300}-\x{36f}]*");
    if cs.last().is_some_and(|c| c.is_alphabetic()) {
        out.push_str(r"[\x{300}-\x{36f}]*");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::glib::{Regex, RegexCompileFlags, RegexMatchFlags};

    fn found(q: &str, text: &str) -> Option<String> {
        let r = Regex::new(&pattern(q), RegexCompileFlags::CASELESS, RegexMatchFlags::DEFAULT).unwrap().unwrap();
        let text = gtk::glib::GString::from(text);
        let m = r.match_(text.as_gstr(), RegexMatchFlags::DEFAULT).unwrap();
        m.matches().then(|| m.fetch(0).unwrap().to_string())
    }

    #[test]
    fn finds_loosely() {
        for (q, text, hit) in [
            ("verarg", "3 V ver|ärgern [fɛɐ]", Some("ver|ärg")),
            ("VERÄRG", "3 V ver|ärgern", Some("ver|ärg")),
            ("ver|arg", "verärgern", Some("verärg")),
            ("aufste", "1 V auf_stehen", Some("auf_ste")),
            ("celust", "= čeľusť", Some("čeľusť")),
            ("zolw", "żółw", Some("żółw")),
            ("зеленый", "зелёный", Some("зелёный")),
            ("a\u{308}rger", "Ärger", Some("Ärger")),
            ("arger", "A\u{308}rger", Some("A\u{308}rger")),
            ("(a, b)", "x (A, b) y", Some("(A, b)")),
            ("a.b", "axb", None),
            ("|", "ver|ein", Some("|")),
            ("_", "a|b", None),
            ("[US-AL]", "[US-AL] Alabama", Some("[US-AL]")),
            ("^-]\\", "x ^-]\\ y", Some("^-]\\")),
            ("한국", "한국어", Some("한국")),
            ("松树", "2 N 松树", Some("松树")),
            ("verarg", "ver ärgern", None),
        ] {
            assert_eq!(found(q, text).as_deref(), hit, "{q} in {text}");
            assert_eq!(Query::new(q).fits(text), hit.is_some(), "the lists: {q} in {text}");
        }
    }
}
