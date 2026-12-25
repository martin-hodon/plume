//! WHAT A "WORD" AND A "SENTENCE" ARE, BY FILE: data/words.txt's defaults under the user's
//! ~/.config/plume/words.txt. A double-click selects a word, a triple-click a sentence; Ctrl+Left/Right move over
//! words, Ctrl+Backspace/Delete delete them. In a CSV a word is a cell (the whole of it between the commas, a quoted
//! one with its commas inside), a sentence the row. A file no line names keeps GTK's own words.
//!
//! A line: `GLOB word = DEF` or `GLOB sentence = DEF`, DEF one of
//!   `default`        GTK's own
//!   `line`           the line
//!   `cell SEP`       the cells between SEPs (`\t` a tab), `"…"` quoting
//!   `regex PATTERN`  each match of PATTERN in a line (PCRE, as GLib's)
//! GLOB on the file's name (`*.csv`), or on its whole path if it has a `/`. The first line that fits wins.

use gtk::glib;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

pub const DEFAULTS: &str = include_str!("../data/words.txt");

#[derive(Clone, Debug)]
pub enum Def {
    Default,
    Line,
    Cell(char),
    Regex(glib::Regex),
}

impl Def {
    pub fn is_default(&self) -> bool {
        matches!(self, Def::Default)
    }

    /// The spans (char offsets, end exclusive) of a line's words by this definition, in order. `Default` gives none.
    pub fn spans(&self, line: &str) -> Vec<(usize, usize)> {
        match self {
            Def::Default => vec![],
            Def::Line => vec![(0, line.chars().count())],
            Def::Cell(sep) => cells(line, *sep),
            Def::Regex(re) => regex_spans(re, line),
        }
    }
}

#[derive(Clone, Debug)]
struct Rule {
    glob: String,
    word: bool,
    def: Def,
}

/// A file's word and sentence.
#[derive(Clone, Debug)]
pub struct Words {
    pub word: Def,
    pub sentence: Def,
}

/// A CSV line's cells: split at `sep`, but a cell that starts with `"` runs to its closing quote (`""` a quote
/// inside), its separators in it.
pub fn cells(line: &str, sep: char) -> Vec<(usize, usize)> {
    let cs: Vec<char> = line.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    loop {
        let s = i;
        if cs.get(i) == Some(&'"') {
            i += 1;
            while i < cs.len() {
                if cs[i] == '"' {
                    if cs.get(i + 1) == Some(&'"') {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
        }
        while i < cs.len() && cs[i] != sep {
            i += 1;
        }
        out.push((s, i));
        if i >= cs.len() {
            return out;
        }
        i += 1; // (past the separator)
    }
}

fn regex_spans(re: &glib::Regex, line: &str) -> Vec<(usize, usize)> {
    let g = glib::GString::from(line);
    let Ok(m) = re.match_(g.as_gstr(), glib::RegexMatchFlags::empty()) else { return vec![] };
    let mut out = vec![];
    // (byte offsets to char offsets)
    let ch = |b: i32| line[..(b.max(0) as usize).min(line.len())].chars().count();
    while m.matches() {
        if let Some((s, e)) = m.fetch_pos(0) {
            if e > s {
                out.push((ch(s), ch(e)));
            }
        }
        if !matches!(m.next(), Ok(true)) {
            break;
        }
    }
    out
}

/// The span at char `i` of the line: the one with `s <= i <= e` (at a span's end -- on the separator after a cell --
/// the span before; the first such).
pub fn span_at(spans: &[(usize, usize)], i: usize) -> Option<(usize, usize)> {
    spans.iter().copied().find(|&(s, e)| s <= i && i <= e)
}

/// The next word's end after char `i` (None: none on this line).
pub fn next_end(spans: &[(usize, usize)], i: usize) -> Option<usize> {
    spans.iter().map(|&(_, e)| e).find(|&e| e > i)
}

/// The last word's start before char `i` (None: none on this line).
pub fn prev_start(spans: &[(usize, usize)], i: usize) -> Option<usize> {
    spans.iter().rev().map(|&(s, _)| s).find(|&s| s < i)
}

/// `*` any run, `?` one char; the rest as it is.
pub fn glob(pat: &str, s: &str) -> bool {
    fn go(p: &[char], s: &[char]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some('*') => (0..=s.len()).any(|k| go(&p[1..], &s[k..])),
            Some('?') => !s.is_empty() && go(&p[1..], &s[1..]),
            Some(c) => s.first() == Some(c) && go(&p[1..], &s[1..]),
        }
    }
    let p: Vec<char> = pat.chars().collect();
    let s: Vec<char> = s.chars().collect();
    go(&p, &s)
}

fn parse_def(v: &str) -> Result<Def, String> {
    let v = v.trim();
    let (k, arg) = v.split_once(char::is_whitespace).map(|(k, a)| (k, a.trim())).unwrap_or((v, ""));
    match k {
        "default" => Ok(Def::Default),
        "line" => Ok(Def::Line),
        "cell" => {
            let sep = match arg {
                "" => ',',
                "\\t" | "tab" => '\t',
                a if a.chars().count() == 1 => a.chars().next().unwrap(),
                a => return Err(format!("`cell {a}`: the separator is one character")),
            };
            Ok(Def::Cell(sep))
        }
        "regex" => match glib::Regex::new(arg, glib::RegexCompileFlags::OPTIMIZE, glib::RegexMatchFlags::empty()) {
            Ok(Some(re)) if !arg.is_empty() => Ok(Def::Regex(re)),
            Ok(_) => Err("`regex` needs a pattern".into()),
            Err(e) => Err(format!("`regex {arg}`: {e}")),
        },
        _ => Err(format!("`{k}`: default, line, cell SEP or regex PATTERN")),
    }
}

/// The rules of a file's text; the lines it could not read, as messages.
fn parse(text: &str) -> (Vec<Rule>, Vec<String>) {
    let mut out = vec![];
    let mut bad = vec![];
    for (n, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let Some((head, v)) = t.split_once('=') else {
            bad.push(format!("line {}: no `=`", n + 1));
            continue;
        };
        let mut hw = head.split_whitespace();
        let (Some(g), Some(what), None) = (hw.next(), hw.next(), hw.next()) else {
            bad.push(format!("line {}: `GLOB word = …` or `GLOB sentence = …`", n + 1));
            continue;
        };
        let word = match what {
            "word" => true,
            "sentence" => false,
            _ => {
                bad.push(format!("line {}: `{what}`: word or sentence", n + 1));
                continue;
            }
        };
        match parse_def(v) {
            Ok(def) => out.push(Rule { glob: g.to_string(), word, def }),
            Err(e) => bad.push(format!("line {}: {e}", n + 1)),
        }
    }
    (out, bad)
}

pub fn path() -> PathBuf {
    glib::user_config_dir().join("plume").join("words.txt")
}

/// The user's file, made from the defaults if there is none.
pub fn ensure_file() -> PathBuf {
    let p = path();
    if !p.exists() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(&p, DEFAULTS);
    }
    p
}

pub struct Rules(Vec<Rule>);

impl Rules {
    /// The user's lines first, then the defaults.
    fn from_texts(user: &str) -> (Rules, Vec<String>) {
        let (mut r, bad) = parse(user);
        r.extend(parse(DEFAULTS).0);
        (Rules(r), bad)
    }

    pub fn for_path(&self, p: Option<&Path>) -> Words {
        let Some(p) = p else { return Words { word: Def::Default, sentence: Def::Default } };
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let full = p.to_string_lossy().to_string();
        let pick = |word: bool| {
            self.0.iter().find(|r| r.word == word && glob(&r.glob, if r.glob.contains('/') { &full } else { &name })).map(|r| r.def.clone()).unwrap_or(Def::Default)
        };
        Words { word: pick(true), sentence: pick(false) }
    }
}

thread_local! {
    static RULES: RefCell<Option<Rules>> = const { RefCell::new(None) };
}

/// Read the files again; the lines that could not be read.
pub fn reload() -> Vec<String> {
    let text = std::fs::read_to_string(ensure_file()).unwrap_or_default();
    let (r, bad) = Rules::from_texts(&text);
    RULES.with(|c| *c.borrow_mut() = Some(r));
    bad
}

/// A file's words (the rules read on first use).
pub fn for_path(p: Option<&Path>) -> Words {
    RULES.with(|c| {
        if c.borrow().is_none() {
            let text = std::fs::read_to_string(ensure_file()).unwrap_or_default();
            *c.borrow_mut() = Some(Rules::from_texts(&text).0);
        }
        c.borrow().as_ref().unwrap().for_path(p)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_split() {
        assert_eq!(cells("a,bb,,c d", ','), vec![(0, 1), (2, 4), (5, 5), (6, 9)]);
        assert_eq!(cells("", ','), vec![(0, 0)]);
        assert_eq!(cells("x,", ','), vec![(0, 1), (2, 2)]);
        // (a quoted cell keeps its commas, "" a quote in it)
        let l = r#"1,"Washington, D.C.",3,"a ""b"", c""#;
        let c = cells(l, ',');
        let txt: Vec<String> = c.iter().map(|&(s, e)| l.chars().skip(s).take(e - s).collect()).collect();
        assert_eq!(txt, vec!["1", "\"Washington, D.C.\"", "3", "\"a \"\"b\"\", c\""]);
        assert_eq!(cells("a\tb c", '\t'), vec![(0, 1), (2, 5)]);
        // (chars, not bytes)
        assert_eq!(cells("Ürümqi,中国", ','), vec![(0, 6), (7, 9)]);
    }

    #[test]
    fn moves() {
        let s = cells("Huntsville,US,215000", ',');
        assert_eq!(span_at(&s, 3), Some((0, 10)));
        assert_eq!(span_at(&s, 10), Some((0, 10)));
        assert_eq!(span_at(&s, 11), Some((11, 13)));
        assert_eq!(next_end(&s, 0), Some(10));
        assert_eq!(next_end(&s, 10), Some(13));
        assert_eq!(next_end(&s, 20), None);
        assert_eq!(prev_start(&s, 20), Some(14));
        assert_eq!(prev_start(&s, 14), Some(11));
        assert_eq!(prev_start(&s, 0), None);
    }

    #[test]
    fn regex_words() {
        let d = parse_def(r"regex [\w-]+").unwrap();
        assert_eq!(d.spans("ab-c  dé!"), vec![(0, 4), (6, 8)]);
        assert!(parse_def("regex (").is_err());
        assert!(parse_def("cell ,,").is_err());
        assert!(matches!(parse_def("cell \\t"), Ok(Def::Cell('\t'))));
    }

    #[test]
    fn globs_and_rules() {
        assert!(glob("*.csv", "islands.main.csv"));
        assert!(!glob("*.csv", "islands.main.txt"));
        assert!(glob("*/map/*.csv", "/x/data/map/a.csv"));
        assert!(glob("a?c", "abc"));
        let (r, bad) = Rules::from_texts("*.txt word = regex \\S+\nnonsense\n*.csv word = default\n");
        assert_eq!(bad.len(), 1);
        let w = r.for_path(Some(Path::new("/d/a.main.csv")));
        assert!(w.word.is_default(), "the user's line comes first");
        assert!(matches!(w.sentence, Def::Line));
        assert!(matches!(r.for_path(Some(Path::new("/d/x.txt"))).word, Def::Regex(_)));
        let w = r.for_path(Some(Path::new("/d/x.rs")));
        assert!(w.word.is_default() && w.sentence.is_default());
        let (d, bad) = parse(DEFAULTS);
        assert!(bad.is_empty(), "{bad:?}");
        assert!(!d.is_empty());
    }
}
