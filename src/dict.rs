//! DICTIONARIES ACROSS LANGUAGES: one file per language at the same place (welle's
//! `data/dictionaries/<lang>/life/animals.txt`, or `data/phrases/<lang>.txt`), each in `# section` headings and
//! entry lines `[- ]FREQ POS WORD [...] = TRANSLATION, TRANSLATION[ REG_..]`. A CONCEPT is what the entries mean --
//! the translation they share (the first one, the usual; else any of them) -- so one concept is its entry in each
//! language, side by side, section by section.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// ISO 639-1: what a folder or file must be named for a language.
const LANGS: &str = "aa ab af ak am an ar as av ay az ba be bg bh bi bm bn bo br bs ca ce ch co cr cs cu cv cy da de dv dz \
ee el en eo es et eu fa ff fi fj fo fr fy ga gd gl gn gu gv ha he hi ho hr ht hu hy hz ia id ie ig ii ik io is it iu ja jv \
ka kg ki kj kk kl km kn ko kr ks ku kv kw ky la lb lg li ln lo lt lu lv mg mh mi mk ml mn mr ms mt my na nb nd ne ng nl nn \
no nr nv ny oc oj om or os pa pi pl ps pt qu rm rn ro ru rw sa sc sd se sg si sk sl sm sn so sq sr ss st su sv sw ta te tg \
th ti tk tl tn to tr ts tt tw ty ug uk ur uz ve vi vo wa wo xh yi yo za zh zu";

pub fn is_lang(s: &str) -> bool {
    s.len() == 2 && LANGS.split(' ').any(|l| l == s)
}

/// One language's files of a topic: `[file]` (a topic in one file: a phrases file, a topic not split), or
/// `[main, more]` -- welle's pairs (`<file>.main.txt` + `<file>.more.txt`, read as one; either may be missing yet).
#[derive(Clone, Debug)]
pub struct LangFiles {
    pub lang: String,
    pub paths: Vec<PathBuf>,
}

impl LangFiles {
    pub fn split(&self) -> bool {
        self.paths.len() == 2
    }
}

/// A dictionary's topic across its languages: each language's files, the one opened first; and the concept index's
/// file for it (`data/dictionaries/concepts/<folder>/<file>.txt`: its sections' order, the tie-break of the merge).
#[derive(Clone, Debug)]
pub struct Topic {
    pub langs: Vec<LangFiles>,
    pub concepts: Option<PathBuf>,
}

/// `animals.main.txt` / `animals.more.txt` -> `animals.txt` (the topic's name); else the name itself.
pub fn topic_name(name: &str) -> String {
    for half in [".main.", ".more."] {
        if let Some(i) = name.rfind(half) {
            return format!("{}.{}", &name[..i], &name[i + half.len()..]);
        }
    }
    name.to_string()
}

/// A topic's halves beside `p` (named by the topic, `.../animals.txt`): (main, more).
pub fn halves_of(p: &Path) -> (PathBuf, PathBuf) {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let (stem, ext) = match name.rfind('.') {
        Some(i) => (name[..i].to_string(), name[i..].to_string()),
        None => (name.clone(), String::new()),
    };
    (p.with_file_name(format!("{stem}.main{ext}")), p.with_file_name(format!("{stem}.more{ext}")))
}

/// A language's files of the topic named `p` (`.../de/life/animals.txt`): its halves when either is there, else the
/// file itself when it is there.
fn lang_files(lang: &str, p: &Path) -> Option<LangFiles> {
    let (a, b) = halves_of(p);
    if a.is_file() || b.is_file() {
        return Some(LangFiles { lang: lang.to_string(), paths: vec![a, b] });
    }
    p.is_file().then(|| LangFiles { lang: lang.to_string(), paths: vec![p.to_path_buf()] })
}

/// The same topic in the other languages (`path`'s own first), or None when it is no such file (at least two
/// languages, and a dictionary's lines: a good part of them with ` = `). A half (`animals.main.txt`) is its topic
/// (`animals.txt`): every language's two halves.
pub fn siblings(path: &Path) -> Option<Topic> {
    // (a language's grammar -- welle's data/rules/<lang>/*.txt -- is no dictionary, though many of its lines have ` = `:
    // opened as a text, so its rows sort and move as any list's)
    if path.components().any(|c| c.as_os_str() == "rules") {
        return None;
    }
    let mut found: Vec<LangFiles> = vec![];
    let mut concepts = None;
    // (a folder per language: .../<lang>/<rel>, rel named by its topic)
    let name = topic_name(&path.file_name()?.to_string_lossy());
    let mut rel = PathBuf::from(&name);
    let mut dir = path.parent()?.to_path_buf();
    while let (Some(n), Some(parent)) = (dir.file_name().map(|n| n.to_string_lossy().to_string()), dir.parent().map(Path::to_path_buf)) {
        if is_lang(&n) {
            // (not a language's own staging files: de/_staging/)
            if rel.components().next().is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('_')) {
                return None;
            }
            if let Ok(rd) = std::fs::read_dir(&parent) {
                for e in rd.flatten() {
                    let l = e.file_name().to_string_lossy().to_string();
                    if is_lang(&l) {
                        if let Some(f) = lang_files(&l, &e.path().join(&rel)) {
                            found.push(f);
                        }
                    }
                }
            }
            let c = parent.join("concepts").join(&rel);
            concepts = c.is_file().then_some(c);
            break;
        }
        rel = Path::new(&n).join(&rel);
        dir = parent;
    }
    // (a file per language: .../<lang>.<ext>)
    if found.len() < 2 {
        found.clear();
        concepts = None;
        let stem = path.file_stem()?.to_string_lossy().to_string();
        let ext = path.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        if is_lang(&stem) {
            for e in std::fs::read_dir(path.parent()?).ok()?.flatten() {
                let p = e.path();
                let s = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let x = p.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
                if is_lang(&s) && x == ext && p.is_file() {
                    found.push(LangFiles { lang: s, paths: vec![p] });
                }
            }
        }
    }
    if found.len() < 2 {
        return None;
    }
    // (its own language first: the one whose files include `path`)
    let own = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let is_own = |f: &LangFiles| f.paths.iter().any(|p| p.canonicalize().unwrap_or_else(|_| p.clone()) == own);
    found.sort_by_key(|f| (!is_own(f), f.lang.clone()));
    if !is_own(&found[0]) {
        return None;
    }
    let text: String = found[0].paths.iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect::<Vec<_>>().join("\n");
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).collect();
    if lines.is_empty() || lines.iter().filter(|l| l.contains(" = ")).count() * 2 < lines.len() {
        return None;
    }
    Some(Topic { langs: found, concepts })
}

/// The concept index's sections, by place: heading line -> its place (the first, for one named twice).
pub fn concept_order(path: Option<&Path>) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    if let Some(t) = path.and_then(|p| std::fs::read_to_string(p).ok()) {
        for (i, l) in t.lines().filter(|l| l.starts_with('#')).enumerate() {
            out.entry(l.to_string()).or_insert(i);
        }
    }
    out
}

/// The sections of two halves in one order (welle's pairs.py merge): a section both have stands where both put it;
/// between two such, a section only one half has stands by `order` (the concept index), else main's (`m`) first.
pub fn merge_heads(m: &[String], o: &[String], order: &HashMap<String, usize>) -> Vec<String> {
    let mut heads: Vec<String> = vec![];
    let (mut i, mut j) = (0, 0);
    while i < m.len() || j < o.len() {
        if i < m.len() && heads.contains(&m[i]) {
            i += 1;
            continue;
        }
        if j < o.len() && heads.contains(&o[j]) {
            j += 1;
            continue;
        }
        if i < m.len() && j < o.len() && m[i] == o[j] {
            heads.push(m[i].clone());
            i += 1;
            j += 1;
            continue;
        }
        let a_free = i < m.len() && !o[j.min(o.len())..].contains(&m[i]);
        let b_free = j < o.len() && !m[i.min(m.len())..].contains(&o[j]);
        let take_b = if a_free && b_free {
            matches!((order.get(&m[i]), order.get(&o[j])), (Some(x), Some(y)) if y < x)
        } else {
            b_free && !a_free
        };
        if take_b {
            heads.push(o[j].clone());
            j += 1;
        } else {
            heads.push(m[i].clone());
            i += 1;
        }
    }
    heads
}

/// A language's topic as one text: its lines, and where each is from -- (half, line) -- None for a blank line put
/// between sections.
#[derive(Debug, Default)]
pub struct Merged {
    pub lines: Vec<String>,
    pub src: Vec<Option<(usize, usize)>>,
}

impl Merged {
    pub fn strs(&self) -> Vec<&str> {
        self.lines.iter().map(String::as_str).collect()
    }
}

/// A topic's files as one text (welle's pairs.py text()): one file -- itself, line by line; two halves -- main's
/// leading lines, then more's; each section (every `#` line) once, main's entries first, then more's; the sections
/// in both halves' order (merge_heads) parted by one blank line.
pub fn merge(halves: &[&str], order: &HashMap<String, usize>) -> Merged {
    if halves.len() == 1 {
        let lines: Vec<String> = halves[0].split('\n').map(str::to_string).collect();
        let src = (0..lines.len()).map(|i| Some((0, i))).collect();
        return Merged { lines, src };
    }
    // (per half: its leading lines; its sections -- heading's line, entries' lines -- in its order)
    struct Half {
        lead: Vec<usize>,
        heads: Vec<String>,
        secs: HashMap<String, (usize, Vec<usize>)>,
    }
    let parsed: Vec<(Vec<&str>, Half)> = halves
        .iter()
        .map(|t| {
            let ls: Vec<&str> = t.split('\n').collect();
            let mut h = Half { lead: vec![], heads: vec![], secs: HashMap::new() };
            let mut cur: Option<String> = None;
            for (i, l) in ls.iter().enumerate() {
                if l.starts_with('#') {
                    let k = l.to_string();
                    if !h.secs.contains_key(&k) {
                        h.heads.push(k.clone());
                        h.secs.insert(k.clone(), (i, vec![]));
                    }
                    cur = Some(k);
                } else if l.trim().is_empty() {
                } else if let Some(c) = &cur {
                    h.secs.get_mut(c).unwrap().1.push(i);
                } else {
                    h.lead.push(i);
                }
            }
            (ls, h)
        })
        .collect();
    let mut out = Merged::default();
    for (k, (ls, h)) in parsed.iter().enumerate() {
        for &i in &h.lead {
            out.lines.push(ls[i].to_string());
            out.src.push(Some((k, i)));
        }
    }
    let heads = merge_heads(&parsed[0].1.heads, &parsed[1].1.heads, order);
    for (n, head) in heads.iter().enumerate() {
        if n > 0 {
            out.lines.push(String::new());
            out.src.push(None);
        }
        let from = parsed.iter().position(|(_, h)| h.secs.contains_key(head)).unwrap_or(0);
        out.lines.push(head.clone());
        out.src.push(parsed[from].1.secs.get(head).map(|s| (from, s.0)));
        for (k, (ls, h)) in parsed.iter().enumerate() {
            if let Some((_, es)) = h.secs.get(head) {
                for &i in es {
                    out.lines.push(ls[i].to_string());
                    out.src.push(Some((k, i)));
                }
            }
        }
    }
    // (the text's last line ends: an empty line after it, as a file's split gives)
    out.lines.push(String::new());
    out.src.push(None);
    out
}

/// A section heading: `# animal-general`, `# abstract/time` (a word, no spaces -- a comment has them).
pub fn section_of(line: &str) -> Option<&str> {
    let t = line.strip_prefix("# ")?.trim();
    (!t.is_empty() && !t.contains(' ')).then_some(t)
}

/// What an entry means: its translations (the usual first), its region codes left out.
pub fn meanings(line: &str) -> Vec<String> {
    let Some(p) = line.rfind(" = ") else { return vec![] };
    let mut rest = line[p + 3..].trim();
    while let Some(i) = rest.rfind(' ') {
        if rest[i + 1..].starts_with("REG") {
            rest = rest[..i].trim_end();
        } else {
            break;
        }
    }
    if rest.starts_with("REG") {
        return vec![];
    }
    rest.split(", ").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// One language's file: its sections, each its entries (line numbers in the file).
#[derive(Debug, Default)]
pub struct Section {
    pub name: String,
    /// Its heading's line (None: the lines before the first heading).
    pub head: Option<usize>,
    /// The line after its last entry: where a new one goes.
    pub end: usize,
    pub entries: Vec<usize>,
}

#[cfg(test)]
pub fn sections(lines: &[&str]) -> Vec<Section> {
    sections_by(lines, false)
}

/// As sections(); `every_hash`: every `#` line a heading (a topic in halves, as welle's pairs.py reads it --
/// `# language-specific closed words (...)` is a section there).
pub fn sections_by(lines: &[&str], every_hash: bool) -> Vec<Section> {
    let mut out = vec![Section::default()];
    for (i, l) in lines.iter().enumerate() {
        let head = if every_hash && l.starts_with('#') { Some(l.trim_start_matches('#').trim()) } else { section_of(l) };
        if let Some(n) = head {
            out.push(Section { name: n.to_string(), head: Some(i), end: i + 1, entries: vec![] });
        } else if !l.trim().is_empty() && !l.starts_with('#') {
            let s = out.last_mut().unwrap();
            s.entries.push(i);
            s.end = i + 1;
        }
    }
    if out[0].entries.is_empty() {
        out.remove(0);
    }
    out
}

/// A concept of a section: its name (the translation) and each language's entries (line numbers).
#[derive(Debug)]
pub struct Concept {
    pub key: String,
    pub cells: Vec<Vec<usize>>,
}

/// The concepts of section `name` across the languages' files (`texts`, the first the one opened): in the first
/// language's order, the others' new ones after them. An entry joins the concept named by its first translation,
/// else by any of its translations, else one that has its first among its own; else it makes one.
pub fn concepts(texts: &[Vec<&str>], parsed: &[Vec<Section>], name: &str) -> Vec<Concept> {
    let mut out: Vec<Concept> = vec![];
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut by_alias: HashMap<String, usize> = HashMap::new();
    for (li, secs) in parsed.iter().enumerate() {
        let Some(sec) = secs.iter().find(|s| s.name == name) else { continue };
        for &e in &sec.entries {
            let m = meanings(texts[li][e]);
            let first = m.first().cloned().unwrap_or_else(|| texts[li][e].trim().to_string());
            let at = by_key
                .get(&first)
                .or_else(|| m.iter().find_map(|x| by_key.get(x)))
                .or_else(|| by_alias.get(&first))
                .copied();
            let c = match at {
                Some(c) => c,
                None => {
                    out.push(Concept { key: first.clone(), cells: vec![vec![]; texts.len()] });
                    by_key.insert(first.clone(), out.len() - 1);
                    out.len() - 1
                }
            };
            for x in &m {
                by_alias.entry(x.clone()).or_insert(c);
            }
            out[c].cells[li].push(e);
        }
    }
    out
}

/// The sections' names in all files: the first language's order, the others' own after them.
pub fn section_names(parsed: &[Vec<Section>]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for secs in parsed {
        for s in secs {
            if !out.contains(&s.name) {
                out.push(s.name.clone());
            }
        }
    }
    out
}

/// Where a new entry of section `name` goes in a language's file (`lines`), and the lines to put there: at the
/// section's end; a section the file lacks made after the one before it in `order` (a blank line above it if the
/// file has them so).
#[cfg(test)]
pub fn insertion(lines: &[&str], secs: &[Section], order: &[String], name: &str, entry: &str) -> (usize, Vec<String>) {
    insertion_by(lines, secs, order, name, entry, None)
}

/// As insertion(); `blank`: whether sections are parted by a blank line (None: as the file has them).
pub fn insertion_by(lines: &[&str], secs: &[Section], order: &[String], name: &str, entry: &str, blank: Option<bool>) -> (usize, Vec<String>) {
    if let Some(s) = secs.iter().find(|s| s.name == name) {
        return (s.end, vec![entry.to_string()]);
    }
    if lines.iter().all(|l| l.trim().is_empty()) {
        return (0, vec![format!("# {name}"), entry.to_string()]); // (an empty file)
    }
    let blank = blank.unwrap_or_else(|| secs.iter().filter_map(|s| s.head).any(|h| h > 0 && lines[h - 1].trim().is_empty()));
    let me = order.iter().position(|n| n == name).unwrap_or(usize::MAX);
    let prev = secs.iter().filter(|s| order.iter().position(|n| *n == s.name).map_or(false, |p| p < me)).last();
    let next = secs.iter().find(|s| order.iter().position(|n| *n == s.name).map_or(false, |p| p > me));
    let head = format!("# {name}");
    match (prev, next) {
        (Some(p), _) => {
            let mut v = vec![];
            if blank {
                v.push(String::new());
            }
            v.extend([head, entry.to_string()]);
            (p.end, v)
        }
        (None, Some(n)) => {
            let mut v = vec![head, entry.to_string()];
            if blank {
                v.push(String::new());
            }
            (n.head.unwrap_or(0), v)
        }
        _ => {
            let mut v = vec![];
            if blank || !lines.is_empty() {
                v.push(String::new());
            }
            v.extend([head, entry.to_string()]);
            (lines.len(), v)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meaning_of_lines() {
        assert_eq!(meanings("- 2 N das Raub|tier [ˈʁaʊptiːɐ], Raubtiere = šelma, dravec"), vec!["šelma", "dravec"]);
        assert_eq!(meanings("- 3 N der Jänner [ˈjɛnɐ], - = január REG_AT"), vec!["január"]);
        assert!(section_of("# PHRASES: the fixed expressions").is_none());
        assert_eq!(section_of("# abstract/time"), Some("abstract/time"));
    }

    #[test]
    fn concepts_line_up() {
        let de = "# animals\n1 N das Tier [t], Tiere = zviera\n2 N das Raubtier [r], R = šelma, dravec\n";
        let zh = "# animals\n1 N 动物 [d], 只 = zviera\n3 N 猛兽 [m], 头 = dravec\n3 N 驯鹿 [x], 头 = sob\n";
        let texts: Vec<Vec<&str>> = vec![de.lines().collect(), zh.lines().collect()];
        let parsed: Vec<Vec<Section>> = texts.iter().map(|t| sections(t)).collect();
        let cs = concepts(&texts, &parsed, "animals");
        let keys: Vec<&str> = cs.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, vec!["zviera", "šelma", "sob"]);
        assert_eq!(cs[1].cells[1], vec![2]);
        assert!(cs[2].cells[0].is_empty());
        let (at, add) = insertion(&texts[0], &parsed[0], &section_names(&parsed), "animals", "x = sob");
        assert_eq!((at, add), (3, vec!["x = sob".to_string()]));
        let order = vec!["a".to_string(), "animals".to_string(), "b".to_string()];
        let (at, add) = insertion(&texts[0], &parsed[0], &order, "b", "x = y");
        assert_eq!((at, add.len()), (3, 2)); // (the file has no blank lines between sections: none)
    }
}

#[cfg(test)]
mod halves {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(topic_name("animals.main.txt"), "animals.txt");
        assert_eq!(topic_name("animals.more.txt"), "animals.txt");
        assert_eq!(topic_name("de.txt"), "de.txt");
        let (a, b) = halves_of(Path::new("/x/animals.txt"));
        assert_eq!((a.to_str().unwrap(), b.to_str().unwrap()), ("/x/animals.main.txt", "/x/animals.more.txt"));
    }

    #[test]
    fn merge_as_pairs_py() {
        let main = "# a\n1 N x = a1\n- 2 N xx = a2\n\n# c\n1 N z = c1\n";
        let more = "# a\n3 N y = a3\n\n# b\n3 N w = b1\n\n# c\n3 N v = c2\n";
        let m = merge(&[main, more], &HashMap::new());
        assert_eq!(m.lines.join("\n"), "# a\n1 N x = a1\n- 2 N xx = a2\n3 N y = a3\n\n# b\n3 N w = b1\n\n# c\n1 N z = c1\n3 N v = c2\n");
        assert_eq!(m.src[3], Some((1, 1)));
        assert_eq!(m.src[4], None);
        assert_eq!(m.src[5], Some((1, 3)));
        // a section only one half has, between two both have: by the concept index, else main's first
        let main = "# a\n1 N x = 1\n\n# m\n1 N y = 2\n\n# z\n1 N q = 3\n";
        let more = "# a\n3 N u = 4\n\n# o\n3 N v = 5\n\n# z\n3 N w = 6\n";
        let heads = |m: &Merged| m.lines.iter().filter(|l| l.starts_with('#')).cloned().collect::<Vec<_>>().join(" ");
        assert_eq!(heads(&merge(&[main, more], &HashMap::new())), "# a # m # o # z");
        let order: HashMap<String, usize> = [("# o".to_string(), 1), ("# m".to_string(), 2)].into();
        assert_eq!(heads(&merge(&[main, more], &order)), "# a # o # m # z");
        // one half empty
        assert_eq!(merge(&["# a\n1 N x = 1\n", ""], &HashMap::new()).lines.join("\n"), "# a\n1 N x = 1\n");
        // every `#` line a section
        let m = merge(&["# s t (u)\n1 N x = 1\n", ""], &HashMap::new());
        let secs = sections_by(&m.strs(), true);
        assert_eq!(secs[0].name, "s t (u)");
    }

    #[test]
    fn new_line_into_more() {
        let more = "# a\n3 N y = a3\n";
        let lines: Vec<&str> = more.split('\n').collect();
        let secs = sections_by(&lines, true);
        let order = vec!["a".to_string(), "b".to_string()];
        assert_eq!(insertion_by(&lines, &secs, &order, "b", "3 N q = b", Some(true)), (2, vec!["".into(), "# b".into(), "3 N q = b".into()]));
        assert_eq!(insertion_by(&lines, &secs, &order, "a", "3 N q = a", Some(true)), (2, vec!["3 N q = a".into()]));
        let empty: Vec<&str> = "".split('\n').collect();
        assert_eq!(insertion_by(&empty, &[], &order, "a", "3 N q = a", Some(true)), (0, vec!["# a".into(), "3 N q = a".into()]));
    }
}

#[cfg(test)]
mod files {
    const DICTS: &str = "../welle/data/dictionaries";

    #[test]
    #[ignore]
    fn finds_languages() {
        let p = std::path::Path::new("../welle/data/dictionaries/de/life/animals.main.txt");
        let got = super::siblings(p).expect("siblings");
        assert!(got.langs.len() >= 4, "{got:?}");
        assert_eq!(got.langs[0].lang, "de");
        assert!(got.langs.iter().all(|l| l.split()));
        assert!(got.concepts.is_some());
        let p = std::path::Path::new("../welle/data/dictionaries/en/life/animals.more.txt");
        assert_eq!(super::siblings(p).expect("more").langs[0].lang, "en");
        let p = std::path::Path::new("../welle/data/phrases/zh.txt");
        let got = super::siblings(p).expect("phrases");
        assert_eq!(got.langs[0].lang, "zh");
        assert!(!got.langs[0].split());
        assert!(super::siblings(std::path::Path::new("../welle/data/dictionaries/zh/chars.txt")).is_none());
    }

    /// plume's merge reads every topic of welle's as its pairs.py does (`pairs.py cat`).
    #[test]
    #[ignore]
    fn merges_as_welle() {
        let Ok(_) = std::fs::metadata(DICTS) else { return };
        let mut n = 0;
        for lang in ["de", "en", "zh", "ru"] {
            let out = std::process::Command::new("find").args([&format!("{DICTS}/{lang}"), "-name", "*.main.txt"]).output().unwrap();
            let mut mains: Vec<String> = String::from_utf8(out.stdout).unwrap().lines().filter(|l| !l.contains("/_")).map(str::to_string).collect();
            mains.sort();
            for m in mains {
                let topic = m.replace(".main.txt", ".txt");
                let want = std::process::Command::new("python3").args(["../welle/code/tools/deutsch/pairs.py", "cat", &topic]).output().unwrap();
                let want = String::from_utf8(want.stdout).unwrap();
                let (a, b) = super::halves_of(std::path::Path::new(&topic));
                let ta = std::fs::read_to_string(&a).unwrap_or_default();
                let tb = std::fs::read_to_string(&b).unwrap_or_default();
                let topic_p = std::path::Path::new(&topic);
                let order = super::concept_order(super::siblings(&a).and_then(|t| t.concepts).as_deref());
                let _ = topic_p;
                let got = super::merge(&[&ta, &tb], &order).lines.join("\n");
                assert_eq!(got, want, "{topic}");
                n += 1;
            }
        }
        eprintln!("{n} topics merged as pairs.py does");
        assert!(n > 100);
    }
}
