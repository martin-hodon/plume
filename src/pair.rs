//! MAIN/MORE PAIRS: a list kept in two files of one format, `NAME.main.EXT` (the rows that matter most) and
//! `NAME.more.EXT` (all the others) -- welle's data/map lists. Both have the same comments and header; the body is
//! group lines and item lines:
//!
//! ```text
//! <gold>                  level 0: a section (welle's mines), resets every group
//! [US] United States      level 1: a country
//! [US-AL] Alabama         level 2: a state (a code with `-`), inside its country
//! Huntsville,...          an item: belongs to the groups above it
//! ```
//!
//! Moving an item to the other file puts it into the same group there -- the group's lines made first if that file
//! has none, among their siblings in the order of the file it came from -- at its place by the list's order (a
//! numeric column sorted the same way in every group, else by name), and leaves no empty group behind. Blank lines
//! between groups are kept as the files have them (per level: welle's cities have one before a country, none before
//! a state).
//!
//! A DICTIONARY's topic in two halves (welle's `data/dictionaries/<lang>/life/animals.main.txt` + `.more.txt`,
//! `Format::Dict`) is a pair too: every `#` line is a section (level 0; as welle's pairs.py reads them), an item is a
//! ENTRY `FREQ POS WORD ... = ...`, moved alone: the `- ` lines under a root stay behind, plain, where they are, and a
//! `- ` line moved goes plain (a selection of a root and `- ` lines under it, and a whole section, keep them together).
//! It is placed in its section by FREQ (after the last family of FREQ <= its own), the sections parted by one blank line.

/// What a line is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The preamble: leading comments, blank lines and (in a CSV) the header row.
    Pre,
    Blank,
    Comment,
    Group { level: u8, key: String },
    Item,
}

/// A line that opens a group: its level and key (`[US-AL]`, `<gold>`); `[US-AL] Alabama` and `[US-AL] Ala.` are one.
pub fn group_of(line: &str) -> Option<(u8, String)> {
    let t = line.trim_end();
    if t.starts_with('<') {
        let e = t.find('>')?;
        return Some((0, t[..=e].to_string()));
    }
    if t.starts_with('[') {
        let e = t.find(']')?;
        let code = &t[1..e];
        if code.is_empty() || code.contains(',') {
            return None;
        }
        return Some((if code.contains('-') { 2 } else { 1 }, format!("[{code}]")));
    }
    None
}

/// What a pair's files are: a CSV list (a header row), a text list, or a dictionary's topic (see the top).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format {
    Csv,
    Text,
    Dict,
}

impl Format {
    /// By the file's name, and its text: a CSV (TSV); a dictionary's half -- a `.txt` whose `#` lines are sections and
    /// most other lines entries `... = ...` (or under a `dictionaries` folder); else a text list.
    pub fn guess(path: &std::path::Path, text: &str) -> Format {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext == "csv" || ext == "tsv" {
            return Format::Csv;
        }
        if ext != "txt" {
            return Format::Text;
        }
        if path.components().any(|c| c.as_os_str() == "dictionaries") && !path.components().any(|c| c.as_os_str() == "rules") {
            return Format::Dict;
        }
        let body: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let entries = body.iter().filter(|l| !l.starts_with('#') && l.contains(" = ")).count();
        let heads = body.iter().filter(|l| l.starts_with("# ")).count();
        if heads > 0 && entries > 0 && entries * 2 >= body.len() - heads {
            Format::Dict
        } else {
            Format::Text
        }
    }
}

/// One file of a pair, as lines and what each is.
#[derive(Clone, Debug)]
pub struct Side {
    pub lines: Vec<String>,
    pub kinds: Vec<Kind>,
    csv: bool,
    dict: bool,
    newline_end: bool,
    /// a dictionary's sections, by place (its concept index): where one goes that only one half has
    pub sections: std::collections::HashMap<String, usize>,
}

impl Side {
    pub fn new(text: &str, csv: bool) -> Side {
        Side::of(text, if csv { Format::Csv } else { Format::Text })
    }

    pub fn of(text: &str, fmt: Format) -> Side {
        let newline_end = text.ends_with('\n') || text.is_empty();
        let body = text.strip_suffix('\n').unwrap_or(text);
        let lines: Vec<String> = if text.is_empty() { vec![] } else { body.split('\n').map(str::to_string).collect() };
        let mut s = Side { lines, kinds: vec![], csv: fmt == Format::Csv, dict: fmt == Format::Dict, newline_end, sections: Default::default() };
        s.classify();
        s
    }


    pub fn text(&self) -> String {
        let mut t = self.lines.join("\n");
        if self.newline_end && !self.lines.is_empty() {
            t.push('\n');
        }
        t
    }

    fn classify(&mut self) {
        if self.dict {
            // (a dictionary's half: the lines before its first `#` line its preamble; every `#` line a section)
            let mut kinds = Vec::with_capacity(self.lines.len());
            let mut pre = true;
            for l in &self.lines {
                let t = l.trim_end();
                pre = pre && !t.starts_with('#');
                kinds.push(if pre {
                    Kind::Pre
                } else if t.is_empty() {
                    Kind::Blank
                } else if t.starts_with('#') {
                    Kind::Group { level: 0, key: t.to_string() }
                } else {
                    Kind::Item
                });
            }
            self.kinds = kinds;
            return;
        }
        let mut kinds = Vec::with_capacity(self.lines.len());
        let (mut pre, mut header) = (true, !self.csv);
        for l in &self.lines {
            let t = l.trim_end();
            if pre {
                if t.is_empty() || t.starts_with('#') {
                    kinds.push(Kind::Pre);
                    continue;
                }
                if !header && group_of(t).is_none() {
                    header = true;
                    kinds.push(Kind::Pre);
                    continue;
                }
                pre = false;
            }
            kinds.push(if t.is_empty() {
                Kind::Blank
            } else if t.starts_with('#') {
                Kind::Comment
            } else if let Some((level, key)) = group_of(t) {
                Kind::Group { level, key }
            } else {
                Kind::Item
            });
        }
        self.kinds = kinds;
    }

    /// A CSV's header row: its column names.
    pub fn columns(&self) -> Vec<String> {
        if !self.csv {
            return vec![];
        }
        self.lines.iter().zip(&self.kinds).find(|(l, k)| **k == Kind::Pre && !l.starts_with('#') && !l.trim().is_empty()).map(|(l, _)| csv_fields(l)).unwrap_or_default()
    }

    /// The column of the items' names: `name`, else the first.
    pub fn name_col(&self) -> usize {
        self.columns().iter().position(|c| c == "name").unwrap_or(0)
    }

    /// The first line after the preamble.
    pub fn body_start(&self) -> usize {
        self.kinds.iter().position(|k| *k != Kind::Pre).unwrap_or(self.lines.len())
    }

    fn level(&self, i: usize) -> Option<u8> {
        match &self.kinds[i] {
            Kind::Group { level, .. } => Some(*level),
            _ => None,
        }
    }

    /// The end of the group opened at `h` (the next group line of its level or above), blank lines at its end included.
    pub fn extent(&self, h: usize) -> usize {
        let lv = self.level(h).unwrap_or(0);
        (h + 1..self.lines.len()).find(|&j| matches!(self.level(j), Some(l) if l <= lv)).unwrap_or(self.lines.len())
    }

    /// As extent(), without the blank lines at its end.
    fn trimmed_extent(&self, h: usize) -> usize {
        let mut e = self.extent(h);
        while e > h + 1 && self.kinds[e - 1] == Kind::Blank {
            e -= 1;
        }
        e
    }

    /// The group lines line `i` is in, outermost first.
    pub fn path_at(&self, i: usize) -> Vec<usize> {
        let mut stack: Vec<usize> = vec![];
        for j in self.body_start()..i.min(self.lines.len()) {
            if let Some(lv) = self.level(j) {
                stack.retain(|&h| self.level(h).unwrap() < lv);
                stack.push(j);
            }
        }
        stack
    }

    fn key(&self, h: usize) -> (u8, String) {
        match &self.kinds[h] {
            Kind::Group { level, key } => (*level, key.clone()),
            _ => unreachable!(),
        }
    }

    /// The group lines of `level` inside lines `a..b`.
    fn children(&self, (a, b): (usize, usize), level: u8) -> Vec<usize> {
        (a..b).filter(|&j| self.level(j) == Some(level)).collect()
    }

    /// The group of `path` (levels and keys, outermost first) -- its line -- if this file has it.
    fn locate(&self, path: &[(u8, String)]) -> Option<usize> {
        let mut range = (self.body_start(), self.lines.len());
        let mut found = None;
        for (lv, key) in path {
            let h = self.children(range, *lv).into_iter().find(|&j| self.key(j).1 == *key)?;
            range = (h + 1, self.extent(h));
            found = Some(h);
        }
        found
    }

    fn has_items(&self, a: usize, b: usize) -> bool {
        (a..b).any(|j| self.kinds[j] == Kind::Item)
    }

    fn insert(&mut self, at: usize, new: Vec<String>) {
        self.lines.splice(at..at, new);
        self.classify();
    }

    fn remove(&mut self, a: usize, b: usize) {
        self.lines.drain(a..b);
        self.classify();
    }

    /// Fix the blank lines where something was taken out at line `at`: never two in a row, none at the end, one
    /// before a group line where its level has them.
    fn mend(&mut self, at: usize, blank: &[bool; 3]) {
        let bs = self.body_start();
        if at > bs && at < self.lines.len() && self.kinds[at] == Kind::Blank && self.kinds[at - 1] == Kind::Blank {
            self.remove(at, at + 1);
        }
        while self.lines.len() > bs && self.kinds[self.lines.len() - 1] == Kind::Blank {
            let n = self.lines.len();
            self.remove(n - 1, n);
        }
        if at < self.lines.len() && at > bs {
            if let Some(lv) = self.level(at) {
                if blank[lv as usize] && self.kinds[at - 1] != Kind::Blank {
                    self.insert(at, vec![String::new()]);
                }
            }
        }
        // (the body's first group line gets no blank line above it unless the file had one there)
    }
}

/// One key of a list's order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// A numeric column (`3.3k`, `29M` read as numbers), largest first when `desc`.
    Column { col: usize, desc: bool },
    /// The name: a CSV's column `name` (else its first), or the line.
    Name(usize),
}

/// How the items of a list are ordered, found from both files: keys, each deciding where the ones before it tie
/// (welle's islands: by area, then by name; its monuments: by level, then by visitors). No keys: no order found --
/// an item goes where it stood among its group's (as far down the group, in proportion).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Order(pub Vec<Key>);

/// The fields of a CSV line (quotes understood).
pub fn csv_fields(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// A number as welle's lists write them: `6.7k`, `29M`, `1.2B`, `1500`; else None.
pub fn number(s: &str) -> Option<f64> {
    let t = s.trim().trim_matches('"');
    if t.is_empty() {
        return None;
    }
    let (n, mul) = match t.chars().last()? {
        'k' | 'K' => (&t[..t.len() - 1], 1e3),
        'M' => (&t[..t.len() - 1], 1e6),
        'B' | 'G' => (&t[..t.len() - 1], 1e9),
        _ => (t, 1.0),
    };
    let first = n.chars().next()?;
    if !(first.is_ascii_digit() || first == '-' || first == '.') {
        return None;
    }
    n.replace('_', "").parse::<f64>().ok().map(|v| v * mul)
}

/// A name to sort by: the first field without the files' marks (`- Omdurman [Khartoum]` -> `Omdurman`), compared as
/// the tools that write the lists sort (by code point, capitals first).
fn name_key(line: &str, csv: bool, col: usize) -> String {
    let f = if csv { csv_fields(line).into_iter().nth(col).unwrap_or_default() } else { line.to_string() };
    let f = f.trim().trim_start_matches("- ");
    let f = match f.rfind(" [") {
        Some(i) if f.ends_with(']') => &f[..i],
        _ => f,
    };
    f.to_string()
}

/// A line that belongs to the item above it, and moves with it: welle's `- Omdurman [Khartoum]`, a suburb under
/// its city.
pub fn is_child(line: &str) -> bool {
    line.starts_with("- ")
}

/// The line without its `- `: an item no longer under the city it is by.
fn unchild(line: &str) -> String {
    line.strip_prefix("- ").unwrap_or(line).to_string()
}

/// An item's name (its `- ` and `[...]` left out), and the city it is by (welle's `Omdurman [Khartoum]`), if any.
fn name_parts(s: &Side, line: &str) -> (String, Option<String>) {
    let f = if s.csv { csv_fields(line).into_iter().nth(s.name_col()).unwrap_or_default() } else { line.to_string() };
    let f = f.strip_prefix("- ").unwrap_or(&f);
    match f.rsplit_once(" [") {
        Some((n, r)) if r.ends_with(']') => (n.trim().to_string(), Some(r[..r.len() - 1].to_string())),
        _ => (f.trim().to_string(), None),
    }
}

/// Is `by` (of `X [by]`) the city named `name` (`Al Ahsa/Hofuf`: either)?
fn is_by(name: &str, by: &str) -> bool {
    name == by || name.split('/').any(|n| n.trim() == by)
}

/// The line after item `j` and its `- ` lines.
fn after_children(s: &Side, j: usize) -> usize {
    let mut e = j + 1;
    while e < s.lines.len() && s.kinds[e] == Kind::Item && is_child(&s.lines[e]) {
        e += 1;
    }
    e
}

/// The lines of the group at the end of `path` (the whole body when it is empty), if `s` has it.
fn group_range(s: &Side, path: &[(u8, String)]) -> Option<(usize, usize)> {
    if path.is_empty() {
        return Some((s.body_start(), s.lines.len()));
    }
    s.locate(path).map(|h| (h + 1, s.extent(h)))
}

/// Where an item goes among the own items of the group `range` (which exists): by the order, else as far down as it
/// stood (`frac`).
fn place(s: &Side, range: (usize, usize), line: &str, order: &Order, frac: f64) -> usize {
    let items = own_items(s, range.0, range.1);
    let end = || items.last().map_or(range.0, |&j| after_children(s, j));
    if order.0.is_empty() {
        let k = (frac * items.len() as f64).round() as usize;
        items.get(k).copied().unwrap_or_else(end)
    } else {
        items.iter().copied().find(|&j| goes_before(order, line, &s.lines[j], s.csv)).unwrap_or_else(end)
    }
}

/// Put an item into the group `range` of `s` (which exists): as a `- ` line under the city it is by when the group
/// has that city, else plain at its place. Returns its line.
fn put(s: &mut Side, range: (usize, usize), line: &str, order: &Order, frac: f64) -> usize {
    let plain = unchild(line);
    if let (_, Some(by)) = name_parts(s, &plain) {
        if let Some(p) = own_items(s, range.0, range.1).into_iter().find(|&j| is_by(&name_parts(s, &s.lines[j]).0, &by)) {
            let at = after_children(s, p);
            s.insert(at, vec![format!("- {plain}")]);
            return at;
        }
    }
    let at = place(s, range, &plain, order, frac);
    s.insert(at, vec![plain]);
    at
}

/// The plain items of the group `range` that are by the city at line `p` go under it as its `- ` lines (in their
/// order). Returns the city's line after.
fn adopt(s: &mut Side, range: (usize, usize), p: usize) -> usize {
    let name = name_parts(s, &s.lines[p]).0;
    let kids: Vec<usize> = own_items(s, range.0, range.1)
        .into_iter()
        .filter(|&j| j != p && matches!(name_parts(s, &s.lines[j]).1, Some(b) if is_by(&name, &b)))
        .collect();
    if kids.is_empty() {
        return p;
    }
    let texts: Vec<String> = kids.iter().map(|&j| format!("- {}", s.lines[j])).collect();
    for &j in kids.iter().rev() {
        s.remove(j, j + 1);
    }
    let p = p - kids.iter().filter(|&&j| j < p).count();
    let at = after_children(s, p);
    s.insert(at, texts);
    p
}

/// A line kept by hand, of no order: welle's `{Ruhr} Moers; Duisburg; ...`.
fn is_hand(line: &str) -> bool {
    line.starts_with('{')
}

/// The runs of ordered items of each group, in both files: what the order is found from.
fn runs<'a>(s: &'a Side) -> Vec<Vec<&'a str>> {
    let mut out: Vec<Vec<&str>> = vec![vec![]];
    for (j, k) in s.kinds.iter().enumerate() {
        match k {
            Kind::Item if !is_child(&s.lines[j]) && !is_hand(&s.lines[j]) => out.last_mut().unwrap().push(&s.lines[j]),
            Kind::Group { .. } => out.push(vec![]),
            _ => {}
        }
    }
    out.retain(|r| r.len() > 1);
    out
}

/// One key's comparison of two lines (Equal: it cannot tell them apart -- the same, or a value missing).
fn cmp_key(k: Key, a: &[String], b: &[String], na: &str, nb: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match k {
        Key::Column { col, desc } => match (a.get(col).and_then(|v| number(v)), b.get(col).and_then(|v| number(v))) {
            (Some(x), Some(y)) => {
                let o = x.partial_cmp(&y).unwrap_or(Equal);
                if desc { o.reverse() } else { o }
            }
            _ => Equal, // (an item with no value: not before nor after any -- it stays where its neighbours put it)
        },
        Key::Name(_) => na.cmp(nb),
    }
}

/// The list's order (see Order): key by key, the first that (nearly) no neighbouring pair of any group breaks and
/// some pair it decides -- numeric columns largest first, then smallest first, then the name -- among the pairs the keys before
/// it left tied; up to three.
pub fn detect_order(a: &Side, b: &Side) -> Order {
    let csv = a.csv;
    let rs: Vec<Vec<&str>> = runs(a).into_iter().chain(runs(b)).collect();
    let fields = |l: &str| if csv { csv_fields(l) } else { vec![] };
    let nc = a.name_col();
    let mut pairs: Vec<(Vec<String>, Vec<String>, String, String)> = rs
        .iter()
        .flat_map(|r| r.windows(2).map(|w| (fields(w[0]), fields(w[1]), name_key(w[0], csv, nc), name_key(w[1], csv, nc))).collect::<Vec<_>>())
        .collect();
    let ncol = pairs.iter().map(|p| p.0.len()).max().unwrap_or(0);
    let mut cands: Vec<Key> = vec![];
    for desc in [true, false] {
        // (a column of numbers: most of its values one)
        for c in 1..ncol {
            let have = pairs.iter().filter(|p| p.0.get(c).and_then(|v| number(v)).is_some()).count();
            if have * 20 >= pairs.len() {
                cands.push(Key::Column { col: c, desc });
            }
        }
    }
    cands.push(Key::Name(nc));
    let mut keys = vec![];
    while !pairs.is_empty() && keys.len() < 3 {
        // (a few pairs the other way are a hand's edits, or values rounded for the eye: up to 1 in 30 of those it
        //  decides; the key with the fewest such first, then the first in `cands`)
        let mut found: Option<(Key, f64)> = None;
        for &k in &cands {
            let (mut right, mut wrong) = (0usize, 0usize);
            for (x, y, nx, ny) in &pairs {
                match cmp_key(k, x, y, nx, ny) {
                    std::cmp::Ordering::Greater => wrong += 1,
                    std::cmp::Ordering::Less => right += 1,
                    _ => {}
                }
            }
            let bad = wrong as f64 / (right + wrong).max(1) as f64;
            if right > 0 && (wrong == 0 || (right >= 10 && wrong * 30 <= right + wrong)) && found.map_or(true, |(_, b)| bad < b) {
                found = Some((k, bad));
            }
        }
        let found = found.map(|(k, _)| k);
        let Some(k) = found else { break };
        keys.push(k);
        pairs.retain(|(x, y, nx, ny)| cmp_key(k, x, y, nx, ny) == std::cmp::Ordering::Equal);
        cands.retain(|&c| c != k);
    }
    Order(keys)
}

/// Does `new` go before `old` in the list's order? (After its equals: a tie keeps what was there first.)
fn goes_before(order: &Order, new: &str, old: &str, csv: bool) -> bool {
    let fields = |l: &str| if csv { csv_fields(l) } else { vec![] };
    let nc = order.0.iter().find_map(|k| if let Key::Name(c) = k { Some(*c) } else { None }).unwrap_or(0);
    let (a, b, na, nb) = (fields(new), fields(old), name_key(new, csv, nc), name_key(old, csv, nc));
    for &k in &order.0 {
        match cmp_key(k, &a, &b, &na, &nb) {
            std::cmp::Ordering::Less => return true,
            std::cmp::Ordering::Greater => return false,
            _ => {}
        }
    }
    false
}

/// A group line's name, to sort groups by when nothing else tells: `[XM] Abu Musa` -> `abu musa`.
fn group_label(line: &str) -> String {
    let t = line.trim();
    let rest = match t.find([']', '>']) {
        Some(i) if !t[i + 1..].trim().is_empty() => &t[i + 1..],
        _ => t,
    };
    rest.trim().to_lowercase()
}

/// Per level, do the files put a blank line before a group line of it? (Most such lines, in both files.)
pub fn blank_style(a: &Side, b: &Side) -> [bool; 3] {
    if a.dict {
        return [true, false, false]; // (a dictionary's sections: always one blank line between them)
    }
    let mut n = [(0usize, 0usize); 3];
    for s in [a, b] {
        let bs = s.body_start();
        for j in bs + 1..s.lines.len() {
            if let Some(lv) = s.level(j) {
                let e = &mut n[lv as usize];
                e.0 += 1;
                e.1 += (s.kinds[j - 1] == Kind::Blank) as usize;
            }
        }
    }
    n.map(|(all, blank)| all > 0 && blank * 2 > all)
}

/// Are a file's groups of `level` in order of their names (nearly all: welle puts "[ZZ] no country" last)?
fn labels_sorted(s: &Side, level: u8) -> bool {
    let mut prev: Option<String> = None;
    let (mut pairs, mut ok) = (0, 0);
    for j in s.body_start()..s.lines.len() {
        match s.level(j) {
            Some(l) if l == level => {
                let lab = group_label(&s.lines[j]);
                if let Some(p) = &prev {
                    pairs += 1;
                    ok += (*p <= lab) as usize;
                }
                prev = Some(lab);
            }
            Some(l) if l < level => prev = None,
            _ => {}
        }
    }
    pairs == 0 || ok * 20 >= pairs * 19
}

/// The top-level items of a group's own lines `a..` (up to its first subgroup): their lines.
fn own_items(s: &Side, a: usize, b: usize) -> Vec<usize> {
    let stop = (a..b).find(|&j| s.level(j).is_some()).unwrap_or(b);
    (a..stop).filter(|&j| s.kinds[j] == Kind::Item && !is_child(&s.lines[j])).collect()
}

/// A place in `src` by its groups (the group lines `heads`, outermost first), with what finds the place of a group
/// new to the other file: each level's groups in src's order, and the group lines' text.
struct Spot {
    path: Vec<(u8, String)>,
    sib_orders: Vec<Vec<String>>,
    header_texts: Vec<String>,
}

impl Spot {
    fn new(src: &Side, heads: &[usize]) -> Spot {
        let path: Vec<(u8, String)> = heads.iter().map(|&h| src.key(h)).collect();
        let mut sib_orders = vec![];
        let mut range = (src.body_start(), src.lines.len());
        for (d, &h) in heads.iter().enumerate() {
            sib_orders.push(src.children(range, path[d].0).into_iter().map(|j| src.key(j).1).collect());
            range = (h + 1, src.extent(h));
        }
        Spot { path, sib_orders, header_texts: heads.iter().map(|&h| src.lines[h].clone()).collect() }
    }
}

/// A spot's groups in `dst`: `Ok` the lines of its deepest group when dst has them all, else `Err` the first level
/// it lacks and the line where that group would go -- among its siblings by label where both files keep them so,
/// else after the ones before it in src.
fn find_spot(src: &Side, dst: &Side, sp: &Spot) -> Result<(usize, usize), (usize, usize)> {
    let path = &sp.path;
    let mut range = (dst.body_start(), dst.lines.len());
    let mut d = 0;
    while d < path.len() {
        match dst.children(range, path[d].0).into_iter().find(|&j| dst.key(j).1 == path[d].1) {
            Some(h) => {
                range = (h + 1, dst.extent(h));
                d += 1;
            }
            None => break,
        }
    }
    if d == path.len() {
        return Ok(range);
    }
    let lv = path[d].0;
    let sibs = dst.children(range, lv);
    // (a dictionary: the sections in the order of both halves read as one -- welle's pairs.py)
    let merged;
    let src_order = if src.dict {
        merged = crate::dict::merge_heads(&sp.sib_orders[d], &sibs.iter().map(|&j| dst.key(j).1).collect::<Vec<_>>(), &src.sections);
        &merged
    } else {
        &sp.sib_orders[d]
    };
    let at_src = |k: &str| src_order.iter().position(|x| x == k);
    let me = at_src(&path[d].1);
    let after = sibs.iter().rev().find(|&&s| matches!((at_src(&dst.key(s).1), me), (Some(x), Some(m)) if x < m));
    let before = sibs.iter().find(|&&s| matches!((at_src(&dst.key(s).1), me), (Some(x), Some(m)) if x > m));
    let by_label = !src.dict && labels_sorted(src, lv) && labels_sorted(dst, lv);
    let me_label = group_label(&sp.header_texts[d]);
    let pos = match (after, before) {
        _ if by_label && !sibs.is_empty() => match sibs.iter().find(|&&s| group_label(&dst.lines[s]) > me_label) {
            Some(&s) => s,
            None => dst.trimmed_extent(*sibs.last().unwrap()),
        },
        (Some(&s), _) => dst.trimmed_extent(s),
        (None, Some(&s)) => s,
        _ => match sibs.iter().find(|&&s| group_label(&dst.lines[s]) > me_label) {
            Some(&s) => s,
            None => match sibs.last() {
                Some(&s) => dst.trimmed_extent(s),
                None => {
                    let mut e = range.1;
                    while e > range.0 && dst.kinds[e - 1] == Kind::Blank {
                        e -= 1;
                    }
                    e
                }
            },
        },
    };
    Err((d, pos))
}

/// Line `i` of `src` in the other file: (the group line of src it is under; that group's line in `dst`, else the
/// line where the group would go; the end of the group there).
pub fn counterpart(src: &Side, dst: &Side, i: usize) -> Option<(usize, usize, usize)> {
    let heads = src.path_at(i + 1); // (a group line: itself)
    let h = *heads.last()?;
    Some(match find_spot(src, dst, &Spot::new(src, &heads)) {
        Ok((a, b)) => (h, a - 1, b),
        Err((_, pos)) => (h, pos, pos),
    })
}

/// Move the item at line `i` of `src` to `dst` (see the top of this file). Its `- ` lines stay, plain, at their place
/// in its group; a `- ` line moved goes plain, unless its city is in that group of `dst`; there, the items by it
/// become its `- ` lines. Returns its line in `dst`.
pub fn move_item(src: &mut Side, dst: &mut Side, i: usize, order: &Order, blank: &[bool; 3]) -> Option<usize> {
    if src.kinds.get(i) != Some(&Kind::Item) {
        return None;
    }
    if src.dict {
        return move_entry(src, dst, i, 1, blank);
    }
    let end = if is_child(&src.lines[i]) { i + 1 } else { after_children(src, i) };
    let heads = src.path_at(i);
    let sp = Spot::new(src, &heads);
    let path = sp.path.clone();
    // (how far down its group it stood: where it goes when the list has no order)
    let range = heads.last().map_or((src.body_start(), src.lines.len()), |&h| (h + 1, src.extent(h)));
    let mine = own_items(src, range.0, range.1);
    let frac = mine.iter().position(|&j| j == i).map_or(1.0, |k| k as f64 / mine.len().max(1) as f64);
    let line = unchild(&src.lines[i]);
    let kids: Vec<String> = src.lines[i + 1..end].to_vec();

    src.remove(i, end);
    src.mend(i, blank);
    // (its `- ` lines: plain now, at their place in the group)
    for k in &kids {
        if let Some(r) = group_range(src, &path) {
            put(src, r, k, order, frac);
        }
    }
    for d in (0..path.len()).rev() {
        if let Some(h) = src.locate(&path[..=d]) {
            let e = src.extent(h);
            if !src.has_items(h + 1, e) {
                src.remove(h, e);
                src.mend(h, blank);
            }
        }
    }

    // (in dst: the deepest group of the path it has, then the rest of the path made under it)
    let range = match find_spot(src, dst, &sp) {
        Ok(range) => range,
        Err((d, pos)) => {
            let lv = path[d].0;
            let lead = blank[lv as usize] && pos > dst.body_start() && dst.kinds[pos - 1] != Kind::Blank;
            let trail = pos < dst.lines.len() && dst.level(pos).map_or(false, |l| blank[l as usize]);
            let mut new: Vec<String> = vec![];
            if lead {
                new.push(String::new());
            }
            new.extend(sp.header_texts[d..].iter().cloned());
            let at_item = pos + new.len();
            new.push(line);
            if trail {
                new.push(String::new());
            }
            dst.insert(pos, new);
            return Some(at_item);
        }
    };

    // (the group is there: under its city, else among its own items by the order, else as far down as it stood)
    let at = put(dst, range, &line, order, frac);
    if is_child(&dst.lines[at]) {
        return Some(at);
    }
    let range = group_range(dst, &path).unwrap_or(range);
    Some(adopt(dst, range, at))
}

/// A dictionary entry's FREQ (its first word: 1, 2, 3; a line of none after them all).
pub fn freq(line: &str) -> u32 {
    line.trim_start_matches("- ").split(' ').next().and_then(|f| f.parse().ok()).unwrap_or(u32::MAX)
}

/// A dictionary's: move `n` lines from line `i` of `src` -- an entry, and `- ` lines right under it that go with it -- to
/// the same section of `dst` -- made, in the sections' order, if `dst` has none -- after the last family there of
/// FREQ <= its own (at the section's top if none); a section left empty taken out. A `- ` line moved goes plain; the
/// `- ` lines of a root moved that do not go with it stay where they are, plain. Returns the entry's line in `dst`.
fn move_entry(src: &mut Side, dst: &mut Side, i: usize, n: usize, blank: &[bool; 3]) -> Option<usize> {
    let (root, end) = (i, i + n);
    if !is_child(&src.lines[root]) {
        for j in end..after_children(src, root) {
            src.lines[j] = unchild(&src.lines[j]);
        }
    }
    let heads = src.path_at(root);
    let sp = Spot::new(src, &heads);
    let path = sp.path.clone();
    let mut family: Vec<String> = src.lines[root..end].to_vec();
    family[0] = unchild(&family[0]);
    let f = freq(&family[0]);
    // (where it goes: found before src changes -- the section order is both halves')
    let spot = find_spot(src, dst, &sp);
    src.remove(root, end);
    src.mend(root, blank);
    for d in (0..path.len()).rev() {
        if let Some(h) = src.locate(&path[..=d]) {
            let e = src.extent(h);
            if !src.has_items(h + 1, e) {
                src.remove(h, e);
                src.mend(h, blank);
            }
        }
    }
    match spot {
        Ok(range) => {
            let items = own_items(dst, range.0, range.1);
            let at = items.iter().rev().find(|&&j| freq(&dst.lines[j]) <= f).map_or_else(|| items.first().copied().unwrap_or(range.0), |&j| after_children(dst, j));
            dst.insert(at, family);
            Some(at)
        }
        Err((d, pos)) => {
            let lead = blank[0] && pos > dst.body_start() && dst.kinds[pos - 1] != Kind::Blank;
            let trail = pos < dst.lines.len() && dst.level(pos).is_some() && blank[0];
            let mut new: Vec<String> = vec![];
            if lead {
                new.push(String::new());
            }
            new.extend(sp.header_texts[d..].iter().cloned());
            let at = pos + new.len();
            new.extend(family);
            if trail {
                new.push(String::new());
            }
            dst.insert(pos, new);
            Some(at)
        }
    }
}

/// Take out every group with no item left (its heading, and the blank lines then too many). Whether any was.
pub fn drop_empty_groups(s: &mut Side) -> bool {
    let blank = blank_style(s, s);
    let mut any = false;
    while let Some(h) = (s.body_start()..s.lines.len()).rev().find(|&h| s.level(h).is_some() && !s.has_items(h + 1, s.extent(h))) {
        let e = s.extent(h);
        s.remove(h, e);
        s.mend(h, &blank);
        any = true;
    }
    any
}

/// Move every item of the group opened at line `h` of `src` (its subgroups' too). Returns the first one's line in `dst`.
pub fn move_group(src: &mut Side, dst: &mut Side, h: usize, order: &Order, blank: &[bool; 3]) -> Option<usize> {
    if src.level(h).is_none() {
        return None;
    }
    let lv = src.level(h).unwrap();
    let mut path: Vec<(u8, String)> = src.path_at(h).iter().map(|&j| src.key(j)).filter(|(l, _)| *l < lv).collect();
    path.push(src.key(h));
    let mut first = None;
    while let Some(h) = src.locate(&path) {
        let e = src.extent(h);
        let Some(i) = (h + 1..e).find(|&j| src.kinds[j] == Kind::Item) else { break };
        let got = if src.dict {
            let n = after_children(src, i) - i; // (a whole section: its families as they are)
            move_entry(src, dst, i, n, blank)
        } else {
            move_item(src, dst, i, order, blank)
        };
        first = first.or(got);
    }
    first
}

/// Move the items (and whole groups) on lines `a..=b` of `src`, the last first. Returns the line in `dst` to show.
pub fn move_lines(src: &mut Side, dst: &mut Side, a: usize, b: usize, order: &Order, blank: &[bool; 3]) -> Option<usize> {
    let mut last = None;
    let b = b.min(src.lines.len().saturating_sub(1));
    if src.dict {
        // (each entry on the lines, a root with those of its `- ` lines that are on them too; a section whole, its
        // entries on them with it; the first first, so that equal FREQs keep their order)
        let mut at: Vec<(usize, usize)> = vec![]; // (line, how many go together; 0: a section)
        let mut i = a;
        while i <= b && i < src.lines.len() {
            let n = match src.kinds[i] {
                Kind::Group { .. } => {
                    at.push((i, 0));
                    src.extent(i) - i
                }
                Kind::Item => {
                    let n = if is_child(&src.lines[i]) { 1 } else { after_children(src, i).min(b + 1) - i };
                    at.push((i, n));
                    n
                }
                _ => 1,
            };
            i += n.max(1);
        }
        if src.sections.is_empty() {
            // (no index: the order they stand in now, a section emptied on the way too)
            src.sections = src.kinds.iter().filter_map(|k| if let Kind::Group { key, .. } = k { Some(key.clone()) } else { None }).enumerate().map(|(i, k)| (k, i)).collect();
        }
        let all = src.lines.len();
        for &(i, n) in &at {
            let i = i - (all - src.lines.len()); // (what went before it is gone)
            let had = dst.lines.len();
            let got = if n == 0 { move_group(src, dst, i, order, blank) } else { move_entry(src, dst, i, n, blank) };
            last = match (last, got) {
                (Some(l), Some(g)) if g <= l => Some(l + dst.lines.len() - had), // (put above the first one's line)
                (l, g) => l.or(g),
            };
        }
        return last;
    }
    for i in (a..=b).rev() {
        if i >= src.lines.len() {
            continue;
        }
        let got = match src.kinds[i] {
            Kind::Item => move_item(src, dst, i, order, blank),
            Kind::Group { .. } => move_group(src, dst, i, order, blank),
            _ => None,
        };
        last = got.or(last);
    }
    last
}

/// Order the rows of the group the cursor's line `i` is in (the innermost; the whole body when there are no groups --
/// in a text, not a list, only the block of rows round `i`)
/// alphabetically by name: each run of the group's own items -- not those of a group inside it -- sorted in place,
/// an item's `- ` lines going with it. Blank lines, comments, hand lines (`{Ruhr} ...`) and inner groups stay where they
/// are and part the runs. The group line (none: the body) and how many items it orders; None if it has none.
pub fn sort_group(s: &mut Side, i: usize) -> Option<(Option<usize>, usize)> {
    let i = i.min(s.lines.len().saturating_sub(1));
    let h = if matches!(s.kinds.get(i), Some(Kind::Group { .. })) { Some(i) } else { s.path_at(i).last().copied() };
    let (a, b) = match h {
        Some(h) => (h + 1, s.trimmed_extent(h)),
        // (a text of no groups -- a grammar's rules, whose blocks between comments can be in an order that means
        //  something: the adjectives' kinds -- only the block the cursor is in, between blank lines and comments)
        None if !s.csv => {
            if s.kinds.get(i) != Some(&Kind::Item) {
                return None;
            }
            let mut a = i;
            while a > 0 && s.kinds[a - 1] == Kind::Item {
                a -= 1;
            }
            let mut b = i + 1;
            while b < s.lines.len() && s.kinds[b] == Kind::Item {
                b += 1;
            }
            (a, b)
        }
        None => (s.body_start(), s.lines.len()),
    };
    let n = sort_runs(s, a, b, true);
    if n == 0 {
        return None;
    }
    Some((h, n))
}

/// The selected lines `a..=z`, alphabetically by name: as sort_group does a group's, each run of items between the
/// lines that stay (group lines, blank lines, comments, `{...}`) sorted in place, `- ` lines with their item. How many
/// items it orders.
pub fn sort_lines(s: &mut Side, a: usize, z: usize) -> usize {
    let b = (z + 1).min(s.lines.len());
    sort_runs(s, a.min(b), b, false)
}

/// Sort each run of items in `a..b` by name (see sort_group); `skip_inner`: a group line's rows are left as they are
/// (else a group line only parts two runs). How many items.
fn sort_runs(s: &mut Side, a: usize, b: usize, skip_inner: bool) -> usize {
    let col = s.name_col();
    let (mut n, mut j) = (0, a);
    while j < b {
        if s.kinds[j] != Kind::Item || is_hand(&s.lines[j]) {
            j = if skip_inner && s.level(j).is_some() { s.extent(j).min(b) } else { j + 1 }; // (an inner group: its rows are its own)
            continue;
        }
        if is_child(&s.lines[j]) {
            j += 1; // (a `- ` line whose item is above the selection: stays under it)
            continue;
        }
        let start = j;
        let mut blocks: Vec<Vec<String>> = vec![];
        while j < b && s.kinds[j] == Kind::Item && !is_hand(&s.lines[j]) {
            let e = after_children(s, j).min(b);
            blocks.push(s.lines[j..e].to_vec());
            j = e;
        }
        let key = |bl: &Vec<String>| {
            let k = name_key(&bl[0], s.csv, col);
            (k.to_lowercase(), k)
        };
        blocks.sort_by_cached_key(key);
        n += blocks.len();
        let sorted: Vec<String> = blocks.into_iter().flatten().collect();
        s.lines.splice(start..j, sorted);
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "# a list\nname,pop\n";

    fn pair(main: &str, more: &str) -> (Side, Side, Order, [bool; 3]) {
        let a = Side::new(&format!("{HEAD}{main}"), true);
        let b = Side::new(&format!("{HEAD}{more}"), true);
        let o = detect_order(&a, &b);
        let bl = blank_style(&a, &b);
        (a, b, o, bl)
    }

    fn body(s: &Side) -> String {
        s.text()[HEAD.len()..].to_string()
    }

    #[test]
    fn sorts_a_texts_block_only() {
        let mut s = Side::new("# rules\nzeta = 1\nalpha = 2\n\n# kinds, in order\nsize\nopinion\n", false);
        let at = s.lines.iter().position(|l| l == "alpha = 2").unwrap();
        assert_eq!(sort_group(&mut s, at), Some((None, 2)));
        assert_eq!(s.text(), "# rules\nalpha = 2\nzeta = 1\n\n# kinds, in order\nsize\nopinion\n");
    }

    #[test]
    fn sorts_selected_lines() {
        let mut s = Side::new(&format!("{HEAD}[A] A\nd,1\nc,2\nb,3\n- b2 [b],4\na,5\n\n[B] B\nz,1\ny,2\n"), true);
        // c..a selected: d stays first; across a group line each side sorts on its own
        let (c, a) = (at(&s, "c,"), at(&s, "a,"));
        assert_eq!(sort_lines(&mut s, c, a), 3);
        assert_eq!(body(&s), "[A] A\nd,1\na,5\nb,3\n- b2 [b],4\nc,2\n\n[B] B\nz,1\ny,2\n");
        let (d, z) = (at(&s, "d,"), at(&s, "y,"));
        assert_eq!(sort_lines(&mut s, d, z), 6);
        // from a `- ` line: it stays under its item
        let (b2, d) = (at(&s, "- b2"), at(&s, "d,"));
        let before = body(&s);
        sort_lines(&mut s, b2, d);
        assert_eq!(body(&s), before);
        assert_eq!(body(&s), "[A] A\na,5\nb,3\n- b2 [b],4\nc,2\nd,1\n\n[B] B\ny,2\nz,1\n");
    }

    #[test]
    fn sorts_a_group() {
        let mut s = Side::new(&format!("{HEAD}[A] A\nzed,1\n- sub [zed],2\nAlpha,3\nbeta,4\n\n[A-X] inner\nz,1\ny,2\n\n[B] B\nq,1\np,2\n"), true);
        let i = at(&s, "beta");
        let got = sort_group(&mut s, i);
        assert_eq!(got.map(|g| g.1), Some(3));
        assert_eq!(body(&s), "[A] A\nAlpha,3\nbeta,4\nzed,1\n- sub [zed],2\n\n[A-X] inner\nz,1\ny,2\n\n[B] B\nq,1\np,2\n");
        // on the inner group's line: only its rows
        let i = at(&s, "[A-X]");
        sort_group(&mut s, i);
        assert!(body(&s).contains("[A-X] inner\ny,2\nz,1\n\n[B] B\nq,1\np,2"));
        // no rows of its own
        let mut e = Side::new(&format!("{HEAD}[A] A\n[A-X] inner\nx,1\n"), true);
        assert_eq!(sort_group(&mut e, 0 + HEAD.lines().count()), None);
    }

    #[test]
    fn numbers() {
        assert_eq!(number("6.7k"), Some(6700.0));
        assert_eq!(number("29M"), Some(29e6));
        assert_eq!(number("Q123"), None);
        assert_eq!(number(""), None);
        assert_eq!(csv_fields("a,\"b,c\",d"), vec!["a", "b,c", "d"]);
    }

    #[test]
    fn order_found() {
        let (_, _, o, _) = pair("[A] A\nx,30\ny,20\n", "[A] A\nz,25\nw,5\n\n[B] B\nq,9k\nr,1k\n");
        assert_eq!(o, Order(vec![Key::Column { col: 1, desc: true }]));
    }

    /// The line of `s` that starts with `t`.
    fn at(s: &Side, t: &str) -> usize {
        s.lines.iter().position(|l| l.starts_with(t)).unwrap()
    }

    #[test]
    fn counterparts() {
        let (a, b, _, _) = pair("[A] A\nx,9\n\n[C] C\ny,5\n", "[A] A\nz,3\nw,2\n\n[B] B\nq,1\n\n[C] C\nr,1\n");
        // the same group: its line there (and its end)
        assert_eq!(counterpart(&b, &a, at(&b, "w")), Some((at(&b, "[A]"), at(&a, "[A]"), at(&a, "[C]"))));
        assert_eq!(counterpart(&b, &a, at(&b, "[C]")).map(|c| c.1), Some(at(&a, "[C]")));
        // a group the other lacks: where it would go (between A and C)
        assert_eq!(counterpart(&b, &a, at(&b, "q")).map(|c| c.1), Some(at(&a, "[C]")));
        // above every group: none
        assert_eq!(counterpart(&b, &a, 0), None);
    }

    #[test]
    fn children_stay_plain() {
        // Bigtown leaves more: its `- ` line stays, plain, at its place by population
        let (mut a, mut b, o, bl) = pair("[A] A\nx,900\n", "[A] A\nBigtown,500\n- Sub [Bigtown],90\nmid,200\nlow,50\n");
        { let i = at(&b, "Bigtown"); move_item(&mut b, &mut a, i, &o, &bl) };
        assert_eq!(body(&a), "[A] A\nx,900\nBigtown,500\n");
        assert_eq!(body(&b), "[A] A\nmid,200\nSub [Bigtown],90\nlow,50\n");
    }

    #[test]
    fn child_moved_alone() {
        // a `- ` line moved on its own goes plain...
        let (mut a, mut b, o, bl) = pair("[A] A\nBigtown,500\n- Sub [Bigtown],90\n", "[A] A\nmid,200\nlow,50\n");
        { let i = at(&a, "- Sub"); move_item(&mut a, &mut b, i, &o, &bl) };
        assert_eq!(body(&a), "[A] A\nBigtown,500\n");
        assert_eq!(body(&b), "[A] A\nmid,200\nSub [Bigtown],90\nlow,50\n");
        // ...and under its city when that is there
        let (mut a, mut b, o, bl) = pair("[A] A\nx,900\nSub [Bigtown],90\n", "[A] A\nBigtown,500\nlow,50\n");
        { let i = at(&a, "Sub"); move_item(&mut a, &mut b, i, &o, &bl) };
        assert_eq!(body(&b), "[A] A\nBigtown,500\n- Sub [Bigtown],90\nlow,50\n");
    }

    #[test]
    fn city_arriving_takes_its_children() {
        let (mut a, mut b, o, bl) = pair("[A] A\nx,900\nmid,200\nSub [Bigtown],90\n", "[A] A\nBigtown,500\nlow,50\n");
        let got = { let i = at(&b, "Bigtown"); move_item(&mut b, &mut a, i, &o, &bl) };
        assert_eq!(body(&a), "[A] A\nx,900\nBigtown,500\n- Sub [Bigtown],90\nmid,200\n");
        assert_eq!(got, Some(at(&a, "Bigtown")));
        // and back: the child stays, plain
        { let i = at(&a, "Bigtown"); move_item(&mut a, &mut b, i, &o, &bl) };
        assert_eq!(body(&a), "[A] A\nx,900\nmid,200\nSub [Bigtown],90\n");
    }

    #[test]
    fn into_existing_group_by_order() {
        let (mut a, mut b, o, bl) = pair("[A] A\nx,30\n", "[A] A\nz,25\nw,5\n");
        let last = b.lines.len() - 1;
        let at = move_item(&mut b, &mut a, last, &o, &bl).unwrap();
        assert_eq!(body(&a), "[A] A\nx,30\nw,5\n");
        assert_eq!(a.lines[at], "w,5");
        assert_eq!(body(&b), "[A] A\nz,25\n");
    }

    #[test]
    fn new_group_made_in_place_and_empty_one_dropped() {
        let more = "[A] Alpha\na1,9\na2,8\n\n[B] Beta\nb1,7\n\n[C] Gamma\nc1,6\nc2,5\n";
        let (mut a, mut b, o, bl) = pair("[A] Alpha\na0,10\n\n[C] Gamma\nc0,7\n", more);
        let i = b.lines.iter().position(|l| l == "b1,7").unwrap();
        move_item(&mut b, &mut a, i, &o, &bl).unwrap();
        assert_eq!(body(&a), "[A] Alpha\na0,10\n\n[B] Beta\nb1,7\n\n[C] Gamma\nc0,7\n");
        assert_eq!(body(&b), "[A] Alpha\na1,9\na2,8\n\n[C] Gamma\nc1,6\nc2,5\n");
        // (the last group of a file: no blank line left at the end)
        let i = b.lines.iter().position(|l| l == "c1,6").unwrap();
        move_item(&mut b, &mut a, i, &o, &bl);
        let i = b.lines.iter().position(|l| l == "c2,5").unwrap();
        move_item(&mut b, &mut a, i, &o, &bl);
        assert_eq!(body(&b), "[A] Alpha\na1,9\na2,8\n");
        assert_eq!(body(&a), "[A] Alpha\na0,10\n\n[B] Beta\nb1,7\n\n[C] Gamma\nc0,7\nc1,6\nc2,5\n");
    }

    #[test]
    fn into_empty_file_and_states() {
        let more = "[US] United States\n[US-AL] Alabama\nh,330k\nm,320k\n[US-AZ] Arizona\np,1.6M\n\n[UY] Uruguay\nmo,1.3M\n";
        let (mut a, mut b, o, bl) = pair("", more);
        let i = b.lines.iter().position(|l| l == "m,320k").unwrap();
        move_item(&mut b, &mut a, i, &o, &bl).unwrap();
        assert_eq!(body(&a), "[US] United States\n[US-AL] Alabama\nm,320k\n");
        let i = b.lines.iter().position(|l| l == "mo,1.3M").unwrap();
        move_item(&mut b, &mut a, i, &o, &bl).unwrap();
        assert_eq!(body(&a), "[US] United States\n[US-AL] Alabama\nm,320k\n\n[UY] Uruguay\nmo,1.3M\n");
        let i = b.lines.iter().position(|l| l == "p,1.6M").unwrap();
        move_item(&mut b, &mut a, i, &o, &bl).unwrap();
        assert_eq!(body(&a), "[US] United States\n[US-AL] Alabama\nm,320k\n[US-AZ] Arizona\np,1.6M\n\n[UY] Uruguay\nmo,1.3M\n");
        assert_eq!(body(&b), "[US] United States\n[US-AL] Alabama\nh,330k\n");
    }

    #[test]
    fn whole_group_moves() {
        let (mut a, mut b, o, bl) = pair("[A] A\nx,30\n", "[A] A\nz,25\n\n[B] B\nq,9\nr,1\n");
        let h = b.lines.iter().position(|l| l == "[B] B").unwrap();
        move_group(&mut b, &mut a, h, &o, &bl);
        assert_eq!(body(&a), "[A] A\nx,30\n\n[B] B\nq,9\nr,1\n");
        assert_eq!(body(&b), "[A] A\nz,25\n");
    }

    fn dpair(main: &str, more: &str) -> (Side, Side, Order, [bool; 3]) {
        let a = Side::of(main, Format::Dict);
        let b = Side::of(more, Format::Dict);
        let bl = blank_style(&a, &b);
        (a, b, Order::default(), bl)
    }

    #[test]
    fn dictionary_kinds() {
        let s = Side::of("# a\n1 N x = 1\n- 2 N y = 2\n\n# s t (u)\n3 N z = 3\n", Format::Dict);
        assert_eq!(s.kinds[0], Kind::Group { level: 0, key: "# a".into() });
        assert_eq!(s.kinds[4], Kind::Group { level: 0, key: "# s t (u)".into() });
        assert_eq!((s.kinds[1].clone(), s.kinds[3].clone()), (Kind::Item, Kind::Blank));
        assert_eq!(freq("- 2 N y = 2"), 2);
        let p = std::path::Path::new("/x/dictionaries/de/life/animals.main.txt");
        assert_eq!(Format::guess(p, ""), Format::Dict);
        assert_eq!(Format::guess(std::path::Path::new("/x/cities.main.csv"), ""), Format::Csv);
        assert_eq!(Format::guess(std::path::Path::new("/x/a.main.txt"), "# a\n1 N x = 1\n"), Format::Dict);
        assert_eq!(Format::guess(std::path::Path::new("/x/a.main.txt"), "[A] a\nx\n"), Format::Text);
    }

    #[test]
    fn entry_moves_alone_by_freq() {
        let (mut a, mut b, o, bl) = dpair("# a\n1 N x = 1\n- 2 N xx = 1b\n2 N y = 2\n\n# c\n1 N z = 3\n", "# a\n3 N q = 4\n3 N r = 5\n");
        // a root moved: it alone, into more's section at its FREQ place (before the 3s); its `- ` line stays, plain
        let got = move_lines(&mut a, &mut b, 1, 1, &o, &bl);
        assert_eq!(a.text(), "# a\n2 N xx = 1b\n2 N y = 2\n\n# c\n1 N z = 3\n");
        assert_eq!(b.text(), "# a\n1 N x = 1\n3 N q = 4\n3 N r = 5\n");
        assert_eq!(got, Some(1));
        // a `- ` line moved: it alone, plain; the root and its other `- ` lines stay as they are
        let (mut a, mut b, o, bl) = dpair("# a\n1 N x = 1\n- 2 N x1 = 1\n- 3 N x2 = 2\n- 3 N x3 = 3\n\n# c\n1 N z = 3\n", "# a\n1 N p = 4\n- 3 N pp = 4\n3 N q = 4\n");
        let i = at(&a, "- 3 N x2");
        move_lines(&mut a, &mut b, i, i, &o, &bl);
        assert_eq!(a.text(), "# a\n1 N x = 1\n- 2 N x1 = 1\n- 3 N x3 = 3\n\n# c\n1 N z = 3\n");
        assert_eq!(b.text(), "# a\n1 N p = 4\n- 3 N pp = 4\n3 N q = 4\n3 N x2 = 2\n");
        // the root and its first `- ` line selected: the two together, the other `- ` line stays, plain
        move_lines(&mut a, &mut b, 1, 2, &o, &bl);
        assert_eq!(a.text(), "# a\n3 N x3 = 3\n\n# c\n1 N z = 3\n");
        assert_eq!(b.text(), "# a\n1 N p = 4\n- 3 N pp = 4\n1 N x = 1\n- 2 N x1 = 1\n3 N q = 4\n3 N x2 = 2\n");
        let (mut a, mut b, o, bl) = dpair("# a\n2 N y = 2\n\n# c\n1 N z = 3\n", "# a\n1 N x = 1\n- 2 N xx = 1b\n3 N q = 4\n3 N r = 5\n");
        // a 3 into main: after the last of FREQ <= 3
        let i = at(&b, "3 N r");
        move_item(&mut b, &mut a, i, &o, &bl);
        assert_eq!(a.text(), "# a\n2 N y = 2\n3 N r = 5\n\n# c\n1 N z = 3\n");
        // a section made in more, in the sections' order, a blank line between; the emptied one in main taken out
        let i = at(&a, "1 N z");
        move_item(&mut a, &mut b, i, &o, &bl);
        assert_eq!(a.text(), "# a\n2 N y = 2\n3 N r = 5\n");
        assert_eq!(b.text(), "# a\n1 N x = 1\n- 2 N xx = 1b\n3 N q = 4\n\n# c\n1 N z = 3\n");
        // a whole section, its families as they are: before the one after it
        let (mut a, mut b, o, bl) = dpair("# a\n1 N x = 1\n\n# b\n1 N y = 2\n- 2 N w = 3\n\n# c\n1 N z = 3\n", "# a\n3 N q = 4\n\n# c\n3 N r = 5\n");
        let h = at(&a, "# b");
        move_lines(&mut a, &mut b, h, h, &o, &bl);
        assert_eq!(a.text(), "# a\n1 N x = 1\n\n# c\n1 N z = 3\n");
        assert_eq!(b.text(), "# a\n3 N q = 4\n\n# b\n1 N y = 2\n- 2 N w = 3\n\n# c\n3 N r = 5\n");
        // into an empty more, and a section placed before the first
        let (mut a, mut b, o, bl) = dpair("# a\n1 N x = 1\n\n# b\n1 N y = 2\n", "");
        let i = at(&a, "1 N y");
        move_item(&mut a, &mut b, i, &o, &bl);
        assert_eq!(b.text(), "# b\n1 N y = 2\n");
        let i = at(&a, "1 N x");
        move_item(&mut a, &mut b, i, &o, &bl);
        assert_eq!(b.text(), "# a\n1 N x = 1\n\n# b\n1 N y = 2\n");
        assert_eq!(a.text(), "");
        // several lines selected: those entries, a `- ` line without its root plain
        let (mut a, mut b, o, bl) = dpair("# a\n1 N x = 1\n- 2 N xx = 1b\n2 N y = 2\n3 N z = 3\n", "# a\n3 N q = 4\n");
        assert_eq!(move_lines(&mut a, &mut b, 2, 3, &o, &bl), Some(1));
        assert_eq!(a.text(), "# a\n1 N x = 1\n3 N z = 3\n");
        assert_eq!(b.text(), "# a\n2 N xx = 1b\n2 N y = 2\n3 N q = 4\n");
        // over two sections (the second by its heading: whole), both emptied by it; the line shown is the first one's, wherever the others land
        let (mut a, mut b, o, bl) = dpair("# a\n3 N x = 1\n- 3 N xx = 1\n1 N y = 2\n\n# b\n2 N z = 3\n2 N w = 4\n", "");
        assert_eq!(move_lines(&mut a, &mut b, 1, 6, &o, &bl), Some(2));
        assert_eq!(a.text(), "");
        assert_eq!(b.text(), "# a\n1 N y = 2\n3 N x = 1\n- 3 N xx = 1\n\n# b\n2 N z = 3\n2 N w = 4\n");
        // a section emptied before: the next one after it all the same, by the concept index
        let (mut a, mut b, o, bl) = dpair("# b\n2 N z = 3\n", "# a\n1 N y = 2\n");
        a.sections = [("# a".to_string(), 0), ("# b".to_string(), 1)].into();
        move_item(&mut a, &mut b, 1, &o, &bl);
        assert_eq!(b.text(), "# a\n1 N y = 2\n\n# b\n2 N z = 3\n");
    }

    #[test]
    fn empty_sections_dropped() {
        let mut s = Side::of("# a\n1 N x = 1\n\n# b\n\n# c\n1 N z = 3\n\n# d\n", Format::Dict);
        assert!(drop_empty_groups(&mut s));
        assert_eq!(s.text(), "# a\n1 N x = 1\n\n# c\n1 N z = 3\n");
    }

    #[test]
    fn group_before_the_first() {
        let (mut a, mut b, o, bl) = pair("[B] B\nq,9\n", "[A] A\nz,25\n\n[B] B\nr,1\n");
        move_item(&mut b, &mut a, 3, &o, &bl);
        assert_eq!(body(&a), "[A] A\nz,25\n\n[B] B\nq,9\n");
        assert_eq!(body(&b), "[B] B\nr,1\n");
    }
}

/// On welle's own lists (when they are there): an item moved to the other file and back leaves both files as they
/// were -- the order, the groups, the blank lines. `cargo test -- --ignored`
#[cfg(test)]
mod welle {
    use super::*;
    const DIR: &str = "../welle/data/map";

    #[test]
    #[ignore]
    fn round_trips() {
        let Ok(rd) = std::fs::read_dir(DIR) else { return };
        let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".main.csv")).collect();
        names.sort();
        let mut checked = 0;
        for n in names {
            let main = std::fs::read_to_string(format!("{DIR}/{n}")).unwrap();
            let more = std::fs::read_to_string(format!("{DIR}/{}", n.replace(".main.", ".more."))).unwrap();
            let a0 = Side::new(&main, true);
            let b0 = Side::new(&more, true);
            let order = detect_order(&a0, &b0);
            let blank = blank_style(&a0, &b0);
            // (every 97th item of more, and every item of main)
            let picks: Vec<(bool, usize)> = b0.kinds.iter().enumerate().filter(|(_, k)| **k == Kind::Item).map(|(i, _)| (false, i)).step_by(97)
                .chain(a0.kinds.iter().enumerate().filter(|(_, k)| **k == Kind::Item).map(|(i, _)| (true, i)))
                .collect();
            let mut bad = 0;
            for (from_main, i) in picks.iter().copied().take(60) {
                let (mut a, mut b) = (a0.clone(), b0.clone());
                let (src, dst) = if from_main { (&mut a, &mut b) } else { (&mut b, &mut a) };
                let line = src.lines[i].clone();
                let at = move_item(src, dst, i, &order, &blank).unwrap();
                // (the same item; a `- ` line under its city only in the file that has the city)
                assert_eq!(unchild(&dst.lines[at]), unchild(&line));
                let back = move_item(dst, src, at, &order, &blank).unwrap();
                assert_eq!(src.lines[back], line);
                if a.text() != main || b.text() != more {
                    bad += 1;
                    if bad <= 2 {
                        eprintln!("{n}: `{line}` does not come back the same ({order:?})");
                        let (x, y) = if from_main { (&a, &main) } else { (&b, &more) };
                        let d = x.lines.iter().zip(y.split('\n')).position(|(p, q)| p != q);
                        eprintln!("   first differing line {d:?}");
                        if let Some(d) = d {
                            let o: Vec<&str> = y.split('\n').collect();
                            eprintln!("   was: {:?}", &o[d.saturating_sub(2)..(d + 3).min(o.len())]);
                            eprintln!("   now: {:?}", &x.lines[d.saturating_sub(2)..(d + 3).min(x.lines.len())]);
                        }
                    }
                }
                checked += 1;
            }
            eprintln!("{n}: {} picks, {bad} not the same, order {order:?}, blank {blank:?}", picks.len().min(60));
        }
        assert!(checked > 0);
    }
}

/// On welle's dictionaries (when they are there): a family moved to the other half and back leaves both halves as
/// they were whenever its FREQ place is where it stood (after the last family of FREQ <= its own), and always keeps
/// every family, the sections and their blank lines. `cargo test -- --ignored`
#[cfg(test)]
mod welle_dicts {
    use super::*;
    const DIR: &str = "../welle/data/dictionaries";

    /// The sections as (heading, families) -- what a move must keep, whatever the order of equal FREQs.
    fn shape(s: &Side) -> Vec<(String, Vec<String>)> {
        let mut out: Vec<(String, Vec<String>)> = vec![];
        for (j, k) in s.kinds.iter().enumerate() {
            match k {
                Kind::Group { key, .. } => out.push((key.clone(), vec![])),
                Kind::Item if !is_child(&s.lines[j]) => {
                    let e = after_children(s, j);
                    if let Some(last) = out.last_mut() {
                        last.1.push(s.lines[j..e].join("\n"));
                    }
                }
                _ => {}
            }
        }
        for o in &mut out {
            o.1.sort();
        }
        out
    }

    /// Well formed as welle writes the halves: no empty section, one blank line before every section but the
    /// first, none elsewhere, none at the end.
    fn well_formed(s: &Side) -> bool {
        let bs = s.body_start();
        (bs..s.lines.len()).all(|j| match s.kinds[j] {
            Kind::Blank => j + 1 < s.lines.len() && matches!(s.kinds[j + 1], Kind::Group { .. }) && j > bs,
            Kind::Group { .. } => (j == bs || s.kinds[j - 1] == Kind::Blank) && j + 1 < s.lines.len() && s.kinds[j + 1] == Kind::Item,
            _ => true,
        })
    }

    #[test]
    #[ignore]
    fn round_trips() {
        let Ok(out) = std::process::Command::new("find").args([DIR, "-name", "*.main.txt"]).output() else { return };
        let mut mains: Vec<String> = String::from_utf8(out.stdout).unwrap().lines().filter(|l| !l.contains("/_")).map(str::to_string).collect();
        mains.sort();
        let (mut checked, mut same, mut expected_same) = (0, 0, 0);
        for (n, m) in mains.iter().enumerate() {
            if n % 3 != 0 {
                continue; // (a third of the topics: enough)
            }
            let main = std::fs::read_to_string(m).unwrap();
            let more = std::fs::read_to_string(m.replace(".main.", ".more.")).unwrap_or_default();
            let mut a0 = Side::of(&main, Format::Dict);
            let mut b0 = Side::of(&more, Format::Dict);
            let index = crate::dict::siblings(std::path::Path::new(m)).and_then(|t| t.concepts);
            a0.sections = crate::dict::concept_order(index.as_deref());
            b0.sections = a0.sections.clone();
            let blank = blank_style(&a0, &b0);
            assert!(well_formed(&a0) && well_formed(&b0), "{m}: not as welle writes them");
            let entries = |s: &Side, main: bool| -> Vec<(bool, usize)> { s.kinds.iter().enumerate().filter(|(_, k)| **k == Kind::Item).map(|(j, _)| (main, j)).collect() };
            let items = |s: &Side| -> Vec<String> { s.kinds.iter().zip(&s.lines).filter(|(k, _)| **k == Kind::Item).map(|(_, l)| l.clone()).collect() };
            let picks: Vec<(bool, usize)> = entries(&a0, true).into_iter().step_by(7).chain(entries(&b0, false).into_iter().step_by(11)).take(40).collect();
            for (from_main, i) in picks {
                let (mut a, mut b) = (a0.clone(), b0.clone());
                let (src, dst) = if from_main { (&mut a, &mut b) } else { (&mut b, &mut a) };
                let line = src.lines[i].clone();
                let root = !is_child(&line);
                let kids = if root { after_children(src, i) - i - 1 } else { 0 };
                // (what must be left: every other entry as it was, its own `- ` lines plain -- and in dst one more)
                let nth = src.kinds[..i].iter().filter(|k| **k == Kind::Item).count();
                let mut left = items(src);
                left.remove(nth);
                left[nth..nth + kids].iter_mut().for_each(|l| *l = unchild(l));
                let there = items(dst);
                // (an entry of no `- ` lines comes back -- and exactly there when it stands after
                // the last family of FREQ <= its own, and before every other)
                let f = freq(&line);
                let sec = src.path_at(i);
                let own = own_items(src, sec[0] + 1, src.extent(sec[0]));
                let returns = root && kids == 0;
                let fits = returns && {
                    let k = own.iter().position(|&j| j == i).unwrap();
                    own[k + 1..].iter().all(|&j| freq(&src.lines[j]) > f) && (k == 0 || freq(&src.lines[own[k - 1]]) <= f)
                };
                let at = move_item(src, dst, i, &Order::default(), &blank).unwrap();
                assert_eq!(dst.lines[at], unchild(&line));
                assert_eq!(items(src), left, "{m}: `{line}` moved: more than it changed");
                let mut now = items(dst);
                now.remove(dst.kinds[..at].iter().filter(|k| **k == Kind::Item).count());
                assert_eq!(now, there, "{m}: `{line}` moved: the other file's entries changed");
                assert!(well_formed(src) && well_formed(dst), "{m}: `{line}` moved: not well formed");
                checked += 1;
                if !returns {
                    continue;
                }
                let back = move_item(dst, src, at, &Order::default(), &blank).unwrap();
                assert_eq!(src.lines[back], line);
                assert_eq!((shape(&a), shape(&b)), (shape(&a0), shape(&b0)), "{m}: `{line}` and back: families or sections differ");
                let exact = a.text() == main && b.text() == more;
                if fits {
                    expected_same += 1;
                    assert!(exact, "{m}: `{line}` does not come back to its place");
                }
                same += exact as usize;
            }
        }
        eprintln!("{checked} entries moved alone, all well formed; {same} back exactly as they were ({expected_same} expected so)");
        assert!(checked > 100);
    }
}
