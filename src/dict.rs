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

/// The same file in the other languages: [(lang, path)], `path`'s own first, or None when it is no such file
/// (at least two languages, and a dictionary's lines: a good part of them with ` = `).
pub fn siblings(path: &Path) -> Option<Vec<(String, PathBuf)>> {
    let mut found: Vec<(String, PathBuf)> = vec![];
    // (a folder per language: .../<lang>/<rel>)
    let mut rel = PathBuf::new();
    let mut dir = path.to_path_buf();
    while let (Some(name), Some(parent)) = (dir.file_name().map(|n| n.to_string_lossy().to_string()), dir.parent().map(Path::to_path_buf)) {
        if is_lang(&name) && rel.components().count() > 0 {
            if let Ok(rd) = std::fs::read_dir(&parent) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    let p = e.path().join(&rel);
                    if is_lang(&n) && p.is_file() {
                        found.push((n, p));
                    }
                }
            }
            break;
        }
        rel = if rel.as_os_str().is_empty() { PathBuf::from(&name) } else { Path::new(&name).join(&rel) };
        dir = parent;
    }
    // (a file per language: .../<lang>.<ext>)
    if found.len() < 2 {
        found.clear();
        let stem = path.file_stem()?.to_string_lossy().to_string();
        let ext = path.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        if is_lang(&stem) {
            for e in std::fs::read_dir(path.parent()?).ok()?.flatten() {
                let p = e.path();
                let s = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let x = p.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
                if is_lang(&s) && x == ext && p.is_file() {
                    found.push((s, p));
                }
            }
        }
    }
    if found.len() < 2 {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).collect();
    if lines.is_empty() || lines.iter().filter(|l| l.contains(" = ")).count() * 2 < lines.len() {
        return None;
    }
    let own = path.canonicalize().ok();
    found.sort_by_key(|(l, p)| (p.canonicalize().ok() != own, l.clone()));
    Some(found)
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

pub fn sections(lines: &[&str]) -> Vec<Section> {
    let mut out = vec![Section::default()];
    for (i, l) in lines.iter().enumerate() {
        if let Some(n) = section_of(l) {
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
pub fn insertion(lines: &[&str], secs: &[Section], order: &[String], name: &str, entry: &str) -> (usize, Vec<String>) {
    if let Some(s) = secs.iter().find(|s| s.name == name) {
        return (s.end, vec![entry.to_string()]);
    }
    let blank = secs.iter().filter_map(|s| s.head).any(|h| h > 0 && lines[h - 1].trim().is_empty());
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
mod files {
    #[test]
    #[ignore]
    fn finds_languages() {
        let p = std::path::Path::new("../welle/data/dictionaries/de/life/animals.txt");
        let got = super::siblings(p).expect("siblings");
        assert!(got.len() >= 4, "{got:?}");
        assert_eq!(got[0].0, "de");
        let p = std::path::Path::new("../welle/data/phrases/zh.txt");
        let got = super::siblings(p).expect("phrases");
        assert_eq!(got[0].0, "zh");
    }
}
