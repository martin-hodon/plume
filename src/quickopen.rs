//! QUICK OPEN: a file of the project by a few letters of its path (`quick_open`). The project is the git work
//! tree of the file shown (else the folder plume started in); its files are listed once each time, skipping what no
//! one edits by hand (.git, node_modules, target, __pycache__, local, temp).

use crate::fold::fold;
use gtk::glib;
use gtk::prelude::*;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const SKIP: &[&str] = &[".git", "node_modules", "target", "__pycache__", "local", "temp", ".cache", ".venv", "venv"];
const MAX_FILES: usize = 200_000;
const SHOWN: usize = 60;

/// The git work tree `p` is in, else None.
pub fn project_root(p: &Path) -> Option<PathBuf> {
    let mut d = if p.is_dir() { p.to_path_buf() } else { p.parent()?.to_path_buf() };
    loop {
        if d.join(".git").exists() {
            return Some(d);
        }
        d = d.parent()?.to_path_buf();
    }
}

fn walk(root: &Path) -> Vec<String> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                if !SKIP.contains(&name.as_ref()) && !name.starts_with('.') {
                    stack.push(e.path());
                }
            } else if t.is_file() {
                if let Ok(rel) = e.path().strip_prefix(root) {
                    out.push(rel.to_string_lossy().to_string());
                }
                if out.len() >= MAX_FILES {
                    return out;
                }
            }
        }
    }
    out.sort();
    out
}

/// The paths matching `q` (every word of it in the path; case, diacritics, `_` ignored), the best first: the last word in the file's
/// own name, then the shorter path.
pub fn matches<'a>(files: &'a [String], q: &str) -> Vec<&'a str> {
    let words: Vec<String> = q.split_whitespace().map(fold).collect();
    let mut hits: Vec<(bool, usize, &str)> = files
        .iter()
        .filter_map(|f| {
            let l = fold(f);
            if !words.iter().all(|w| l.contains(w.as_str())) {
                return None;
            }
            let name = l.rsplit('/').next().unwrap_or(&l);
            let in_name = words.last().map_or(true, |w| name.contains(w.as_str()));
            Some((!in_name, f.len(), f.as_str()))
        })
        .collect();
    hits.sort();
    hits.into_iter().take(SHOWN).map(|h| h.2).collect()
}

/// Show the chooser over `parent`; `open` gets the path chosen.
pub fn show(parent: &gtk::ApplicationWindow, root: PathBuf, open: impl Fn(PathBuf) + 'static) {
    let files = Rc::new(walk(&root));
    let win = gtk::Window::builder().transient_for(parent).modal(true).default_width(640).default_height(460).title(format!("Open from {}", root.display())).build();
    let entry = gtk::SearchEntry::builder().placeholder_text(format!("a few letters of the path · {} files", files.len())).build();
    let list = gtk::ListBox::new();
    list.add_css_class("navigation-sidebar");
    let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
    b.set_margin_start(8);
    b.set_margin_end(8);
    b.set_margin_top(8);
    b.set_margin_bottom(8);
    b.append(&entry);
    b.append(&gtk::ScrolledWindow::builder().child(&list).vexpand(true).build());
    win.set_child(Some(&b));

    let fill = {
        let (files, list) = (files.clone(), list.clone());
        move |q: &str| {
            while let Some(r) = list.row_at_index(0) {
                list.remove(&r);
            }
            for f in matches(&files, q) {
                let (dir, name) = f.rsplit_once('/').unwrap_or(("", f));
                let l = gtk::Label::builder().xalign(0.0).build();
                l.set_markup(&format!("{}  <span alpha=\"60%\" size=\"small\">{}</span>", glib::markup_escape_text(name), glib::markup_escape_text(dir)));
                let row = gtk::ListBoxRow::builder().child(&l).build();
                row.set_widget_name(f);
                list.append(&row);
            }
            if let Some(r) = list.row_at_index(0) {
                list.select_row(Some(&r));
            }
        }
    };
    fill("");
    let open = Rc::new(open);
    let choose = {
        let (win, root, open) = (win.clone(), root.clone(), open.clone());
        move |row: &gtk::ListBoxRow| {
            let p = root.join(row.widget_name().as_str());
            win.close();
            open(p);
        }
    };
    let f2 = fill.clone();
    entry.connect_search_changed(move |e| f2(&e.text()));
    let (l2, c2) = (list.clone(), choose.clone());
    entry.connect_activate(move |_| {
        if let Some(r) = l2.selected_row() {
            c2(&r);
        }
    });
    list.connect_row_activated(move |_, r| choose(r));
    let w2 = win.clone();
    entry.connect_stop_search(move |_| w2.close());
    // (Up and Down in the entry move in the list)
    let keys = gtk::EventControllerKey::new();
    let (l3, e3) = (list.clone(), entry.clone());
    keys.connect_key_pressed(move |_, k, _, _| {
        let by = match k {
            gtk::gdk::Key::Down => 1,
            gtk::gdk::Key::Up => -1,
            _ => return glib::Propagation::Proceed,
        };
        let i = l3.selected_row().map_or(0, |r| r.index()) + by;
        if let Some(r) = l3.row_at_index(i.max(0)) {
            l3.select_row(Some(&r));
            r.grab_focus(); // (scrolls it into sight; the typing stays in the entry)
            e3.grab_focus();
            e3.set_position(-1);
        }
        glib::Propagation::Stop
    });
    entry.add_controller(keys);
    win.present();
    entry.grab_focus();
}

#[cfg(test)]
mod tests {
    #[test]
    fn ranks() {
        let f: Vec<String> = ["data/map/cities.main.csv", "data/map/cities.more.csv", "js/map/cities.js", "docs/map.md"].iter().map(|s| s.to_string()).collect();
        assert_eq!(super::matches(&f, "map cit")[0], "js/map/cities.js");
        assert_eq!(super::matches(&f, "more").len(), 1);
    }
}
