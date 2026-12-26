//! A dictionary across languages as one page: its sections on the left; the section chosen as ROWS on the right -- a
//! concept a row, `concept | primary language's entry | the others' ...` for the languages shown -- in two lists, MAIN
//! above and MORE below, split by the PRIMARY language: a concept is in main when its entry in the primary
//! language is in that language's main file, else (in its more file, or the primary has no entry for it) in more.
//! The primary's text in the normal colour, the others' dimmer and in italics. An entry is edited in place (Enter in
//! an empty one adds it -- to that language's more file --, Enter in an emptied one deletes the line); Ctrl+click on a
//! row, or the move key (Tab) in it, moves the primary language's entry, alone, to its other file (Ctrl+Z undoes it).
//! The files' own text in tabs (`toggle_view`): a language in halves as its pair, main beside more.

use crate::dict;
use crate::file::{self, FileBuf};
use crate::pair;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

const MAX_FOUND: usize = 300; // (concepts shown for a search across all sections: enough, and a page stays light)

/// The page's look: the other languages' text dimmer and italic (in the light and the dark theme alike: by opacity),
/// the primary's header bold, a moved row lit a moment.
const CSS: &str = "
entry.plume-other > text { opacity: 0.62; font-style: italic; }
label.plume-other { opacity: 0.62; font-style: italic; }
button.plume-head { padding: 2px 6px; min-height: 0; }
button.plume-head.plume-primary label { font-weight: bold; }
box.plume-row { padding: 3px 4px; border-radius: 6px; }
box.plume-row:hover { background-color: alpha(currentColor, 0.04); }
box.plume-row.plume-moved { background-color: rgba(246, 211, 45, 0.40); }
label.plume-gap { color: #c01c28; }
";

/// What a row stands for: its concept, and the primary language's entry (its file, its line) if it has one.
struct RowInfo {
    key: String,
    primary: Option<(usize, usize)>,
}

type MoveHook = Box<dyn Fn(usize, usize) -> Option<bool>>;

pub struct DictView {
    pub langs: Vec<String>,
    pub files: Vec<Rc<FileBuf>>,
    /// each language's files (indices into `files`): [main, more], or [the file]
    pub halves: Vec<Vec<usize>>,
    pub views: Vec<sourceview5::View>,
    /// the halves' headings (a file each; None: a language in one file)
    pub heads: Vec<Option<gtk::Label>>,
    pub page: gtk::Box,
    pub stack: gtk::Stack,
    pub notebook: gtk::Notebook,
    secs: gtk::ListBox,
    main_scroll: gtk::ScrolledWindow,
    more_scroll: gtk::ScrolledWindow,
    main_title: gtk::Label,
    more_title: gtk::Label,
    filter: gtk::SearchEntry,
    gaps_only: gtk::CheckButton,
    primary_dd: gtk::DropDown,
    primary: Cell<usize>,
    shown: RefCell<Vec<bool>>,
    section: RefCell<String>,
    names: RefCell<Vec<String>>,
    /// the concept index's sections (the tie-break of a topic's halves)
    pub order: HashMap<String, usize>,
    rows: RefCell<Vec<RowInfo>>,
    /// a concept just moved: its row lit when the lists are made again
    flash_key: RefCell<Option<String>>,
    quiet: Cell<bool>,
    me: RefCell<Weak<DictView>>,
    /// the window's: move the entry at (file, line) to its other half -- Some(to more) if moved
    pub on_move: RefCell<Option<MoveHook>>,
    /// the window's joint undo (redo): true if it undid a move
    pub on_undo: RefCell<Option<Box<dyn Fn(bool) -> bool>>>,
    pub on_say: RefCell<Option<Box<dyn Fn(&str)>>>,
    /// is this the move key (Some: a key and its modifiers) or the move click's modifier (None)?
    pub is_move: RefCell<Option<Box<dyn Fn(Option<gdk::Key>, gdk::ModifierType) -> bool>>>,
    /// the primary language changed (the session remembers it)
    pub on_primary: RefCell<Option<Box<dyn Fn()>>>,
    /// Concepts or Text chosen (true: Text): the window keeps it for every dictionary
    pub on_view: RefCell<Option<Box<dyn Fn(bool)>>>,
}

/// Each language's topic as one text (its halves merged).
struct Snapshot {
    merged: Vec<dict::Merged>,
}

impl DictView {
    pub fn new(langs: Vec<String>, files: Vec<Rc<FileBuf>>, halves: Vec<Vec<usize>>, order: HashMap<String, usize>) -> Rc<DictView> {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let css = gtk::CssProvider::new();
        css.load_from_string(CSS);
        gtk::style_context_add_provider_for_display(&gtk::prelude::WidgetExt::display(&page), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let bar = gtk::Box::builder().spacing(6).margin_start(6).margin_end(6).margin_top(4).margin_bottom(4).build();
        let stack = gtk::Stack::new();
        let switcher = gtk::StackSwitcher::builder().stack(&stack).build();
        bar.append(&switcher);
        let filter = gtk::SearchEntry::builder().placeholder_text("search all sections").width_chars(24).build();
        bar.append(&filter);
        let gaps_only = gtk::CheckButton::with_label("gaps only");
        gaps_only.set_tooltip_text(Some("only the concepts some shown language has no entry for"));
        bar.append(&gaps_only);
        bar.append(&gtk::Label::builder().label("primary").css_classes(["dim-label"]).margin_start(12).build());
        let names: Vec<&str> = langs.iter().map(String::as_str).collect();
        let primary_dd = gtk::DropDown::from_strings(&names);
        primary_dd.set_tooltip_text(Some("the language whose main/more files split the rows into main and more (or click a language's header)"));
        bar.append(&primary_dd);
        let langs_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        langs_box.add_css_class("linked");
        bar.append(&gtk::Label::builder().label("languages").css_classes(["dim-label"]).margin_start(12).build());
        bar.append(&langs_box);
        page.append(&gtk::ScrolledWindow::builder().child(&bar).vscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).build());
        page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

        let secs = gtk::ListBox::new();
        secs.add_css_class("navigation-sidebar");
        // (the rows: main above, more below)
        let list = |title: &gtk::Label| {
            let sw = gtk::ScrolledWindow::builder().hexpand(true).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
            let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
            b.append(title);
            b.append(&sw);
            (sw, b)
        };
        let title = || gtk::Label::builder().xalign(0.0).margin_start(10).margin_top(4).margin_bottom(2).build();
        let (main_title, more_title) = (title(), title());
        let (main_scroll, main_box) = list(&main_title);
        let (more_scroll, more_box) = list(&more_title);
        let lists = gtk::Paned::builder().orientation(gtk::Orientation::Vertical).start_child(&main_box).end_child(&more_box).wide_handle(true).build();
        file::halve_when_shown(&lists);
        let paned = gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(&gtk::ScrolledWindow::builder().child(&secs).width_request(200).hscrollbar_policy(gtk::PolicyType::Never).build())
            .end_child(&lists)
            .resize_start_child(false)
            .shrink_start_child(false)
            .position(240)
            .build();
        stack.add_titled(&paned, Some("concepts"), "Concepts");

        // (the files' text: a tab a language; one in halves its pair, main beside more)
        let notebook = gtk::Notebook::builder().scrollable(true).build();
        let mut views = vec![];
        let mut heads: Vec<Option<gtk::Label>> = vec![];
        for (l, hs) in langs.iter().zip(&halves) {
            if hs.len() == 2 {
                let p = gtk::Paned::new(gtk::Orientation::Horizontal);
                for &fi in hs {
                    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
                    let h = gtk::Label::builder().xalign(0.0).margin_start(8).margin_top(3).margin_bottom(3).build();
                    b.append(&h);
                    let v = files[fi].view();
                    b.append(&file::scrolled(&v));
                    views.push(v);
                    heads.push(Some(h));
                    if p.start_child().is_none() {
                        p.set_start_child(Some(&b));
                    } else {
                        p.set_end_child(Some(&b));
                    }
                }
                file::halve_when_shown(&p);
                notebook.append_page(&p, Some(&gtk::Label::new(Some(&format!("{l}  main ⇄ more")))));
            } else {
                let v = files[hs[0]].view();
                notebook.append_page(&file::scrolled(&v), Some(&gtk::Label::new(Some(l))));
                views.push(v);
                heads.push(None);
            }
        }
        stack.add_titled(&notebook, Some("text"), "Text");
        stack.set_vexpand(true);
        page.append(&stack);

        let me = Rc::new(DictView {
            shown: RefCell::new(vec![true; langs.len()]),
            langs,
            files,
            halves,
            views,
            heads,
            page,
            stack,
            notebook,
            secs,
            main_scroll,
            more_scroll,
            main_title,
            more_title,
            filter,
            gaps_only,
            primary_dd,
            primary: Cell::new(0),
            section: RefCell::new(String::new()),
            names: RefCell::new(vec![]),
            order,
            rows: RefCell::default(),
            flash_key: RefCell::default(),
            quiet: Cell::new(false),
            me: RefCell::new(Weak::new()),
            on_move: RefCell::default(),
            on_undo: RefCell::default(),
            on_say: RefCell::default(),
            is_move: RefCell::default(),
            on_primary: RefCell::default(),
            on_view: RefCell::default(),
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
        me.primary_dd.connect_selected_notify(move |dd| {
            if let Some(d) = w.upgrade() {
                let i = dd.selected() as usize;
                if i < d.langs.len() && i != d.primary.get() {
                    d.primary.set(i);
                    d.refresh();
                    d.show_rows(true); // (the lists from their tops: they are other lists now)
                    if let Some(f) = d.on_primary.borrow().as_ref() {
                        f();
                    }
                }
            }
        });
        let w = Rc::downgrade(&me);
        me.secs.connect_row_selected(move |_, row| {
            let (Some(d), Some(row)) = (w.upgrade(), row) else { return };
            if d.quiet.get() {
                return;
            }
            let name = d.names.borrow().get(row.index() as usize).cloned().unwrap_or_default();
            *d.section.borrow_mut() = name;
            d.show_rows(true);
        });
        let w = Rc::downgrade(&me);
        me.filter.connect_search_changed(move |_| {
            if let Some(d) = w.upgrade() {
                d.show_rows(true);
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
                if let Some(f) = d.on_view.borrow().as_ref() {
                    f(d.showing_text());
                }
            }
        });
        // (Ctrl+Z on the rows: a move undone in both files -- else the entry's own undo)
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(&me);
        keys.connect_key_pressed(move |_, key, _, state| {
            let Some(d) = w.upgrade() else { return glib::Propagation::Proceed };
            if d.showing_text() {
                return glib::Propagation::Proceed;
            }
            let state = state & gtk::accelerator_get_default_mod_mask();
            let (k, ctrl, shift) = (key.to_lower(), gdk::ModifierType::CONTROL_MASK, gdk::ModifierType::SHIFT_MASK);
            let undo = state == ctrl && k == gdk::Key::z;
            let redo = (state == ctrl | shift && k == gdk::Key::z) || (state == ctrl && k == gdk::Key::y);
            if undo || redo {
                let done = d.on_undo.borrow().as_ref().is_some_and(|f| f(redo));
                if done {
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        me.page.add_controller(keys);
        me.refresh();
        me
    }

    fn say(&self, m: &str) {
        if let Some(f) = self.on_say.borrow().as_ref() {
            f(m);
        }
    }

    fn snapshot(&self) -> Snapshot {
        let texts: Vec<String> = self.files.iter().map(|f| f.text()).collect();
        let merged = self.halves.iter().map(|hs| dict::merge(&hs.iter().map(|&fi| texts[fi].as_str()).collect::<Vec<_>>(), &self.order)).collect();
        Snapshot { merged }
    }

    /// The language a file is of.
    pub fn lang_of(&self, fi: usize) -> Option<&str> {
        self.halves.iter().position(|hs| hs.contains(&fi)).map(|li| self.langs[li].as_str())
    }

    pub fn primary_lang(&self) -> String {
        self.langs[self.primary.get()].clone()
    }

    /// The primary language by its name (one this topic has).
    pub fn set_primary(&self, lang: &str) {
        if let Some(i) = self.langs.iter().position(|l| l == lang) {
            self.primary_dd.set_selected(i as u32); // (-> the rows made again)
        }
    }

    pub fn toggle_view(&self) {
        self.show_text(!self.showing_text());
    }

    pub fn show_text(&self, text: bool) {
        self.stack.set_visible_child_name(if text { "text" } else { "concepts" });
    }

    pub fn showing_text(&self) -> bool {
        self.stack.visible_child_name().as_deref() == Some("text")
    }

    /// The text tab shown: its language.
    pub fn text_view(&self) -> usize {
        self.notebook.current_page().map_or(0, |p| p as usize)
    }

    /// A move done or undone by the window: the rows made again, where they were.
    pub fn moved(&self) {
        if !self.showing_text() {
            self.refresh();
        }
    }

    /// The languages in the rows' order: the primary first, then the others as the topic has them.
    fn columns(&self) -> Vec<usize> {
        let p = self.primary.get();
        std::iter::once(p).chain((0..self.langs.len()).filter(|&i| i != p)).collect()
    }

    /// A section's concepts, the primary language's order first: each one's entries by language (lines of its merged
    /// text), and whether it is in main.
    fn concepts_of(&self, snap: &Snapshot, parsed: &[Vec<dict::Section>], name: &str) -> Vec<(dict::Concept, bool)> {
        let cols = self.columns();
        let lines: Vec<Vec<&str>> = cols.iter().map(|&li| snap.merged[li].strs()).collect();
        let secs: Vec<Vec<dict::Section>> =
            cols.iter().map(|&li| parsed[li].iter().map(|s| dict::Section { name: s.name.clone(), head: s.head, end: s.end, entries: s.entries.clone() }).collect()).collect();
        let p = self.primary.get();
        dict::concepts(&lines, &secs, name)
            .into_iter()
            .map(|c| {
                // (back in the languages' order)
                let mut cells = vec![vec![]; self.langs.len()];
                for (k, e) in c.cells.into_iter().enumerate() {
                    cells[cols[k]] = e;
                }
                let in_main = cells[p].first().and_then(|&e| snap.merged[p].src[e]).is_some_and(|(half, _)| half == 0 && self.halves[p].len() == 2);
                (dict::Concept { key: c.key, cells }, in_main)
            })
            .collect()
    }

    fn parse(&self, snap: &Snapshot) -> Vec<Vec<dict::Section>> {
        snap.merged.iter().zip(&self.halves).map(|(m, hs)| dict::sections_by(&m.strs(), hs.len() == 2)).collect()
    }

    /// Read the files again: the sections' list (their counts) and the rows shown.
    pub fn refresh(&self) {
        let snap = self.snapshot();
        let parsed = self.parse(&snap);
        let names = dict::section_names(&parsed);
        let shown = self.shown.borrow().clone();
        self.quiet.set(true);
        while let Some(r) = self.secs.row_at_index(0) {
            self.secs.remove(&r);
        }
        let current = self.section.borrow().clone();
        let mut select = None;
        for (i, n) in names.iter().enumerate() {
            let cs = self.concepts_of(&snap, &parsed, n);
            let gaps = cs.iter().filter(|(c, _)| c.cells.iter().zip(&shown).any(|(e, s)| *s && e.is_empty())).count();
            let mains = cs.iter().filter(|(_, m)| *m).count();
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            b.append(&gtk::Label::builder().label(n).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).tooltip_text(n).build());
            let mut info = format!("{mains} · {}", cs.len() - mains);
            if gaps > 0 {
                info.push_str(&format!(" · {gaps} gaps"));
            }
            b.append(&gtk::Label::builder().label(info).css_classes(["dim-label", "caption"]).tooltip_text("main · more (by the primary language) · concepts some language lacks").build());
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
        self.show_rows(false);
    }

    /// The header of a list: `concept`, then a button a language shown (the primary's bold; a click makes it primary).
    fn header(&self, cols: &[usize], shown: &[bool]) -> gtk::Box {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("plume-row");
        row.append(&gtk::Label::builder().label("concept").xalign(0.0).width_chars(20).max_width_chars(20).css_classes(["dim-label", "caption"]).build());
        let cells = gtk::Box::builder().spacing(6).homogeneous(true).hexpand(true).build();
        for &li in cols.iter().filter(|&&li| shown[li]) {
            let primary = li == self.primary.get();
            let label = if primary { format!("{} · primary", self.langs[li]) } else { self.langs[li].clone() };
            let b = gtk::Button::builder().label(label).css_classes(["flat", "plume-head"]).halign(gtk::Align::Start).build();
            if primary {
                b.add_css_class("plume-primary");
                b.set_tooltip_text(Some("the primary language: its main/more files split the rows"));
            } else {
                b.add_css_class("plume-other");
                b.set_tooltip_text(Some("make this the primary language"));
            }
            let w = self.me.borrow().clone();
            b.connect_clicked(move |_| {
                if let Some(d) = w.upgrade() {
                    d.primary_dd.set_selected(li as u32);
                }
            });
            cells.append(&b);
        }
        row.append(&cells);
        row
    }

    /// The concepts of the section chosen -- or, searching, of every section -- as rows, main's and more's.
    fn show_rows(&self, to_top: bool) {
        let keep = (self.main_scroll.vadjustment().value(), self.more_scroll.vadjustment().value());
        let snap = self.snapshot();
        let parsed = self.parse(&snap);
        let shown = self.shown.borrow().clone();
        let q = crate::fold::Query::new(&self.filter.text());
        let gaps_only = self.gaps_only.is_active();
        let section = self.section.borrow().clone();
        let names = if q.is_empty() { vec![section.clone()] } else { self.names.borrow().clone() };
        let cols = self.columns();
        let p = self.primary.get();
        let flash = self.flash_key.borrow_mut().take();

        let lists = [gtk::Box::new(gtk::Orientation::Vertical, 1), gtk::Box::new(gtk::Orientation::Vertical, 1)];
        for l in &lists {
            l.set_margin_start(8);
            l.set_margin_end(8);
            l.set_margin_bottom(16);
            l.append(&self.header(&cols, &shown));
        }
        let mut infos: Vec<RowInfo> = vec![];
        let mut counts = [0usize; 2];
        let mut found = 0;
        let mut lit: Vec<gtk::Box> = vec![];
        'names: for name in &names {
            let mut head_done = [q.is_empty(); 2];
            for (c, in_main) in self.concepts_of(&snap, &parsed, name) {
                let missing: Vec<&str> =
                    c.cells.iter().enumerate().filter(|(li, e)| shown[*li] && e.is_empty()).map(|(li, _)| self.langs[li].as_str()).collect();
                if gaps_only && missing.is_empty() {
                    continue;
                }
                if !q.is_empty() {
                    let hit = q.fits(&c.key)
                        || c.cells.iter().enumerate().any(|(li, es)| es.iter().any(|&e| q.fits(&snap.merged[li].lines[e])));
                    if !hit {
                        continue;
                    }
                    found += 1;
                    if found > MAX_FOUND {
                        break 'names;
                    }
                }
                let k = (!in_main) as usize;
                if !head_done[k] {
                    let h = gtk::Label::builder().xalign(0.0).margin_top(10).margin_start(4).build();
                    h.set_markup(&format!("<big><b>{}</b></big>", glib::markup_escape_text(name)));
                    lists[k].append(&h);
                    head_done[k] = true;
                }
                counts[k] += 1;
                let primary = c.cells[p].first().and_then(|&e| snap.merged[p].src[e]).map(|(half, line)| (self.halves[p][half], line));
                let at = infos.len();
                infos.push(RowInfo { key: c.key.clone(), primary });
                let row = self.row(at, &c, name, &cols, &shown, &snap, &missing);
                if flash.as_deref() == Some(c.key.as_str()) {
                    row.add_css_class("plume-moved");
                    lit.push(row.clone());
                }
                lists[k].append(&row);
            }
        }
        for (k, l) in lists.iter().enumerate() {
            if counts[k] == 0 {
                let t = if !q.is_empty() { "nothing found" } else if k == 0 { "nothing in main" } else { "nothing in more" };
                l.append(&gtk::Label::builder().label(t).css_classes(["dim-label"]).margin_top(12).build());
            }
        }
        let lang = &self.langs[p];
        let split = self.halves[p].len() == 2;
        self.main_title.set_markup(&format!("<b>main</b>  <small>{} concepts · in {lang}'s main file</small>", counts[0]));
        let more_note = if split { format!("in {lang}'s more file, or not in {lang}") } else { format!("{lang} is one file: no main/more") };
        self.more_title.set_markup(&format!("<b>more</b>  <small>{} concepts · {more_note}</small>", counts[1]));
        *self.rows.borrow_mut() = infos;
        self.main_scroll.set_child(Some(&lists[0]));
        self.more_scroll.set_child(Some(&lists[1]));
        let adjs = (self.main_scroll.vadjustment(), self.more_scroll.vadjustment());
        if to_top {
            adjs.0.set_value(0.0);
            adjs.1.set_value(0.0);
        } else {
            glib::idle_add_local_once(move || {
                adjs.0.set_value(keep.0);
                adjs.1.set_value(keep.1);
            });
        }
        if let Some(r) = lit.first() {
            // (the focus on the moved row: Ctrl+Z, Tab go on from there)
            let mut w = r.first_child();
            while let Some(x) = w {
                if let Some(e) = x.downcast_ref::<gtk::Entry>() {
                    e.grab_focus_without_selecting();
                    break;
                }
                w = x.first_child().or_else(|| x.next_sibling()).or_else(|| x.parent().and_then(|p| p.next_sibling()));
            }
            let (r, sw) = (r.clone(), if counts_moved_main(&lists[0], r) { self.main_scroll.clone() } else { self.more_scroll.clone() });
            glib::idle_add_local_once(move || {
                if let Some(b) = r.compute_bounds(&sw) {
                    let adj = sw.vadjustment();
                    let y = b.y() as f64 + adj.value();
                    if y < adj.value() || y + b.height() as f64 > adj.value() + adj.page_size() {
                        adj.set_value((y - adj.page_size() / 3.0).max(0.0));
                    }
                }
            });
        }
        if !lit.is_empty() {
            glib::timeout_add_local_once(std::time::Duration::from_millis(1600), move || {
                for r in lit {
                    r.remove_css_class("plume-moved");
                }
            });
        }
    }

    /// A concept's row: its name (and what it lacks), then its entry in each language shown -- the primary's first,
    /// in the normal colour, the others' dimmer.
    #[allow(clippy::too_many_arguments)]
    fn row(&self, at: usize, c: &dict::Concept, section: &str, cols: &[usize], shown: &[bool], snap: &Snapshot, missing: &[&str]) -> gtk::Box {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("plume-row");
        row.set_widget_name(&format!("row-{at}"));
        let name = gtk::Box::new(gtk::Orientation::Vertical, 0);
        name.append(&gtk::Label::builder().label(&c.key).xalign(0.0).width_chars(20).max_width_chars(20).wrap(true).css_classes(["heading"]).build());
        if !missing.is_empty() {
            let m = gtk::Label::builder().label(format!("missing: {}", missing.join(" "))).xalign(0.0).css_classes(["caption", "plume-gap"]).build();
            name.append(&m);
        }
        row.append(&name);
        let cells = gtk::Box::builder().spacing(6).homogeneous(true).hexpand(true).build();
        let p = self.primary.get();
        for &li in cols.iter().filter(|&&li| shown[li]) {
            let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
            for &e in &c.cells[li] {
                if let Some((half, line)) = snap.merged[li].src[e] {
                    let en = self.entry_of(li, self.halves[li][half], line, &snap.merged[li].lines[e]);
                    if li != p {
                        en.add_css_class("plume-other");
                    }
                    col.append(&en);
                }
            }
            if c.cells[li].is_empty() {
                let en = self.adder(li, section, &c.key);
                if li != p {
                    en.add_css_class("plume-other");
                }
                col.append(&en);
            }
            cells.append(&col);
        }
        row.append(&cells);
        // (Ctrl+click on it, or the move key in it: the primary language's entry to its other file)
        let g = gtk::GestureClick::builder().button(1).propagation_phase(gtk::PropagationPhase::Capture).build();
        let w = self.me.borrow().clone();
        g.connect_pressed(move |g, n, _, _| {
            let Some(d) = w.upgrade() else { return };
            let state = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
            if n == 1 && d.is_move.borrow().as_ref().is_some_and(|f| f(None, state)) {
                g.set_state(gtk::EventSequenceState::Claimed);
                let dd = d.clone();
                glib::idle_add_local_once(move || dd.move_row(at)); // (the row is rebuilt: not in its own handler)
            }
        });
        row.add_controller(g);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = self.me.borrow().clone();
        keys.connect_key_pressed(move |_, key, _, state| {
            let Some(d) = w.upgrade() else { return glib::Propagation::Proceed };
            let state = state & gtk::accelerator_get_default_mod_mask();
            if d.is_move.borrow().as_ref().is_some_and(|f| f(Some(key), state)) {
                let dd = d.clone();
                glib::idle_add_local_once(move || dd.move_row(at));
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        row.add_controller(keys);
        row
    }

    /// The row the focus is in (move_item, Ctrl+M, the Move button): moved.
    pub fn move_focused(&self) {
        let mut w = self.page.root().and_then(|r| gtk::prelude::RootExt::focus(&r));
        while let Some(x) = w {
            if let Some(n) = x.widget_name().strip_prefix("row-").and_then(|n| n.parse::<usize>().ok()) {
                self.move_row(n);
                return;
            }
            w = x.parent();
        }
        self.say("move_item: click into a row first (or Ctrl+click it): its primary language's entry moves");
    }

    /// Row `at`'s concept: the primary language's entry to that language's other file.
    fn move_row(&self, at: usize) {
        let (key, primary) = match self.rows.borrow().get(at) {
            Some(r) => (r.key.clone(), r.primary),
            None => return,
        };
        let lang = self.primary_lang();
        let Some((fi, line)) = primary else {
            self.say(&format!("`{key}`: {lang}, the primary language, has no entry for it -- nothing moves"));
            return;
        };
        if self.halves[self.primary.get()].len() != 2 {
            self.say(&format!("{lang}'s topic is one file, not main ⇄ more halves: nothing to move"));
            return;
        }
        let done = self.on_move.borrow().as_ref().and_then(|f| f(fi, line));
        if done.is_some() {
            *self.flash_key.borrow_mut() = Some(key);
            self.refresh();
        }
    }

    /// An entry's line, editable: each change goes into its file at once; Enter on an emptied one deletes the line (a
    /// half's section left with no entry: its heading too).
    fn entry_of(&self, li: usize, fi: usize, line: usize, text: &str) -> gtk::Entry {
        let e = gtk::Entry::builder().text(text).hexpand(true).width_chars(10).tooltip_text(text).css_classes(["monospace"]).build();
        let buf = self.files[fi].buf.clone();
        e.connect_changed(move |e| file::set_line(&buf, line, &e.text()));
        let w = self.me.borrow().clone();
        let split = self.halves[li].len() == 2;
        e.connect_activate(move |e| {
            if !e.text().is_empty() {
                return;
            }
            let Some(d) = w.upgrade() else { return };
            let f = &d.files[fi];
            if split {
                let old = f.text();
                let mut ls: Vec<&str> = old.split('\n').collect();
                if line < ls.len() {
                    ls.remove(line);
                }
                let mut s = pair::Side::of(&ls.join("\n"), pair::Format::Dict);
                pair::drop_empty_groups(&mut s);
                file::replace_text(&f.buf, &old, &s.text());
            } else {
                file::delete_line(&f.buf, line);
            }
            glib::idle_add_local_once(move || d.refresh());
        });
        e
    }

    /// An empty entry where a language has none: Enter puts what was written into its file -- a language in halves: its
    /// more file -- at the end of the section (made, in the sections' order, if that file has none).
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
            let split = d.halves[li].len() == 2;
            let fi = *d.halves[li].last().unwrap();
            let text = d.files[fi].text();
            let lines: Vec<&str> = text.split('\n').collect();
            let secs = dict::sections_by(&lines, split);
            let (at, add) = dict::insertion_by(&lines, &secs, &d.names.borrow(), &section, &t, split.then_some(true));
            file::insert_lines(&d.files[fi].buf, at, &add);
            let half = if split { " (more)" } else { "" };
            d.say(&format!("added to {}{half}: {t}", d.files[fi].name()));
            glib::idle_add_local_once(move || d.refresh());
        });
        e
    }
}

/// Is `row` in the list `main`?
fn counts_moved_main(main: &gtk::Box, row: &gtk::Box) -> bool {
    row.parent().is_some_and(|p| p == *main.upcast_ref::<gtk::Widget>())
}
