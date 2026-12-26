//! A file in a buffer: where it is, when it was read, and the editor views shown on it.

use gtk::prelude::*;
use gtk::{gio, glib};
use crate::changes::Changes;
use crate::words;
use sourceview5::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

pub struct FileBuf {
    /// (shared with its views: what a word is goes by the file's name -- words.rs)
    pub path: Rc<RefCell<Option<PathBuf>>>,
    pub buf: sourceview5::Buffer,
    /// The file's time when read or written: a newer one on disk is someone else's change.
    pub mtime: Cell<Option<SystemTime>>,
    /// its lines changed since the last commit
    pub changes: Rc<Changes>,
    /// the other places of the selected word lit (with the buffers it is shared with: a pair's halves)
    pub same: Rc<RefCell<Rc<Same>>>,
}

// ---- the selected word's other places, lit ----

/// The buffers that light the selected word together (a pair's two halves; else one), and what is lit.
#[derive(Default)]
pub struct Same {
    bufs: RefCell<Vec<glib::WeakRef<sourceview5::Buffer>>>,
    term: RefCell<String>,
    asked: Cell<u32>,
}

/// At most this many places lit in a buffer (a word on every line of a long file: the first ones).
const SAME_MAX: usize = 5000;

/// What the selection lights: a selection within one line, no space at its ends, two characters or more.
pub fn same_term(sel: &str) -> Option<&str> {
    let ok = sel.chars().count() >= 2 && !sel.contains('\n') && sel.trim() == sel;
    ok.then_some(sel)
}

/// The places of `term` in `text` (char offsets: start, end), the first `max`.
pub fn same_places(text: &str, term: &str, max: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let (mut chars, mut last) = (0usize, 0usize);
    let n = term.chars().count();
    for (b, _) in text.match_indices(term) {
        if b < last {
            continue; // (overlapping: `aa` in `aaa` once)
        }
        chars += text[last..b].chars().count();
        out.push((chars, chars + n));
        chars += n;
        last = b + term.len();
        if out.len() >= max {
            break;
        }
    }
    out
}

fn same_tag(b: &gtk::TextBuffer) -> gtk::TextTag {
    let t = b.tag_table();
    t.lookup("plume-same").unwrap_or_else(|| {
        // (a faint blue both on light and dark: under the find bar's own matches -- made first, so of lower priority)
        let x = gtk::TextTag::builder().name("plume-same").background("rgba(53,132,228,0.22)").build();
        t.add(&x);
        x.set_priority(0);
        x
    })
}

impl Same {
    /// Light `term` (None: nothing) in every buffer of the group.
    fn show(&self, term: Option<&str>) {
        let t = term.unwrap_or("").to_string();
        let same = *self.term.borrow() == t;
        *self.term.borrow_mut() = t.clone();
        for w in self.bufs.borrow().iter() {
            let Some(b) = w.upgrade() else { continue };
            let b: gtk::TextBuffer = b.upcast();
            let tag = same_tag(&b);
            if same && t.is_empty() {
                continue;
            }
            b.remove_tag(&tag, &b.start_iter(), &b.end_iter());
            if t.is_empty() {
                continue;
            }
            let text = b.text(&b.start_iter(), &b.end_iter(), true);
            for (s, e) in same_places(&text, &t, SAME_MAX) {
                b.apply_tag(&tag, &b.iter_at_offset(s as i32), &b.iter_at_offset(e as i32));
            }
        }
    }
}

/// The buffer's selection lights its word's other places (in the group's buffers), 150 ms after it settles; text
/// changed while something is lit: lit again.
fn watch_same(buf: &sourceview5::Buffer, same: Rc<RefCell<Rc<Same>>>) {
    same.borrow().bufs.borrow_mut().push(buf.downgrade());
    let ask = {
        let same = same.clone();
        let wb = buf.downgrade();
        move |again: bool| {
            let g = same.borrow().clone();
            let n = g.asked.get().wrapping_add(1);
            g.asked.set(n);
            let wb = wb.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
                let Some(b) = wb.upgrade() else { return };
                if g.asked.get() != n {
                    return;
                }
                let sel = b.selection_bounds().map(|(s, e)| b.text(&s, &e, true).to_string());
                let term = sel.as_deref().and_then(same_term);
                if again || term.unwrap_or("") != g.term.borrow().as_str() {
                    g.show(term);
                }
            });
        }
    };
    let a = ask.clone();
    buf.connect_mark_set(move |b, _, m| {
        if *m == b.get_insert() || *m == b.selection_bound() {
            a(false);
        }
    });
    let wsame = Rc::downgrade(&same);
    buf.connect_changed(move |_| {
        if wsame.upgrade().is_some_and(|s| !s.borrow().term.borrow().is_empty()) {
            ask(true);
        }
    });
}

/// These files light the selected word together (a pair's halves).
pub fn link_same(files: &[&FileBuf]) {
    let g = Rc::new(Same::default());
    for f in files {
        g.bufs.borrow_mut().extend(f.same.borrow().bufs.borrow().iter().cloned());
        *f.same.borrow_mut() = g.clone();
    }
}

fn mtime_of(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

impl FileBuf {
    pub fn empty() -> FileBuf {
        let buf = sourceview5::Buffer::new(None::<&gtk::TextTagTable>);
        buf.set_highlight_matching_brackets(false);
        style(&buf);
        let changes = Changes::new(&buf);
        let same = Rc::new(RefCell::new(Rc::new(Same::default())));
        watch_same(&buf, same.clone());
        FileBuf { path: Rc::new(RefCell::new(None)), buf, mtime: Cell::new(None), changes, same }
    }

    /// A file not there yet (a half of a pair still to be made): empty, its path set; saving makes it.
    pub fn at(path: &Path) -> FileBuf {
        let f = FileBuf::empty();
        *f.path.borrow_mut() = Some(path.to_path_buf());
        if let Some(l) = sourceview5::LanguageManager::default().guess_language(Some(path), None::<&str>) {
            f.buf.set_language(Some(&l));
        }
        f
    }

    /// The file, or (`may_miss`, not there) an empty one at its path.
    pub fn open_or_new(path: &Path, may_miss: bool) -> Result<FileBuf, String> {
        if may_miss && !path.exists() {
            return Ok(FileBuf::at(path));
        }
        FileBuf::open(path)
    }

    pub fn open(path: &Path) -> Result<FileBuf, String> {
        let f = FileBuf::empty();
        f.read(path)?;
        if let Some(l) = sourceview5::LanguageManager::default().guess_language(Some(path), None::<&str>) {
            f.buf.set_language(Some(&l));
        }
        Ok(f)
    }

    /// (Re)read the file -- the undo history starts there.
    pub fn read(&self, path: &Path) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let text = String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8 text", path.display()))?;
        self.buf.begin_irreversible_action();
        self.buf.set_text(&text);
        self.buf.end_irreversible_action();
        self.buf.place_cursor(&self.buf.start_iter());
        self.buf.set_modified(false);
        *self.path.borrow_mut() = Some(path.to_path_buf());
        self.mtime.set(mtime_of(path));
        self.changes.load(path.to_path_buf());
        Ok(())
    }

    /// Write it (a file beside it first, then renamed over it: never half a file on disk).
    pub fn write(&self, path: &Path) -> Result<(), String> {
        let text = self.text();
        let tmp = path.with_file_name(format!(".{}.plume~", path.file_name().unwrap_or_default().to_string_lossy()));
        let perms = std::fs::metadata(path).map(|m| m.permissions()).ok();
        std::fs::write(&tmp, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
        if let Some(p) = perms {
            let _ = std::fs::set_permissions(&tmp, p);
        }
        std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.buf.set_modified(false);
        *self.path.borrow_mut() = Some(path.to_path_buf());
        self.mtime.set(mtime_of(path));
        self.changes.load(path.to_path_buf());
        Ok(())
    }

    /// An editor on it, with the bar of changes since the last commit.
    pub fn view(&self) -> sourceview5::View {
        let v = view(&self.buf);
        self.changes.attach(&v);
        attach_words(&v, self.path.clone());
        v
    }

    pub fn text(&self) -> String {
        self.buf.text(&self.buf.start_iter(), &self.buf.end_iter(), true).to_string()
    }

    pub fn name(&self) -> String {
        self.path.borrow().as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "untitled".into())
    }

    /// Changed on disk since read or written?
    pub fn changed_on_disk(&self) -> bool {
        match (self.path.borrow().as_ref(), self.mtime.get()) {
            (Some(p), Some(t)) => mtime_of(p).map_or(false, |now| now != t),
            _ => false,
        }
    }

    pub fn line_count(&self) -> usize {
        self.buf.line_count().max(0) as usize
    }
}

/// The buffer's colours: the system's light or dark.
pub fn style(buf: &sourceview5::Buffer) {
    let dark = dark();
    let m = sourceview5::StyleSchemeManager::default();
    if let Some(s) = m.scheme(if dark { "Adwaita-dark" } else { "Adwaita" }).or_else(|| m.scheme(if dark { "classic-dark" } else { "classic" })) {
        buf.set_style_scheme(Some(&s));
    }
}

pub fn dark() -> bool {
    let Some(s) = gtk::Settings::default() else { return false };
    if s.find_property("gtk-interface-color-scheme").is_some() {
        let v = s.property_value("gtk-interface-color-scheme");
        if let Some((_, e)) = glib::EnumValue::from_value(&v) {
            return e.value() == 2; // (GTK_INTERFACE_COLOR_SCHEME_DARK)
        }
    }
    s.is_gtk_application_prefer_dark_theme()
}

/// An editor on a buffer: line numbers, the line the cursor is on, monospace.
pub fn view(buf: &sourceview5::Buffer) -> sourceview5::View {
    let v = sourceview5::View::with_buffer(buf);
    v.set_show_line_numbers(true);
    v.set_highlight_current_line(true);
    v.set_monospace(true);
    v.set_auto_indent(true);
    v.set_smart_home_end(sourceview5::SmartHomeEndType::Before);
    v.set_tab_width(4);
    v.set_left_margin(4);
    v.set_hexpand(true);
    v.set_vexpand(true);
    v.add_css_class("plume");
    v
}

/// Words and sentences as words.txt has them for the file (if it names it): a double-click selects a word, a
/// triple-click a sentence, Ctrl+Left/Right (with Shift: selecting) go by words, Ctrl+Backspace/Delete delete them.
fn attach_words(v: &sourceview5::View, path: Rc<RefCell<Option<PathBuf>>>) {
    let defs = {
        let path = path.clone();
        move || words::for_path(path.borrow().as_deref())
    };
    let g = gtk::GestureClick::builder().button(1).propagation_phase(gtk::PropagationPhase::Capture).build();
    let vv = v.clone();
    let d = defs.clone();
    g.connect_pressed(move |g, n, x, y| {
        if !(n == 2 || n == 3) || !g.current_event_state().intersection(gtk::gdk::ModifierType::SHIFT_MASK | gtk::gdk::ModifierType::CONTROL_MASK).is_empty() {
            return;
        }
        let w = d();
        let def = if n == 2 { w.word } else { w.sentence };
        if def.is_default() {
            return;
        }
        let (bx, by) = vv.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        if bx < 0 {
            return; // (the line numbers)
        }
        let Some(it) = vv.iter_at_location(bx, by) else { return };
        if let Some((s, e)) = span_iters(&vv.buffer(), &def, &it) {
            g.set_state(gtk::EventSequenceState::Claimed);
            vv.buffer().select_range(&s, &e);
        }
    });
    v.add_controller(g);
    let d = defs.clone();
    v.connect_move_cursor(move |v, step, count, extend| {
        if step != gtk::MovementStep::Words {
            return;
        }
        let def = d().word;
        if def.is_default() {
            return;
        }
        v.stop_signal_emission_by_name("move-cursor");
        let b = v.buffer();
        let to = word_step(&b, &def, &b.iter_at_mark(&b.get_insert()), count);
        if extend {
            b.move_mark(&b.get_insert(), &to);
        } else {
            b.place_cursor(&to);
        }
        v.scroll_mark_onscreen(&b.get_insert());
    });
    v.connect_delete_from_cursor(move |v, kind, count| {
        if !matches!(kind, gtk::DeleteType::WordEnds | gtk::DeleteType::Words) {
            return;
        }
        let def = defs().word;
        if def.is_default() {
            return;
        }
        v.stop_signal_emission_by_name("delete-from-cursor");
        let b = v.buffer();
        if b.has_selection() {
            b.delete_selection(true, v.is_editable());
            return;
        }
        let at = b.iter_at_mark(&b.get_insert());
        let to = word_step(&b, &def, &at, count);
        let (mut s, mut e) = (at, to);
        b.begin_user_action();
        b.delete_interactive(&mut s, &mut e, v.is_editable());
        b.end_user_action();
        v.scroll_mark_onscreen(&b.get_insert());
    });
}

/// The word (sentence) at `it` by `def`: `line` the whole line with its end, as GTK's triple-click.
fn span_iters(b: &gtk::TextBuffer, def: &words::Def, it: &gtk::TextIter) -> Option<(gtk::TextIter, gtk::TextIter)> {
    let line = it.line();
    let start = b.iter_at_line(line)?;
    if let words::Def::Line = def {
        let mut e = start;
        if !e.forward_line() {
            e = b.end_iter();
        }
        return Some((start, e));
    }
    let (s, e) = words::span_at(&def.spans(&line_text(b, line as usize)), it.line_offset() as usize)?;
    let at = |c: usize| b.iter_at_line_offset(line, c as i32);
    Some((at(s)?, at(e)?))
}

/// Where `count` words on (back if negative) from `it` is: a word's end forward, its start backward; past a line's
/// last word, the first word's end on the next line (the previous line's last word's start).
fn word_step(b: &gtk::TextBuffer, def: &words::Def, it: &gtk::TextIter, count: i32) -> gtk::TextIter {
    let mut at = *it;
    for _ in 0..count.unsigned_abs() {
        let line = at.line();
        let col = at.line_offset() as usize;
        let spans = def.spans(&line_text(b, line as usize));
        let pos = |l: i32, c: usize| b.iter_at_line_offset(l, c as i32).unwrap_or_else(|| b.end_iter());
        if count > 0 {
            if let Some(e) = words::next_end(&spans, col) {
                at = pos(line, e);
            } else if line + 1 < b.line_count() {
                let next = def.spans(&line_text(b, line as usize + 1));
                at = pos(line + 1, words::next_end(&next, 0).unwrap_or(0));
            } else {
                at = b.end_iter();
            }
        } else if let Some(s) = words::prev_start(&spans, col) {
            at = pos(line, s);
        } else if line > 0 {
            let t = line_text(b, line as usize - 1);
            let n = t.chars().count();
            at = pos(line - 1, words::prev_start(&def.spans(&t), n + 1).unwrap_or(n));
        } else {
            at = b.start_iter();
        }
    }
    at
}

pub fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().child(child).hexpand(true).vexpand(true).build()
}

/// Line `n`'s text (without its end).
pub fn line_text(buf: &impl IsA<gtk::TextBuffer>, n: usize) -> String {
    let b = buf.as_ref();
    let Some(s) = b.iter_at_line(n as i32) else { return String::new() };
    let mut e = s;
    if !e.ends_line() {
        e.forward_to_line_end();
    }
    b.text(&s, &e, true).to_string()
}

/// Put `new` in place of line `n`'s text, as one undo step (nothing if it is the same).
pub fn set_line(buf: &impl IsA<gtk::TextBuffer>, n: usize, new: &str) {
    let b = buf.as_ref();
    let Some(mut s) = b.iter_at_line(n as i32) else { return };
    let mut e = s;
    if !e.ends_line() {
        e.forward_to_line_end();
    }
    if b.text(&s, &e, true) == new {
        return;
    }
    b.begin_user_action();
    b.delete(&mut s, &mut e);
    b.insert(&mut s, new);
    b.end_user_action();
}

/// Put `lines` in before line `n` (at the end when past it), as one undo step.
pub fn insert_lines(buf: &impl IsA<gtk::TextBuffer>, n: usize, lines: &[String]) {
    let b = buf.as_ref();
    b.begin_user_action();
    match b.iter_at_line(n as i32).filter(|_| (n as i32) < b.line_count()) {
        Some(mut at) => b.insert(&mut at, &(lines.join("\n") + "\n")),
        None => {
            let mut end = b.end_iter();
            let lead = if end.starts_line() { "" } else { "\n" };
            b.insert(&mut end, &format!("{lead}{}\n", lines.join("\n")));
        }
    }
    b.end_user_action();
}

/// Delete line `n` (and its end), as one undo step.
pub fn delete_line(buf: &impl IsA<gtk::TextBuffer>, n: usize) {
    let b = buf.as_ref();
    let Some(mut s) = b.iter_at_line(n as i32) else { return };
    let mut e = s;
    if !e.forward_line() {
        e = b.end_iter();
        s.backward_char(); // (the last line: the end before it goes)
    }
    b.begin_user_action();
    b.delete(&mut s, &mut e);
    b.end_user_action();
}

/// Make the buffer's text `new` by replacing only what differs (the common start and end kept): the cursor, the
/// marks and the view stay where they are, and the undo step is only the change.
pub fn replace_text(buf: &impl IsA<gtk::TextBuffer>, old: &str, new: &str) {
    if old == new {
        return;
    }
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let mut p = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(p) {
        p -= 1;
    }
    let max_s = a.len().min(b.len()) - p;
    let mut s = a.iter().rev().zip(b.iter().rev()).take(max_s).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(old.len() - s) || !new.is_char_boundary(new.len() - s) {
        s -= 1;
    }
    let pc = old[..p].chars().count() as i32;
    let ec = pc + old[p..old.len() - s].chars().count() as i32;
    let bf = buf.as_ref();
    bf.begin_user_action();
    let mut i = bf.iter_at_offset(pc);
    let mut j = bf.iter_at_offset(ec);
    bf.delete(&mut i, &mut j);
    bf.insert(&mut i, &new[p..new.len() - s]);
    bf.end_user_action();
}

/// Scroll a view to line `n` and put the cursor there.
pub fn show_line(v: &sourceview5::View, n: usize) {
    let b = v.buffer();
    if let Some(it) = b.iter_at_line(n as i32) {
        b.place_cursor(&it);
        let mark = b.create_mark(None, &it, true);
        let v2 = v.clone();
        // (after the view has laid out the change)
        glib::idle_add_local_once(move || {
            v2.scroll_to_mark(&mark, 0.1, true, 0.0, 0.3);
            v2.buffer().delete_mark(&mark);
        });
    }
}

/// The paths of a list of gio files.
pub fn paths(files: &[gio::File]) -> Vec<PathBuf> {
    files.iter().filter_map(|f| f.path()).collect()
}

/// A pane divided in the middle each time it is shown -- once it is laid out (before that its size is 0).
pub fn halve_when_shown(p: &gtk::Paned) {
    p.connect_map(|p| {
        p.add_tick_callback(|p, _| {
            let n = if p.orientation() == gtk::Orientation::Horizontal { p.width() } else { p.height() };
            if n <= 1 {
                return gtk::glib::ControlFlow::Continue;
            }
            p.set_position(n / 2);
            gtk::glib::ControlFlow::Break
        });
    });
}

#[cfg(test)]
mod same_tests {
    use super::*;

    #[test]
    fn terms_and_places() {
        assert_eq!(same_term("Tier"), Some("Tier"));
        assert_eq!(same_term("a"), None);
        assert_eq!(same_term(" Tier"), None);
        assert_eq!(same_term("a\nb"), None);
        assert_eq!(same_places("Tier, HausTier; tier", "Tier", 10), vec![(0, 4), (10, 14)]);
        assert_eq!(same_places("äöTier", "Tier", 10), vec![(2, 6)]);
        assert_eq!(same_places("aaaa", "aa", 10), vec![(0, 2), (2, 4)]);
        assert_eq!(same_places("x x x", "x", 2).len(), 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pair's move is one undo step in a file, and undoing it gives the text back as it was (what Ctrl+Z's undo in
    /// both files rests on). Needs a display (a Wayland session; not broadway): `cargo test -- --ignored --test-threads=1`.
    #[test]
    #[ignore]
    fn replace_is_one_undo_step() {
        gtk::init().unwrap();
        let b = sourceview5::Buffer::new(None);
        let old = "[A]\nx,1\ny,2\n\n[B]\nz,3\n";
        b.set_text(old);
        let b2 = b.clone();
        let text = move || b2.text(&b2.start_iter(), &b2.end_iter(), true).to_string();
        let new = "[A]\nx,1\n\n[B]\ny,2\nz,3\n";
        replace_text(&b, old, new);
        assert_eq!(text(), new);
        b.undo();
        assert_eq!(text(), old);
        b.redo();
        assert_eq!(text(), new);
        b.undo();
        assert!(!b.can_undo() || text() == old);
    }
}
