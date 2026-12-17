//! A dictionary across languages as one page: its sections on the left, a section's concepts on the right -- each
//! concept its entry in every language, editable in place (Enter in an empty one adds it to that language's file,
//! Enter in an emptied one deletes the line) -- and the files' own text in tabs (`toggle_view`).

use crate::dict;
use crate::file::{self, FileBuf};
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

const MAX_FOUND: usize = 300; // (concepts shown for a search across all sections: enough, and a page stays light)

pub struct DictView {
    pub langs: Vec<String>,
    pub files: Vec<Rc<FileBuf>>,
    pub views: Vec<sourceview5::View>,
    pub page: gtk::Box,
    pub stack: gtk::Stack,
    pub notebook: gtk::Notebook,
    secs: gtk::ListBox,
    grid_scroll: gtk::ScrolledWindow,
    filter: gtk::SearchEntry,
    gaps_only: gtk::CheckButton,
    shown: RefCell<Vec<bool>>,
    section: RefCell<String>,
    names: RefCell<Vec<String>>,
    quiet: Cell<bool>,
    me: RefCell<Weak<DictView>>,
}

/// The files' texts, and their lines and sections (what every view of the page is made from).
struct Snapshot {
    texts: Vec<String>,
}

impl Snapshot {
    fn lines(&self) -> Vec<Vec<&str>> {
        self.texts.iter().map(|t| t.split('\n').collect()).collect()
    }
}

impl DictView {
    pub fn new(langs: Vec<String>, files: Vec<Rc<FileBuf>>) -> Rc<DictView> {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let bar = gtk::Box::builder().spacing(6).margin_start(6).margin_end(6).margin_top(4).margin_bottom(4).build();
        let stack = gtk::Stack::new();
        let switcher = gtk::StackSwitcher::builder().stack(&stack).build();
        bar.append(&switcher);
        let filter = gtk::SearchEntry::builder().placeholder_text("search all sections").width_chars(24).build();
        bar.append(&filter);
        let gaps_only = gtk::CheckButton::with_label("gaps only");
        gaps_only.set_tooltip_text(Some("only the concepts some shown language has no entry for"));
        bar.append(&gaps_only);
        let langs_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        langs_box.add_css_class("linked");
        bar.append(&gtk::Label::builder().label("languages").css_classes(["dim-label"]).margin_start(12).build());
        bar.append(&langs_box);
        page.append(&gtk::ScrolledWindow::builder().child(&bar).vscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).build());
        page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

        let secs = gtk::ListBox::new();
        secs.add_css_class("navigation-sidebar");
        let grid_scroll = gtk::ScrolledWindow::builder().hexpand(true).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        let paned = gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(&gtk::ScrolledWindow::builder().child(&secs).width_request(200).hscrollbar_policy(gtk::PolicyType::Never).build())
            .end_child(&grid_scroll)
            .resize_start_child(false)
            .shrink_start_child(false)
            .position(240)
            .build();
        stack.add_titled(&paned, Some("concepts"), "Concepts");

        let notebook = gtk::Notebook::builder().scrollable(true).build();
        let mut views = vec![];
        for (l, f) in langs.iter().zip(&files) {
            let v = f.view();
            notebook.append_page(&file::scrolled(&v), Some(&gtk::Label::new(Some(l))));
            views.push(v);
        }
        stack.add_titled(&notebook, Some("text"), "Text");
        stack.set_vexpand(true);
        page.append(&stack);

        let me = Rc::new(DictView {
            shown: RefCell::new(vec![true; langs.len()]),
            langs,
            files,
            views,
            page,
            stack,
            notebook,
            secs,
            grid_scroll,
            filter,
            gaps_only,
            section: RefCell::new(String::new()),
            names: RefCell::new(vec![]),
            quiet: Cell::new(false),
            me: RefCell::new(Weak::new()),
        });
        *me.me.borrow_mut() = Rc::downgrade(&me);

        for (i, l) in me.langs.iter().enumerate() {
            let t = gtk::ToggleButton::builder().label(l).active(true).build();
            let w = Rc::downgrade(&me);
            t.connect_toggled(move |t| {
                if let Some(d) = w.upgrade() {
                    d.shown.borrow_mut()[i] = t.is_active();
                    d.refresh();
                }
            });
            langs_box.append(&t);
        }
        let w = Rc::downgrade(&me);
        me.secs.connect_row_selected(move |_, row| {
            let (Some(d), Some(row)) = (w.upgrade(), row) else { return };
            if d.quiet.get() {
                return;
            }
            let name = d.names.borrow().get(row.index() as usize).cloned().unwrap_or_default();
            *d.section.borrow_mut() = name;
            d.show_grid(true);
        });
        let w = Rc::downgrade(&me);
        me.filter.connect_search_changed(move |_| {
            if let Some(d) = w.upgrade() {
                d.show_grid(true);
            }
        });
        let w = Rc::downgrade(&me);
        me.gaps_only.connect_toggled(move |_| {
            if let Some(d) = w.upgrade() {
                d.refresh();
            }
        });
        let w = Rc::downgrade(&me);
        me.stack.connect_visible_child_name_notify(move |s| {
            if let Some(d) = w.upgrade() {
                if s.visible_child_name().as_deref() == Some("concepts") {
                    d.refresh();
                }
            }
        });
        me.refresh();
        me
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { texts: self.files.iter().map(|f| f.text()).collect() }
    }

    pub fn toggle_view(&self) {
        let to = if self.stack.visible_child_name().as_deref() == Some("concepts") { "text" } else { "concepts" };
        self.stack.set_visible_child_name(to);
    }

    pub fn showing_text(&self) -> bool {
        self.stack.visible_child_name().as_deref() == Some("text")
    }

    /// The view of the text tab shown.
    pub fn text_view(&self) -> usize {
        self.notebook.current_page().map_or(0, |p| p as usize)
    }

    /// Read the files again: the sections' list (their counts) and the concepts shown.
    pub fn refresh(&self) {
        let snap = self.snapshot();
        let lines = snap.lines();
        let parsed: Vec<Vec<dict::Section>> = lines.iter().map(|l| dict::sections(l)).collect();
        let names = dict::section_names(&parsed);
        let shown = self.shown.borrow().clone();
        self.quiet.set(true);
        while let Some(r) = self.secs.row_at_index(0) {
            self.secs.remove(&r);
        }
        let current = self.section.borrow().clone();
        let mut select = None;
        for (i, n) in names.iter().enumerate() {
            let cs = dict::concepts(&lines, &parsed, n);
            let gaps = cs.iter().filter(|c| c.cells.iter().zip(&shown).any(|(e, s)| *s && e.is_empty())).count();
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            b.append(&gtk::Label::builder().label(n).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build());
            let info = if gaps > 0 { format!("{} · {gaps} gaps", cs.len()) } else { cs.len().to_string() };
            b.append(&gtk::Label::builder().label(info).css_classes(["dim-label", "caption"]).build());
            self.secs.append(&b);
            if *n == current {
                select = Some(i);
            }
        }
        let select = select.unwrap_or(0);
        if let Some(r) = self.secs.row_at_index(select as i32) {
            self.secs.select_row(Some(&r));
        }
        *self.section.borrow_mut() = names.get(select).cloned().unwrap_or_default();
        *self.names.borrow_mut() = names;
        self.quiet.set(false);
        self.show_grid(false);
    }

    /// The concepts of the section chosen -- or, searching, of every section -- in a grid of entries.
    fn show_grid(&self, to_top: bool) {
        let keep = self.grid_scroll.vadjustment().value();
        let snap = self.snapshot();
        let lines = snap.lines();
        let parsed: Vec<Vec<dict::Section>> = lines.iter().map(|l| dict::sections(l)).collect();
        let shown = self.shown.borrow().clone();
        let q = self.filter.text().to_lowercase();
        let gaps_only = self.gaps_only.is_active();
        let section = self.section.borrow().clone();
        let names = if q.is_empty() { vec![section.clone()] } else { self.names.borrow().clone() };

        let grid = gtk::Grid::builder().column_spacing(10).row_spacing(3).margin_start(10).margin_end(10).margin_top(8).margin_bottom(20).build();
        let mut r = 0;
        let mut found = 0;
        for name in &names {
            let mut head_done = q.is_empty();
            for c in dict::concepts(&lines, &parsed, name) {
                let missing: Vec<&str> =
                    c.cells.iter().enumerate().filter(|(li, e)| shown[*li] && e.is_empty()).map(|(li, _)| self.langs[li].as_str()).collect();
                if gaps_only && missing.is_empty() {
                    continue;
                }
                if !q.is_empty() {
                    let hit = c.key.to_lowercase().contains(&q)
                        || c.cells.iter().enumerate().any(|(li, es)| es.iter().any(|&e| lines[li][e].to_lowercase().contains(&q)));
                    if !hit {
                        continue;
                    }
                    found += 1;
                    if found > MAX_FOUND {
                        break;
                    }
                    if !head_done {
                        let h = gtk::Label::builder().xalign(0.0).margin_top(10).build();
                        h.set_markup(&format!("<big><b>{}</b></big>", glib::markup_escape_text(name)));
                        grid.attach(&h, 0, r, 2, 1);
                        r += 1;
                        head_done = true;
                    }
                }
                let title = gtk::Label::builder().xalign(0.0).margin_top(8).selectable(true).build();
                let miss = if missing.is_empty() {
                    String::new()
                } else {
                    format!("   <span foreground=\"#c01c28\" size=\"small\">missing: {}</span>", missing.join(" "))
                };
                title.set_markup(&format!("<b>{}</b>{miss}", glib::markup_escape_text(&c.key)));
                grid.attach(&title, 0, r, 2, 1);
                r += 1;
                for (li, es) in c.cells.iter().enumerate() {
                    if !shown[li] {
                        continue;
                    }
                    grid.attach(&gtk::Label::builder().label(&self.langs[li]).css_classes(["dim-label"]).valign(gtk::Align::Start).margin_top(6).build(), 0, r, 1, 1);
                    let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
                    for &e in es {
                        col.append(&self.entry_of(li, e, lines[li][e]));
                    }
                    if es.is_empty() {
                        col.append(&self.adder(li, name, &c.key));
                    }
                    grid.attach(&col, 1, r, 1, 1);
                    r += 1;
                }
            }
        }
        if r == 0 {
            grid.attach(&gtk::Label::builder().label(if q.is_empty() { "nothing here" } else { "nothing found" }).css_classes(["dim-label"]).build(), 0, 0, 2, 1);
        }
        self.grid_scroll.set_child(Some(&grid));
        let adj = self.grid_scroll.vadjustment();
        if to_top {
            adj.set_value(0.0);
        } else {
            glib::idle_add_local_once(move || adj.set_value(keep));
        }
    }

    /// An entry's line, editable: each change goes into its file at once; Enter on an emptied one deletes the line.
    fn entry_of(&self, li: usize, line: usize, text: &str) -> gtk::Entry {
        let e = gtk::Entry::builder().text(text).hexpand(true).width_chars(10).css_classes(["monospace"]).build();
        let buf = self.files[li].buf.clone();
        e.connect_changed(move |e| file::set_line(&buf, line, &e.text()));
        let w = self.me.borrow().clone();
        let buf = self.files[li].buf.clone();
        e.connect_activate(move |e| {
            if e.text().is_empty() {
                file::delete_line(&buf, line);
                if let Some(d) = w.upgrade() {
                    glib::idle_add_local_once(move || d.refresh());
                }
            }
        });
        e
    }

    /// An empty entry where a language has none: Enter puts what was written into its file, in the section.
    fn adder(&self, li: usize, section: &str, key: &str) -> gtk::Entry {
        let e = gtk::Entry::builder().placeholder_text(format!("add · … = {key}")).hexpand(true).width_chars(10).css_classes(["monospace"]).build();
        let w = self.me.borrow().clone();
        let section = section.to_string();
        e.connect_activate(move |e| {
            let t = e.text().to_string();
            let Some(d) = w.upgrade() else { return };
            if t.trim().is_empty() {
                return;
            }
            let snap = d.snapshot();
            let lines = snap.lines();
            let parsed: Vec<dict::Section> = dict::sections(&lines[li]);
            let (at, add) = dict::insertion(&lines[li], &parsed, &d.names.borrow(), &section, &t);
            file::insert_lines(&d.files[li].buf, at, &add);
            glib::idle_add_local_once(move || d.refresh());
        });
        e
    }
}
