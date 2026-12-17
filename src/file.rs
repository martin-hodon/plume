//! A file in a buffer: where it is, when it was read, and the editor views shown on it.

use gtk::prelude::*;
use gtk::{gio, glib};
use crate::changes::Changes;
use sourceview5::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

pub struct FileBuf {
    pub path: RefCell<Option<PathBuf>>,
    pub buf: sourceview5::Buffer,
    /// The file's time when read or written: a newer one on disk is someone else's change.
    pub mtime: Cell<Option<SystemTime>>,
    /// its lines changed since the last commit
    pub changes: Rc<Changes>,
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
        FileBuf { path: RefCell::new(None), buf, mtime: Cell::new(None), changes }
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
