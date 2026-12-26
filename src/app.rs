//! The window: open files on the left, the file shown on the right, a find bar and a status line below. A file
//! opens as what it is: a main/more pair side by side (either half opened), a dictionary across its languages
//! (dictview.rs), else plain text.

use crate::dictview::DictView;
use crate::file::{self, FileBuf};
use crate::folder::Folder;
use crate::{dict, keys, pair, words};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use sourceview5::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

pub enum Kind {
    Text,
    /// files[0] the main, files[1] the more; `csv`: a header row in the preamble
    Pair { csv: bool },
    Dict(Rc<DictView>),
}

pub struct Doc {
    pub files: Vec<Rc<FileBuf>>,
    pub views: Vec<sourceview5::View>,
    pub page: gtk::Widget,
    pub kind: Kind,
    /// the view last focused (find, go to line, the status line act on it)
    pub last: Cell<usize>,
    row: gtk::ListBoxRow,
    label: gtk::Label,
    sub: gtk::Label,
    /// the main/more pairs among the files: [main, more] (a pair: [0, 1]; a dictionary: each language's halves)
    pub pairs: Vec<[usize; 2]>,
    /// what the pairs' files are (their groups and items)
    pub fmt: pair::Format,
    /// pair: the halves' headings (their item counts), a file each (None: a file of no pair); a re-mark of their groups
    /// waiting
    heads: Vec<Option<gtk::Label>>,
    retag_due: Cell<bool>,
    /// a pair's halves following each other (one a pair)
    follow: Vec<Follow>,
    /// pair: the moves made, and those undone -- each one step in both files (see `joint_undo`)
    moves: RefCell<Vec<Joint>>,
    undone: RefCell<Vec<Joint>>,
}

/// One move between a pair's files: which of them it changed (one undo step each), and both texts' fingerprints
/// before and after it -- Ctrl+Z undoes it in both only while the files are as the move (or its redo) left them.
struct Joint {
    /// the pair's files: [main, more]
    files: [usize; 2],
    stepped: [bool; 2],
    before: [u64; 2],
    after: [u64; 2],
}

/// A move done: the line it landed on in the other file, whether that is the more one, what the status line says.
pub struct Moved {
    pub at: usize,
    pub to_more: bool,
    pub say: String,
}

fn fingerprint(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// pair: the other half following the one worked in to the same group (else to where it would be).
#[derive(Default)]
struct Follow {
    /// the half worked in (scrolled, clicked, typed in)
    lead: Cell<usize>,
    /// both halves read (till they change)
    sides: RefCell<Option<Rc<(pair::Side, pair::Side)>>>,
    /// the latest asked (an older one waiting is dropped); by the cursor's line (moved since the wheel was last used, and
    /// shown), else the top line shown
    asked: Cell<u32>,
    by_cursor: Cell<bool>,
    /// till then the lead's own scrolling is not the user's (a move, an undo, the follower set): no following on it --
    /// else the half that followed is pulled on again by the change it caused
    quiet: Cell<Option<std::time::Instant>>,
}

impl Follow {
    const QUIET: std::time::Duration = std::time::Duration::from_millis(450);
    fn hush(&self) {
        self.quiet.set(Some(std::time::Instant::now() + Self::QUIET));
    }
    fn hushed(&self) -> bool {
        self.quiet.get().is_some_and(|t| std::time::Instant::now() < t)
    }
}

impl Doc {
    /// The view shown (and its file: views[i] shows files[i]).
    pub fn index(&self) -> usize {
        match &self.kind {
            Kind::Dict(d) => {
                let tab = &d.halves[d.text_view().min(d.halves.len() - 1)];
                if tab.contains(&self.last.get()) { self.last.get() } else { tab[0] }
            }
            _ => self.last.get().min(self.views.len() - 1),
        }
    }

    /// The pair file `fi` is a half of: (the pair's index, 0 main / 1 more).
    pub fn pair_at(&self, fi: usize) -> Option<(usize, usize)> {
        self.pairs.iter().enumerate().find_map(|(p, h)| h.iter().position(|&x| x == fi).map(|side| (p, side)))
    }

    pub fn view(&self) -> &sourceview5::View {
        &self.views[self.index()]
    }

    pub fn dirty(&self) -> bool {
        self.files.iter().any(|f| f.buf.is_modified())
    }

    fn title(&self) -> String {
        let f = &self.files[0];
        match &self.kind {
            Kind::Text => f.name(),
            Kind::Pair { .. } => f.name().replacen(".main.", ".main|more.", 1),
            Kind::Dict(_) => dict::topic_name(&f.name()),
        }
    }

    fn kind_text(&self) -> String {
        let dir = self.files[0].path.borrow().as_ref().and_then(|p| p.parent().map(|d| d.display().to_string())).unwrap_or_default();
        let home = glib::home_dir().display().to_string();
        let dir = dir.replacen(&home, "~", 1);
        match &self.kind {
            Kind::Text => dir,
            Kind::Pair { .. } => format!("main ⇄ more · {dir}"),
            Kind::Dict(d) => format!("{} languages · {dir}", d.langs.len()),
        }
    }

    fn refresh_label(&self) {
        let star = if self.dirty() { " ●" } else { "" };
        self.label.set_text(&format!("{}{star}", self.title()));
        self.sub.set_text(&self.kind_text());
        let paths: Vec<String> = self.files.iter().filter_map(|f| f.path.borrow().as_ref().map(|p| p.display().to_string())).collect();
        self.row.set_tooltip_text(Some(&paths.join("\n")));
    }

    pub fn has_path(&self, p: &Path) -> bool {
        let p = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        self.files.iter().any(|f| f.path.borrow().as_ref().map_or(false, |q| q.canonicalize().unwrap_or_else(|_| q.clone()) == p))
    }
}

pub struct App {
    pub app: gtk::Application,
    pub win: gtk::ApplicationWindow,
    list: gtk::ListBox,
    stack: gtk::Stack,
    side: gtk::Box,
    side_stack: gtk::Stack,
    folder: RefCell<Option<Rc<Folder>>>,
    title: gtk::Label,
    subtitle: gtk::Label,
    docs: RefCell<Vec<Rc<Doc>>>,
    status: gtk::Label,
    pos: gtk::Label,
    find_bar: gtk::SearchBar,
    find: gtk::SearchEntry,
    repl_box: gtk::Box,
    repl: gtk::Entry,
    ssettings: sourceview5::SearchSettings,
    /// the find bar's text is a regular expression
    find_regex: Cell<bool>,
    /// the views' search contexts (a pair's two)
    search: RefCell<Vec<sourceview5::SearchContext>>,
    /// the find entry's last text (its own is emptied when the bar closes)
    find_text: RefCell<String>,
    /// the match last selected by find: (buffer, start, end) -- Ctrl+F does not take it as the text to find
    last_hit: RefCell<Option<(gtk::TextBuffer, i32, i32)>>,
    move_btn: gtk::Button,
    view_btn: gtk::Button,
    move_mod: Cell<gdk::ModifierType>,
    /// the keys that move in a pair's views (move_key)
    move_keys: RefCell<Vec<(gdk::Key, gdk::ModifierType)>>,
    font: Cell<f64>,
    css: gtk::CssProvider,
    wrap: Cell<bool>,
    /// the dictionaries show their Text, not their Concepts (one choice for all: a page takes it when it is shown)
    dict_text: Cell<bool>,
    closing: Cell<bool>,
    me: RefCell<Weak<App>>,
}

const FONT: f64 = 11.0;

/// `X.main.EXT` <-> `X.more.EXT`: the other half's path, and whether `p` is the main one.
fn other_half(p: &Path) -> Option<(PathBuf, bool)> {
    let name = p.file_name()?.to_string_lossy().to_string();
    let (other, is_main) = if name.contains(".main.") {
        (name.replacen(".main.", ".more.", 1), true)
    } else if name.contains(".more.") {
        (name.replacen(".more.", ".main.", 1), false)
    } else {
        return None;
    };
    let q = p.with_file_name(other);
    q.is_file().then_some((q, is_main))
}

fn session_path() -> PathBuf {
    glib::user_config_dir().join("plume").join("session.txt")
}

impl App {
    pub fn new(app: &gtk::Application) -> Rc<App> {
        let win = gtk::ApplicationWindow::builder().application(app).title("plume").default_width(1300).default_height(850).maximized(true).build();

        let header = gtk::HeaderBar::new();
        // (the title: the file's name, and its folder)
        let title = gtk::Label::builder().css_classes(["title"]).ellipsize(gtk::pango::EllipsizeMode::Middle).build();
        let subtitle = gtk::Label::builder().css_classes(["subtitle", "dim-label"]).ellipsize(gtk::pango::EllipsizeMode::Start).build();
        let tb = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
        tb.append(&title);
        tb.append(&subtitle);
        header.set_title_widget(Some(&tb));
        let open = gtk::Button::from_icon_name("document-open-symbolic");
        open.set_tooltip_text(Some("Open (open)"));
        open.set_action_name(Some("win.open"));
        let new = gtk::Button::from_icon_name("document-new-symbolic");
        new.set_tooltip_text(Some("New (new)"));
        new.set_action_name(Some("win.new"));
        let files_btn = gtk::Button::from_icon_name("sidebar-show-symbolic");
        files_btn.set_tooltip_text(Some("Files list (toggle_files)"));
        files_btn.set_action_name(Some("win.toggle_files"));
        header.pack_start(&files_btn);
        header.pack_start(&open);
        header.pack_start(&new);
        let save = gtk::Button::with_label("Save");
        save.set_action_name(Some("win.save"));
        save.add_css_class("suggested-action");
        header.pack_end(&save);
        let menu = gio::Menu::new();
        for (l, a) in [
            ("Quick Open…", "win.quick_open"),
            ("Save As…", "win.save_as"),
            ("Save All", "win.save_all"),
            ("Reload From Disk", "win.reload"),
            ("Find and Replace", "win.replace"),
            ("Go to Line", "win.goto_line"),
            ("Wrap Lines", "win.wrap_lines"),
            ("Edit Shortcuts", "win.edit_keys"),
            ("Reload Shortcuts", "win.reload_keys"),
            ("Edit Words (what a double-click selects)", "win.edit_words"),
        ] {
            menu.append(Some(l), Some(a));
        }
        header.pack_end(&gtk::MenuButton::builder().icon_name("open-menu-symbolic").menu_model(&menu).build());
        let move_btn = gtk::Button::with_label("Move ⇄");
        move_btn.set_tooltip_text(Some("Move the item, group or selected lines to the other file -- in a dictionary's rows the primary language's entry of the row the focus is in (move_item or Tab; or click it holding the move_click key, Ctrl)"));
        move_btn.set_action_name(Some("win.move_item"));
        move_btn.set_focus_on_click(false); // (a dictionary's row: the one the focus is in moves)
        header.pack_end(&move_btn);
        let view_btn = gtk::Button::with_label("Concepts / Text");
        view_btn.set_action_name(Some("win.toggle_view"));
        header.pack_end(&view_btn);
        win.set_titlebar(Some(&header));

        let list = gtk::ListBox::new();
        list.add_css_class("navigation-sidebar");
        let open_list = gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        // (the sidebar: the open files, or the current file's folder -- files_or_folder)
        let side_stack = gtk::Stack::new();
        side_stack.add_titled(&open_list, Some("open"), "Open");
        side_stack.add_titled(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some("folder"), "Folder");
        let switch = gtk::StackSwitcher::builder().stack(&side_stack).margin_start(6).margin_end(6).margin_top(4).margin_bottom(4).build();
        let side = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(180).build();
        side.append(&switch);
        side.append(&side_stack);
        let stack = gtk::Stack::new();
        stack.set_hexpand(true);
        let empty = gtk::Label::builder().label("Open a file: Ctrl+O, or drop it here").css_classes(["dim-label", "title-2"]).build();
        stack.add_named(&empty, Some("empty"));
        let paned = gtk::Paned::builder().start_child(&side).end_child(&stack).resize_start_child(false).shrink_start_child(false).position(230).vexpand(true).build();

        let find = gtk::SearchEntry::builder().placeholder_text("find · :number goes to a line").width_chars(36).build();
        let repl = gtk::Entry::builder().placeholder_text("replace with").width_chars(30).build();
        let repl_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let one = gtk::Button::with_label("Replace");
        let all = gtk::Button::with_label("All");
        repl_box.append(&repl);
        repl_box.append(&one);
        repl_box.append(&all);
        let prev = gtk::Button::from_icon_name("go-up-symbolic");
        prev.set_action_name(Some("win.find_prev"));
        let next = gtk::Button::from_icon_name("go-down-symbolic");
        next.set_action_name(Some("win.find_next"));
        let case = gtk::CheckButton::with_label("Aa");
        case.set_tooltip_text(Some("case sensitive"));
        let regex = gtk::CheckButton::with_label(".*");
        regex.set_tooltip_text(Some("regular expression"));
        let word = gtk::CheckButton::with_label("word");
        let fb = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        for w in [find.upcast_ref::<gtk::Widget>(), prev.upcast_ref(), next.upcast_ref(), case.upcast_ref(), word.upcast_ref(), regex.upcast_ref(), repl_box.upcast_ref()] {
            fb.append(w);
        }
        let find_bar = gtk::SearchBar::builder().child(&fb).show_close_button(true).build();
        find_bar.connect_entry(&find);

        let status = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let pos = gtk::Label::builder().xalign(1.0).build();
        let sb = gtk::Box::builder().spacing(12).margin_start(8).margin_end(8).margin_top(2).margin_bottom(2).build();
        sb.append(&status);
        sb.append(&pos);
        status.add_css_class("caption");
        pos.add_css_class("caption");

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&paned);
        root.append(&find_bar);
        root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        root.append(&sb);
        win.set_child(Some(&root));

        let css = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(&gtk::prelude::WidgetExt::display(&win), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let ssettings = sourceview5::SearchSettings::new();
        ssettings.set_wrap_around(true);

        let me = Rc::new(App {
            app: app.clone(),
            win,
            list,
            stack,
            side,
            side_stack,
            folder: RefCell::new(None),
            title,
            subtitle,
            docs: RefCell::new(vec![]),
            status,
            pos,
            find_bar,
            find,
            repl_box,
            repl,
            ssettings,
            find_regex: Cell::new(false),
            search: RefCell::default(),
            find_text: RefCell::default(),
            last_hit: RefCell::default(),
            move_btn,
            view_btn,
            move_mod: Cell::new(gdk::ModifierType::CONTROL_MASK),
            move_keys: RefCell::new(vec![]),
            font: Cell::new(FONT),
            css,
            wrap: Cell::new(false),
            dict_text: Cell::new(false),
            closing: Cell::new(false),
            me: RefCell::new(Weak::new()),
        });
        *me.me.borrow_mut() = Rc::downgrade(&me);
        me.set_font();
        me.actions();
        me.apply_keys(false);
        me.update_chrome();
        let w = Rc::downgrade(&me);
        me.side_stack.connect_visible_child_name_notify(move |_| {
            if let Some(a) = w.upgrade() {
                a.update_folder();
            }
        });

        let w = Rc::downgrade(&me);
        me.list.connect_row_selected(move |_, row| {
            if let (Some(a), Some(row)) = (w.upgrade(), row) {
                let d = a.docs.borrow().get(row.index() as usize).cloned();
                if let Some(d) = d {
                    if let Kind::Dict(dv) = &d.kind {
                        dv.show_text(a.dict_text.get());
                    }
                    a.stack.set_visible_child(&d.page);
                    a.search.borrow_mut().clear();
                    a.update_chrome();
                }
            }
        });
        let w = Rc::downgrade(&me);
        me.find.connect_search_changed(move |_| {
            if let Some(a) = w.upgrade() {
                a.find_changed();
            }
        });
        let w = Rc::downgrade(&me);
        me.find.connect_activate(move |_| {
            if let Some(a) = w.upgrade() {
                a.find_step(true);
            }
        });
        let w = Rc::downgrade(&me);
        me.find.connect_stop_search(move |_| {
            if let Some(a) = w.upgrade() {
                a.find_bar.set_search_mode(false);
                if let Some(d) = a.current() {
                    d.view().grab_focus();
                }
            }
        });
        for (b, flag) in [(case, 0), (word, 1), (regex, 2)] {
            let s = me.ssettings.clone();
            let w = Rc::downgrade(&me);
            b.connect_toggled(move |b| match flag {
                0 => s.set_case_sensitive(b.is_active()),
                1 => s.set_at_word_boundaries(b.is_active()),
                _ => {
                    if let Some(a) = w.upgrade() {
                        a.find_regex.set(b.is_active());
                        a.set_query(&a.find.text());
                    }
                }
            });
        }
        let w = Rc::downgrade(&me);
        one.connect_clicked(move |_| {
            if let Some(a) = w.upgrade() {
                a.replace_one();
            }
        });
        let w = Rc::downgrade(&me);
        all.connect_clicked(move |_| {
            if let Some(a) = w.upgrade() {
                a.replace_all();
            }
        });
        let w = Rc::downgrade(&me);
        me.win.connect_close_request(move |_| {
            let Some(a) = w.upgrade() else { return glib::Propagation::Proceed };
            if a.closing.get() || !a.docs.borrow().iter().any(|d| d.dirty()) {
                a.save_session();
                return glib::Propagation::Proceed;
            }
            glib::spawn_future_local(async move { a.quit_asking().await });
            glib::Propagation::Stop
        });
        let w = Rc::downgrade(&me);
        me.win.connect_is_active_notify(move |win| {
            if let (Some(a), true) = (w.upgrade(), win.is_active()) {
                a.check_disk();
            }
        });
        // (files dropped on the window open)
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let w = Rc::downgrade(&me);
        drop.connect_drop(move |_, v, _, _| {
            if let (Some(a), Ok(list)) = (w.upgrade(), v.get::<gdk::FileList>()) {
                a.open_paths(&file::paths(&list.files()));
                return true;
            }
            false
        });
        me.win.add_controller(drop);
        me
    }

    fn me(&self) -> Rc<App> {
        self.me.borrow().upgrade().unwrap()
    }

    pub fn say(&self, msg: &str) {
        self.status.set_text(msg);
    }

    pub fn current(&self) -> Option<Rc<Doc>> {
        let i = self.list.selected_row()?.index();
        self.docs.borrow().get(i as usize).cloned()
    }

    // ---- actions and shortcuts ----

    fn actions(&self) {
        let me = self.me();
        let table: Vec<(&str, Box<dyn Fn(&Rc<App>)>)> = vec![
            ("new", Box::new(|a| a.new_doc())),
            ("open", Box::new(|a| a.open_dialog())),
            ("quick_open", Box::new(|a| a.quick_open())),
            ("save", Box::new(|a| a.save_current(false))),
            ("save_as", Box::new(|a| a.save_current(true))),
            ("save_all", Box::new(|a| a.save_all())),
            ("close", Box::new(|a| a.close_current())),
            ("quit", Box::new(|a| a.win.close())),
            ("reload", Box::new(|a| a.reload_current())),
            ("next_file", Box::new(|a| a.step_doc(1))),
            ("prev_file", Box::new(|a| a.step_doc(-1))),
            ("toggle_files", Box::new(|a| a.side.set_visible(!a.side.is_visible()))),
            ("files_or_folder", Box::new(|a| {
                a.side.set_visible(true);
                let to = if a.side_stack.visible_child_name().as_deref() == Some("folder") { "open" } else { "folder" };
                a.side_stack.set_visible_child_name(to);
            })),
            ("find", Box::new(|a| a.show_find(false, None))),
            ("replace", Box::new(|a| a.show_find(true, None))),
            ("goto_line", Box::new(|a| a.show_find(false, Some(":")))),
            ("find_next", Box::new(|a| a.find_step(true))),
            ("find_prev", Box::new(|a| a.find_step(false))),
            ("duplicate_line", Box::new(|a| a.duplicate())),
            ("delete_line", Box::new(|a| a.delete_lines())),
            ("move_line_up", Box::new(|a| a.move_lines(false))),
            ("move_line_down", Box::new(|a| a.move_lines(true))),
            ("toggle_comment", Box::new(|a| a.toggle_comment())),
            ("wrap_lines", Box::new(|a| a.toggle_wrap())),
            ("zoom_in", Box::new(|a| a.zoom(1.0))),
            ("zoom_out", Box::new(|a| a.zoom(-1.0))),
            ("zoom_reset", Box::new(|a| a.zoom(0.0))),
            ("next_group", Box::new(|a| a.step_group(true))),
            ("prev_group", Box::new(|a| a.step_group(false))),
            ("sort_group", Box::new(|a| a.sort_group())),
            ("move_item", Box::new(|a| a.move_at_cursor())),
            ("other_side", Box::new(|a| a.other_side())),
            ("toggle_view", Box::new(|a| a.toggle_view())),
            ("next_change", Box::new(|a| a.step_change(true))),
            ("prev_change", Box::new(|a| a.step_change(false))),
            ("edit_keys", Box::new(|a| a.open_paths(&[keys::ensure_file()]))),
            ("reload_keys", Box::new(|a| a.apply_keys(true))),
            ("edit_words", Box::new(|a| a.open_paths(&[words::ensure_file()]))),
        ];
        for (name, f) in table {
            let act = gio::SimpleAction::new(name, None);
            let w = Rc::downgrade(&me);
            act.connect_activate(move |_, _| {
                if let Some(a) = w.upgrade() {
                    f(&a);
                }
            });
            self.win.add_action(&act);
        }
    }

    /// The shortcuts from the keys file (data/keys.txt's defaults under the user's).
    fn apply_keys(&self, tell: bool) {
        let (map, bad) = keys::load();
        for a in keys::ACTIONS {
            let accels: Vec<&str> = map.get(*a).map(|v| v.iter().map(String::as_str).collect()).unwrap_or_default();
            self.app.set_accels_for_action(&format!("win.{a}"), &accels);
        }
        let m = map.get("move_click").and_then(|v| v.first()).and_then(|s| gtk::accelerator_parse(format!("{s}a"))).map(|(_, m)| m);
        self.move_mod.set(m.unwrap_or(gdk::ModifierType::CONTROL_MASK));
        *self.move_keys.borrow_mut() = map.get("move_key").into_iter().flatten().filter_map(|s| gtk::accelerator_parse(s)).collect();
        if !bad.is_empty() {
            self.say(&format!("{}: {}", keys::path().display(), bad.join("; ")));
        } else if tell {
            self.say(&format!("shortcuts read from {}", keys::path().display()));
        }
    }

    fn set_font(&self) {
        self.css.load_from_string(&format!("textview.plume {{ font-size: {}pt; }}", self.font.get()));
    }

    fn zoom(&self, by: f64) {
        self.font.set(if by == 0.0 { FONT } else { (self.font.get() + by).clamp(6.0, 40.0) });
        self.set_font();
    }

    fn toggle_wrap(&self) {
        self.wrap.set(!self.wrap.get());
        let mode = if self.wrap.get() { gtk::WrapMode::WordChar } else { gtk::WrapMode::None };
        for d in self.docs.borrow().iter() {
            for v in &d.views {
                v.set_wrap_mode(mode);
            }
        }
    }

    /// The header's buttons for what is shown, the window's title, the status line.
    fn update_chrome(&self) {
        let d = self.current();
        self.move_btn.set_visible(d.as_deref().is_some_and(|d| !d.pairs.is_empty()));
        self.view_btn.set_visible(matches!(d.as_deref().map(|d| &d.kind), Some(Kind::Dict(_))));
        self.show_title();
        match &d {
            Some(d) => self.update_pos(d),
            None => {
                self.stack.set_visible_child_name("empty");
                self.pos.set_text("");
            }
        }
        self.update_folder();
    }

    /// The window's title and the header's: the current file, its folder ("not saved" shows on the halves' heads, not here).
    fn show_title(&self) {
        match self.current() {
            Some(d) => {
                self.win.set_title(Some(&format!("{} — plume", d.title())));
                self.title.set_text(&d.title());
                self.subtitle.set_text(&d.kind_text());
                self.subtitle.set_visible(true);
            }
            None => {
                self.win.set_title(Some("plume"));
                self.title.set_text("plume");
                self.subtitle.set_visible(false);
            }
        }
    }

    /// The sidebar's folder page, while it is shown: the current file's folder (made the first time).
    fn update_folder(&self) {
        if self.side_stack.visible_child_name().as_deref() != Some("folder") {
            return;
        }
        if self.folder.borrow().is_none() {
            let w = self.me.borrow().clone();
            let f = Folder::new(move |p| {
                if let Some(a) = w.upgrade() {
                    if let Err(e) = a.open_path(&p) {
                        a.say(&e);
                    }
                }
            });
            if let Some(old) = self.side_stack.child_by_name("folder") {
                self.side_stack.remove(&old);
            }
            self.side_stack.add_titled(&f.page, Some("folder"), "Folder");
            self.side_stack.set_visible_child_name("folder");
            *self.folder.borrow_mut() = Some(f);
        }
        let p = self.current().and_then(|d| d.files[d.index().min(d.files.len() - 1)].path.borrow().clone());
        let p = p.or_else(|| std::env::current_dir().ok().map(|c| c.join("-")));
        if let Some(f) = self.folder.borrow().as_ref() {
            f.show_for(p.as_deref());
        }
    }

    fn update_pos(&self, d: &Doc) {
        let b = d.view().buffer();
        let it = b.iter_at_mark(&b.get_insert());
        let n = b.line_count();
        let sel = b.selection_bounds().map(|(s, e)| format!(" · {} selected", e.offset() - s.offset())).unwrap_or_default();
        let f = &d.files[d.index()];
        let field = csv_field(f, &b, &it).map(|f| format!(" · {f}")).unwrap_or_default();
        let git = match f.changes.counts() {
            (0, 0, 0) => String::new(),
            (a, c, x) => format!(" · since commit: +{a} ~{c} −{x}"),
        };
        self.pos.set_text(&format!("line {}, column {}{field} · {n} lines{sel}{git}", it.line() + 1, it.line_offset() + 1));
    }

    // ---- documents ----

    #[allow(clippy::too_many_arguments)]
    fn add_doc(&self, files: Vec<Rc<FileBuf>>, views: Vec<sourceview5::View>, page: gtk::Widget, kind: Kind, heads: Vec<Option<gtk::Label>>, pairs: Vec<[usize; 2]>, fmt: pair::Format) -> Rc<Doc> {
        let label = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Middle).build();
        let sub = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Start).css_classes(["dim-label", "caption"]).build();
        let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
        text.set_hexpand(true);
        text.append(&label);
        text.append(&sub);
        let close = gtk::Button::builder().icon_name("window-close-symbolic").css_classes(["flat", "circular"]).valign(gtk::Align::Center).build();
        let rb = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        rb.append(&text);
        rb.append(&close);
        let row = gtk::ListBoxRow::builder().child(&rb).build();
        let mode = if self.wrap.get() { gtk::WrapMode::WordChar } else { gtk::WrapMode::None };
        for v in &views {
            v.set_wrap_mode(mode);
        }
        for p in &pairs {
            file::link_same(&[&files[p[0]], &files[p[1]]]); // (the selected word lit in both halves)
        }
        let follow = pairs.iter().map(|_| Follow::default()).collect();
        let doc = Rc::new(Doc { files, views, page, kind, last: Cell::new(0), row, label, sub, heads, pairs, fmt, retag_due: Cell::new(false), follow,
            moves: RefCell::default(), undone: RefCell::default() });
        self.stack.add_child(&doc.page);
        self.list.append(&doc.row);
        self.docs.borrow_mut().push(doc.clone());

        let me = self.me();
        let wd = Rc::downgrade(&doc);
        let wa = Rc::downgrade(&me);
        close.connect_clicked(move |_| {
            if let (Some(a), Some(d)) = (wa.upgrade(), wd.upgrade()) {
                glib::spawn_future_local(async move { a.close_doc(&d).await });
            }
        });
        for f in &doc.files {
            let wd = Rc::downgrade(&doc);
            let wa = Rc::downgrade(&me);
            f.buf.connect_modified_changed(move |_| {
                if let (Some(d), Some(a)) = (wd.upgrade(), wa.upgrade()) {
                    d.refresh_label();
                    schedule_retag(&d);
                    if a.current().map_or(false, |c| Rc::ptr_eq(&c, &d)) {
                        a.show_title();
                    }
                }
            });
        }
        for (i, v) in doc.views.iter().enumerate() {
            let wd = Rc::downgrade(&doc);
            let wa = Rc::downgrade(&me);
            let fc = gtk::EventControllerFocus::new();
            fc.connect_enter(move |_| {
                if let (Some(d), Some(a)) = (wd.upgrade(), wa.upgrade()) {
                    let was = d.last.replace(i);
                    if d.pair_at(i).is_none() || d.pair_at(i).map(|p| p.0) != d.pair_at(was).map(|p| p.0) {
                        a.search.borrow_mut().clear(); // (the highlight to the view worked in; a pair's are both searched)
                    }
                    a.update_pos(&d);
                }
            });
            v.add_controller(fc);
            let wd = Rc::downgrade(&doc);
            let wa = Rc::downgrade(&me);
            let vv = v.clone();
            v.buffer().connect_cursor_position_notify(move |_| {
                if let (Some(d), Some(a)) = (wd.upgrade(), wa.upgrade()) {
                    if vv.has_focus() {
                        a.update_pos(&d);
                    }
                }
            });
        }
        for f in &doc.files {
            let (wd, wa) = (Rc::downgrade(&doc), Rc::downgrade(&me));
            *f.changes.on_update.borrow_mut() = Some(Box::new(move || {
                if let (Some(d), Some(a)) = (wd.upgrade(), wa.upgrade()) {
                    if a.current().map_or(false, |c| Rc::ptr_eq(&c, &d)) {
                        a.update_pos(&d);
                    }
                }
            }));
        }
        if !doc.pairs.is_empty() {
            self.wire_pair(&doc);
        }
        doc.refresh_label();
        self.list.select_row(Some(&doc.row));
        doc
    }

    fn new_doc(&self) {
        let f = Rc::new(FileBuf::empty());
        let v = f.view();
        let page = file::scrolled(&v).upcast();
        let d = self.add_doc(vec![f], vec![v.clone()], page, Kind::Text, vec![None], vec![], pair::Format::Text);
        d.view().grab_focus();
    }

    pub fn open_paths(&self, paths: &[PathBuf]) {
        for p in paths {
            if let Err(e) = self.open_path(p) {
                self.say(&e);
            }
        }
    }

    fn open_path(&self, p: &Path) -> Result<(), String> {
        let existing = self.docs.borrow().iter().find(|d| d.has_path(p)).cloned();
        if let Some(d) = existing {
            self.list.select_row(Some(&d.row));
            return Ok(());
        }
        // (a dictionary's topic -- a half of it too -- across its languages; else a half: its pair)
        if let Some(topic) = dict::siblings(p) {
            return self.open_dict(topic, p);
        }
        if let Some((q, is_main)) = other_half(p) {
            let (main, more) = if is_main { (p.to_path_buf(), q) } else { (q, p.to_path_buf()) };
            return self.open_pair(&main, &more, !is_main);
        }
        let f = Rc::new(FileBuf::open(p)?);
        let v = f.view();
        let page = file::scrolled(&v).upcast();
        self.add_doc(vec![f], vec![v], page, Kind::Text, vec![None], vec![], pair::Format::Text);
        self.say(&format!("opened {}", p.display()));
        Ok(())
    }

    fn open_pair(&self, main: &Path, more: &Path, focus_more: bool) -> Result<(), String> {
        let files = vec![Rc::new(FileBuf::open(main)?), Rc::new(FileBuf::open(more)?)];
        let fmt = pair::Format::guess(main, &files[0].text());
        let csv = fmt == pair::Format::Csv;
        let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
        let mut views = vec![];
        let mut heads = vec![];
        for f in &files {
            let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let h = gtk::Label::builder().xalign(0.0).margin_start(8).margin_top(3).margin_bottom(3).build();
            b.append(&h);
            let v = f.view();
            b.append(&file::scrolled(&v));
            views.push(v);
            heads.push(Some(h));
            if paned.start_child().is_none() {
                paned.set_start_child(Some(&b));
            } else {
                paned.set_end_child(Some(&b));
            }
        }
        // (the halves even once the window is laid out)
        file::halve_when_shown(&paned);
        let d = self.add_doc(files, views, paned.upcast(), Kind::Pair { csv }, heads, vec![[0, 1]], fmt);
        let i = focus_more as usize;
        d.last.set(i);
        d.views[i].grab_focus();
        let what = if fmt == pair::Format::Dict { "an entry (its - lines stay, plain) or a section" } else { "an item or a group line" };
        self.say(&format!("main ⇄ more: {}click {what} to move it to the other file{}; Ctrl+plus/minus: the next/previous group", mod_label(self.move_mod.get()), self.move_key_hint()));
        Ok(())
    }

    /// ", Tab on its line" -- the move key, for the status line.
    fn move_key_hint(&self) -> String {
        self.move_keys.borrow().first().map(|&(k, m)| format!(", {} on its line", gtk::accelerator_get_label(k, m))).unwrap_or_default()
    }

    fn open_dict(&self, topic: dict::Topic, opened: &Path) -> Result<(), String> {
        let mut files = vec![];
        let mut halves = vec![];
        for l in &topic.langs {
            let mut idx = vec![];
            for p in &l.paths {
                idx.push(files.len());
                files.push(Rc::new(FileBuf::open_or_new(p, l.split())?));
            }
            halves.push(idx);
        }
        let names: Vec<String> = topic.langs.iter().map(|l| l.lang.clone()).collect();
        let n = names.len();
        let order = dict::concept_order(topic.concepts.as_deref());
        let dv = DictView::new(names, files.clone(), halves, order);
        let views = dv.views.clone();
        let heads = dv.heads.clone();
        let pairs: Vec<[usize; 2]> = dv.halves.iter().filter(|h| h.len() == 2).map(|h| [h[0], h[1]]).collect();
        let page = dv.page.clone().upcast();
        let d = self.add_doc(files, views, page, Kind::Dict(dv.clone()), heads, pairs, pair::Format::Dict);
        self.hook_dict(&d, &dv);
        // (the half opened: its tab's view the one worked in)
        if let Some(i) = d.files.iter().position(|f| f.path.borrow().as_deref() == Some(opened)) {
            d.last.set(i);
        }
        let split = topic.langs.iter().filter(|l| l.split()).count();
        let halves = if split > 0 { format!(", {split} of them in main ⇄ more halves (the primary language's decides main or more)") } else { String::new() };
        let view = if self.dict_text.get() { "the files' text (toggle_view: a concept a row)" } else { "a concept a row (toggle_view: the files' text)" };
        self.say(&format!("{} in {n} languages{halves}: {view}", dict::topic_name(&opened.file_name().unwrap_or_default().to_string_lossy())));
        Ok(())
    }

    /// The dictionary page's moves (a row: the primary language's entry), undo, status line.
    fn hook_dict(&self, d: &Rc<Doc>, dv: &Rc<DictView>) {
        let (wa, wd) = (Rc::downgrade(&self.me()), Rc::downgrade(d));
        *dv.on_move.borrow_mut() = Some(Box::new(move |fi, line| {
            let (Some(a), Some(d)) = (wa.upgrade(), wd.upgrade()) else { return None };
            match a.move_in_pair(&d, fi, line, line) {
                Ok(m) => {
                    a.say(&m.say);
                    Some(m.to_more)
                }
                Err(e) => {
                    a.say(&e);
                    None
                }
            }
        }));
        let (wa, wd) = (Rc::downgrade(&self.me()), Rc::downgrade(d));
        *dv.on_undo.borrow_mut() = Some(Box::new(move |redo| {
            let (Some(a), Some(d)) = (wa.upgrade(), wd.upgrade()) else { return false };
            a.joint_undo(&d, redo)
        }));
        let wa = Rc::downgrade(&self.me());
        *dv.on_say.borrow_mut() = Some(Box::new(move |m| {
            if let Some(a) = wa.upgrade() {
                a.say(m);
            }
        }));
        let wa = Rc::downgrade(&self.me());
        *dv.is_move.borrow_mut() = Some(Box::new(move |key, state| {
            let Some(a) = wa.upgrade() else { return false };
            match key {
                Some(k) => a.move_keys.borrow().iter().any(|&(mk, mm)| mk.to_lower() == k.to_lower() && mm == state),
                None => {
                    let m = a.move_mod.get();
                    !m.is_empty() && state.contains(m)
                }
            }
        }));
        let wa = Rc::downgrade(&self.me());
        *dv.on_primary.borrow_mut() = Some(Box::new(move || {
            if let Some(a) = wa.upgrade() {
                a.save_session();
            }
        }));
        let wa = Rc::downgrade(&self.me());
        *dv.on_view.borrow_mut() = Some(Box::new(move |text| {
            if let Some(a) = wa.upgrade() {
                if a.dict_text.replace(text) != text {
                    a.save_session();
                }
            }
        }));
    }

    fn open_dialog(&self) {
        let me = self.me();
        let dlg = gtk::FileDialog::builder().title("Open").modal(true).build();
        if let Some(p) = self.current().and_then(|d| d.files[0].path.borrow().as_ref().and_then(|p| p.parent().map(Path::to_path_buf))) {
            dlg.set_initial_folder(Some(&gio::File::for_path(p)));
        }
        glib::spawn_future_local(async move {
            if let Ok(list) = dlg.open_multiple_future(Some(&me.win)).await {
                let files: Vec<gio::File> = (0..list.n_items()).filter_map(|i| list.item(i).and_downcast::<gio::File>()).collect();
                me.open_paths(&file::paths(&files));
            }
        });
    }

    fn quick_open(&self) {
        let here = self.current().and_then(|d| d.files[0].path.borrow().clone()).or_else(|| std::env::current_dir().ok());
        let Some(here) = here else { return };
        // (no git work tree: the folder plume started in, when the file is in it; else the file's own)
        let cwd = std::env::current_dir().ok().filter(|c| here.starts_with(c));
        let root = crate::quickopen::project_root(&here).or(cwd).unwrap_or_else(|| if here.is_dir() { here.clone() } else { here.parent().unwrap().to_path_buf() });
        let w = self.me.borrow().clone();
        crate::quickopen::show(&self.win, root, move |p| {
            if let Some(a) = w.upgrade() {
                a.open_paths(&[p]);
            }
        });
    }

    fn step_doc(&self, by: i32) {
        let n = self.docs.borrow().len() as i32;
        if n == 0 {
            return;
        }
        let i = self.list.selected_row().map_or(0, |r| r.index());
        if let Some(r) = self.list.row_at_index((i + by).rem_euclid(n)) {
            self.list.select_row(Some(&r));
            if let Some(d) = self.current() {
                d.view().grab_focus();
            }
        }
    }

    // ---- saving, closing ----

    /// Save a document's changed files (all of them with `as_`: a new name for the first); false if not done.
    async fn save_doc(&self, d: &Rc<Doc>, as_: bool) -> bool {
        for (i, f) in d.files.iter().enumerate() {
            let path = f.path.borrow().clone();
            let path = match path {
                Some(p) if !(as_ && i == 0) => {
                    if !f.buf.is_modified() {
                        continue;
                    }
                    p
                }
                _ => {
                    let dlg = gtk::FileDialog::builder().title("Save As").modal(true).initial_name(f.name()).build();
                    match dlg.save_future(Some(&self.win)).await.ok().and_then(|g| g.path()) {
                        Some(p) => p,
                        None => return false,
                    }
                }
            };
            if let Err(e) = f.write(&path) {
                self.say(&format!("not saved: {e}"));
                return false;
            }
            if f.buf.language().is_none() {
                if let Some(l) = sourceview5::LanguageManager::default().guess_language(Some(&path), None::<&str>) {
                    f.buf.set_language(Some(&l));
                }
            }
            self.say(&format!("saved {}", path.display()));
            if keys::path() == path {
                self.apply_keys(true);
            }
            if words::path() == path {
                let bad = words::reload();
                self.say(&if bad.is_empty() { format!("words read from {}", path.display()) } else { format!("{}: {}", path.display(), bad.join("; ")) });
            }
        }
        d.refresh_label();
        true
    }

    fn save_current(&self, as_: bool) {
        if let Some(d) = self.current() {
            let me = self.me();
            glib::spawn_future_local(async move {
                me.save_doc(&d, as_).await;
                me.update_chrome();
            });
        }
    }

    fn save_all(&self) {
        let me = self.me();
        let docs = self.docs.borrow().clone();
        glib::spawn_future_local(async move {
            for d in docs.iter().filter(|d| d.dirty()) {
                if !me.save_doc(d, false).await {
                    return;
                }
            }
        });
    }

    async fn ask(&self, msg: &str, detail: &str, buttons: &[&str]) -> i32 {
        let dlg = gtk::AlertDialog::builder().message(msg).detail(detail).modal(true).buttons(buttons).cancel_button(0).default_button(buttons.len() as i32 - 1).build();
        dlg.choose_future(Some(&self.win)).await.unwrap_or(0)
    }

    async fn close_doc(&self, d: &Rc<Doc>) {
        if d.dirty() {
            match self.ask(&format!("Save the changes to {}?", d.title()), "They are lost if you close without saving.", &["Cancel", "Close Without Saving", "Save"]).await {
                2 => {
                    if !self.save_doc(d, false).await {
                        return;
                    }
                }
                1 => {}
                _ => return,
            }
        }
        let i = self.docs.borrow().iter().position(|x| Rc::ptr_eq(x, d));
        let Some(i) = i else { return };
        self.docs.borrow_mut().remove(i);
        self.list.remove(&d.row);
        self.stack.remove(&d.page);
        self.search.borrow_mut().clear();
        let n = self.docs.borrow().len();
        if n > 0 {
            if let Some(r) = self.list.row_at_index(i.min(n - 1) as i32) {
                self.list.select_row(Some(&r));
            }
        }
        self.update_chrome();
    }

    fn close_current(&self) {
        if let Some(d) = self.current() {
            let me = self.me();
            glib::spawn_future_local(async move { me.close_doc(&d).await });
        }
    }

    async fn quit_asking(&self) {
        let dirty: Vec<Rc<Doc>> = self.docs.borrow().iter().filter(|d| d.dirty()).cloned().collect();
        let names: Vec<String> = dirty.iter().map(|d| d.title()).collect();
        match self.ask("Save the changes before closing?", &names.join("\n"), &["Cancel", "Close Without Saving", "Save All"]).await {
            2 => {
                for d in &dirty {
                    if !self.save_doc(d, false).await {
                        return;
                    }
                }
            }
            1 => {}
            _ => return,
        }
        self.closing.set(true);
        self.win.close();
    }

    /// Read the shown document's files again (only the lines that differ change: the cursor stays).
    fn reload_current(&self) {
        let Some(d) = self.current() else { return };
        for f in &d.files {
            self.reload_file(f);
        }
        if let Kind::Dict(dv) = &d.kind {
            dv.refresh();
        }
    }

    fn reload_file(&self, f: &FileBuf) {
        let Some(p) = f.path.borrow().clone() else { return };
        match std::fs::read_to_string(&p) {
            Ok(new) => {
                file::replace_text(&f.buf, &f.text(), &new);
                f.buf.set_modified(false);
                f.mtime.set(std::fs::metadata(&p).and_then(|m| m.modified()).ok());
                self.say(&format!("read again: {}", p.display()));
            }
            Err(e) => self.say(&format!("{}: {e}", p.display())),
        }
    }

    /// A file another program changed: read again if it has no changes here, else said.
    fn check_disk(&self) {
        let docs = self.docs.borrow().clone();
        for d in docs {
            let mut changed = false;
            for f in &d.files {
                if let Some(p) = f.path.borrow().clone() {
                    f.changes.load(p); // (a commit made meanwhile)
                }
                if f.changed_on_disk() {
                    if f.buf.is_modified() {
                        f.mtime.set(None); // (said once)
                        self.say(&format!("{} changed on disk, and here too: reload throws away the changes here, save overwrites the file", f.name()));
                    } else {
                        self.reload_file(f);
                        changed = true;
                    }
                }
            }
            if let (true, Kind::Dict(dv)) = (changed, &d.kind) {
                dv.refresh();
            }
        }
    }

    pub fn save_session(&self) {
        let cur = self.list.selected_row().map_or(0, |r| r.index());
        let mut out = format!("# plume: the files open when it was closed (the shown one: current)\ncurrent {cur}\n");
        if self.dict_text.get() {
            out.push_str("view text\n"); // (the dictionaries' page: Text, not Concepts)
        }
        for d in self.docs.borrow().iter() {
            // (the first file there: a dictionary's first half may be still to be made)
            let path = d.files.iter().find_map(|f| f.path.borrow().clone().filter(|p| p.is_file())).or_else(|| d.files[0].path.borrow().clone());
            if let Some(p) = path.as_ref() {
                out.push_str(&format!("{}\n", p.display()));
                // (a dictionary's primary language: `primary LANG` after its file)
                if let Kind::Dict(dv) = &d.kind {
                    out.push_str(&format!("primary {}\n", dv.primary_lang()));
                }
            }
        }
        let p = session_path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, out);
    }

    pub fn restore_session(&self) {
        let Ok(t) = std::fs::read_to_string(session_path()) else { return };
        let mut cur = 0;
        let mut paths = vec![];
        let mut primary: Vec<(PathBuf, String)> = vec![];
        for l in t.lines() {
            if let Some(n) = l.strip_prefix("current ") {
                cur = n.parse().unwrap_or(0);
            } else if l == "view text" {
                self.dict_text.set(true);
            } else if let Some(lang) = l.strip_prefix("primary ") {
                if let Some(p) = paths.last() {
                    primary.push((PathBuf::clone(p), lang.trim().to_string()));
                }
            } else if !l.starts_with('#') && !l.is_empty() && Path::new(l).is_file() {
                paths.push(PathBuf::from(l));
            }
        }
        self.open_paths(&paths);
        for (p, lang) in primary {
            let d = self.docs.borrow().iter().find(|d| d.has_path(&p)).cloned();
            if let Some(Kind::Dict(dv)) = d.as_deref().map(|d| &d.kind) {
                dv.set_primary(&lang);
            }
        }
        if let Some(r) = self.list.row_at_index(cur) {
            self.list.select_row(Some(&r));
        }
    }

    // ---- find, replace, go to line ----

    /// The find bar shown: its text kept (GtkSearchBar empties its entry when it closes: the last one put back), or
    /// the selection's (one line; not the match found last), all of it selected so typing replaces it.
    fn show_find(&self, replace: bool, prefill: Option<&str>) {
        self.repl_box.set_visible(replace);
        self.find_bar.set_search_mode(true);
        let mut text = prefill.map(str::to_string);
        if text.is_none() {
            if let Some(d) = self.current() {
                let b = d.view().buffer();
                if let Some((s, e)) = b.selection_bounds() {
                    let hit = self.last_hit.borrow().as_ref().is_some_and(|(hb, hs, he)| *hb == b && *hs == s.offset() && *he == e.offset());
                    if s.line() == e.line() && !hit {
                        text = Some(b.text(&s, &e, false).to_string());
                    }
                }
            }
        }
        if text.is_none() && self.find.text().is_empty() {
            text = Some(self.find_text.borrow().clone());
        }
        if let Some(t) = text {
            if self.find.text() != t {
                self.find.set_text(&t);
                self.find_changed(); // (now, not after the entry's delay: the entry's text selected below stays so)
            }
        }
        let t = self.find.text();
        if self.set_query(&t) && !t.is_empty() && !t.starts_with(':') {
            self.find_here(); // (to replace: exactly; else loosely -- not what was found before)
        }
        self.find.grab_focus();
        if prefill.is_some() {
            self.find.set_position(-1);
        } else {
            self.find.select_region(0, -1);
        }
    }

    /// The views searched: a pair's two halves (main, then more: as one text), else the view shown.
    fn search_views(d: &Doc) -> Vec<sourceview5::View> {
        match d.pair_at(d.index()) {
            Some((p, _)) => d.pairs[p].iter().map(|&fi| d.views[fi].clone()).collect(),
            None => vec![d.view().clone()],
        }
    }

    /// The current document's search contexts, one a view searched (made again when the views are others); and which
    /// of them is the view worked in.
    fn contexts(&self) -> Option<(Rc<Doc>, Vec<(sourceview5::View, sourceview5::SearchContext)>, usize)> {
        let d = self.current()?;
        let views = Self::search_views(&d);
        let bufs: Vec<sourceview5::Buffer> = views.iter().filter_map(|v| v.buffer().downcast::<sourceview5::Buffer>().ok()).collect();
        if bufs.len() != views.len() {
            return None;
        }
        let mut s = self.search.borrow_mut();
        if s.len() != bufs.len() || s.iter().zip(&bufs).any(|(c, b)| c.buffer() != *b) {
            *s = bufs
                .iter()
                .map(|b| {
                    let c = sourceview5::SearchContext::new(b, Some(&self.ssettings));
                    c.set_highlight(true);
                    c
                })
                .collect();
        }
        let cur = views.iter().position(|v| v == d.view()).unwrap_or(0);
        Some((d.clone(), views.into_iter().zip(s.iter().cloned()).collect(), cur))
    }

    /// The next match from `from` in view `cur` on (back if not `forward`), on through the other views in turn as if
    /// they were one text, and round from the last to the first: (the view's index, the match, wrapped round).
    fn seek(
        ctx: &[(sourceview5::View, sourceview5::SearchContext)],
        cur: usize,
        from: &gtk::TextIter,
        forward: bool,
    ) -> Option<(usize, gtk::TextIter, gtk::TextIter, bool)> {
        let n = ctx.len();
        let c = &ctx[cur].1;
        // (in the view itself, not round its end: there the next view goes on)
        let got = if forward { c.forward(from) } else { c.backward(from) };
        if let Some((s, e, false)) = got {
            return Some((cur, s, e, false));
        }
        for k in 1..=n {
            let (i, wrapped) = if forward { ((cur + k) % n, cur + k >= n) } else { ((cur + n - k) % n, k > cur) };
            let (v, c) = &ctx[i];
            let b = v.buffer();
            let got = if forward { c.forward(&b.start_iter()) } else { c.backward(&b.end_iter()) };
            if let Some((s, e, _)) = got {
                return Some((i, s, e, wrapped));
            }
        }
        None
    }

    /// A match found: selected and shown in its view; that view the one worked in (focused, unless the find entry has
    /// the focus -- typing there goes on).
    fn show_hit(&self, d: &Doc, v: &sourceview5::View, i: usize, s: &gtk::TextIter, e: &gtk::TextIter) {
        let b = v.buffer();
        b.select_range(s, e);
        *self.last_hit.borrow_mut() = Some((b.clone(), s.offset(), e.offset()));
        let fi = d.views.iter().position(|x| x == v).unwrap_or(i);
        if let (Some((p, side)), true) = (d.pair_at(fi), d.index() != fi) {
            d.last.set(fi);
            d.follow[p].lead.set(side);
            let typing = gtk::prelude::GtkWindowExt::focus(&self.win).is_some_and(|f| f == *self.find.upcast_ref::<gtk::Widget>() || f.is_ancestor(&self.find));
            if !typing {
                v.grab_focus();
            }
        }
        v.scroll_to_mark(&b.get_insert(), 0.1, false, 0.0, 0.0);
        self.update_pos(d);
    }

    /// "3 of 12": the match's place among all the views' matches (main's, then more's).
    fn hit_count(ctx: &[(sourceview5::View, sourceview5::SearchContext)], i: usize, s: &gtk::TextIter, e: &gtk::TextIter) -> Option<(i32, i32)> {
        let counts: Vec<i32> = ctx.iter().map(|(_, c)| c.occurrences_count()).collect();
        if counts.iter().any(|&n| n < 0) {
            return None;
        }
        let at = ctx[i].1.occurrence_position(s, e);
        (at > 0).then(|| (counts[..i].iter().sum::<i32>() + at, counts.iter().sum()))
    }

    /// What is searched for: a regular expression as typed; to replace, the text exactly; else loosely -- no diacritics,
    /// through `|` and `_` (fold.rs). False if it was that already.
    fn set_query(&self, t: &str) -> bool {
        let t = if t.starts_with(':') { "" } else { t };
        let exact = self.repl_box.is_visible() && !self.find_regex.get();
        let q = if exact || self.find_regex.get() { t.to_string() } else { crate::fold::pattern(t) };
        if self.ssettings.search_text().map(|g| g.to_string()).unwrap_or_default() == q && self.ssettings.is_regex_enabled() != exact {
            return false;
        }
        self.ssettings.set_search_text(None);
        self.ssettings.set_regex_enabled(!exact);
        self.ssettings.set_search_text((!q.is_empty()).then_some(q.as_str()));
        true
    }

    fn find_changed(&self) {
        let t = self.find.text().to_string();
        if let Some(n) = t.strip_prefix(':') {
            self.set_query(&t);
            if let (Ok(n), Some(d)) = (n.trim().parse::<usize>(), self.current()) {
                file::show_line(d.view(), n.saturating_sub(1));
            }
            return;
        }
        if !t.is_empty() {
            *self.find_text.borrow_mut() = t.clone();
        }
        if !self.set_query(&t) {
            return; // (searched already)
        }
        if !t.is_empty() {
            self.find_here();
        }
    }

    /// The first match from where the selection starts (the match there stays).
    fn find_here(&self) {
        if let Some((d, ctx, cur)) = self.contexts() {
            let b = ctx[cur].0.buffer();
            let from = b.selection_bounds().map(|(s, _)| s).unwrap_or_else(|| b.iter_at_mark(&b.get_insert()));
            match Self::seek(&ctx, cur, &from, true) {
                Some((i, s, e, wrapped)) => {
                    self.show_hit(&d, &ctx[i].0, i, &s, &e);
                    self.say_hit(&ctx, i, &s, &e, wrapped);
                }
                None => self.say("not found"),
            }
        }
    }

    fn find_step(&self, forward: bool) {
        let t = self.find.text().to_string();
        if t.starts_with(':') {
            if let Some(d) = self.current() {
                self.find_bar.set_search_mode(false);
                d.view().grab_focus();
            }
            return;
        }
        let mut t = t;
        if t.is_empty() {
            // (the bar closed, its entry emptied: the last text again, the bar left closed)
            t = self.find_text.borrow().clone();
            if t.is_empty() {
                self.show_find(false, None);
                return;
            }
            self.find.set_text(&t);
            self.set_query(&t);
        }
        let Some((d, ctx, cur)) = self.contexts() else { return };
        let b = ctx[cur].0.buffer();
        // (no selection, the cursor where the last match was: that match -- the find entry taking the PRIMARY
        // selection empties the view's)
        let (s0, e0) = b.selection_bounds().unwrap_or_else(|| {
            let i = b.iter_at_mark(&b.get_insert());
            match &*self.last_hit.borrow() {
                Some((hb, hs, he)) if *hb == b && *hs == i.offset() => (i, b.iter_at_offset(*he)),
                _ => (i, i),
            }
        });
        match Self::seek(&ctx, cur, if forward { &e0 } else { &s0 }, forward) {
            Some((i, s, e, wrapped)) => {
                self.show_hit(&d, &ctx[i].0, i, &s, &e);
                self.say_hit(&ctx, i, &s, &e, wrapped);
            }
            None => self.say("not found"),
        }
    }

    fn say_hit(&self, ctx: &[(sourceview5::View, sourceview5::SearchContext)], i: usize, s: &gtk::TextIter, e: &gtk::TextIter, wrapped: bool) {
        let wrap = if wrapped { " · from the other end" } else { "" };
        let half = if ctx.len() > 1 { if i == 0 { " · in main" } else { " · in more" } } else { "" };
        self.say(&match Self::hit_count(ctx, i, s, e) {
            Some((at, n)) => format!("{at} of {n}{half}{wrap}"),
            None => format!("found{half}{wrap}"),
        });
    }

    fn replace_one(&self) {
        let Some((_, ctx, cur)) = self.contexts() else { return };
        let c = &ctx[cur].1;
        let b = ctx[cur].0.buffer();
        if let Some((mut s, mut e)) = b.selection_bounds() {
            if c.occurrence_position(&s, &e) > 0 {
                let _ = c.replace(&mut s, &mut e, &self.repl.text());
            }
        }
        self.find_step(true);
    }

    /// Every match replaced: in a pair, in both halves.
    fn replace_all(&self) {
        let Some((_, ctx, _)) = self.contexts() else { return };
        let mut n = 0;
        for (_, c) in &ctx {
            match c.replace_all(&self.repl.text()) {
                Ok(k) => n += k,
                Err(e) => return self.say(&e.to_string()),
            }
        }
        self.say(&format!("replaced {n}"));
    }

    // ---- lines ----

    /// The first and last line of the selection (or the cursor's).
    fn sel_lines(b: &gtk::TextBuffer) -> (i32, i32) {
        match b.selection_bounds() {
            Some((s, e)) => {
                let last = if e.starts_line() && e.line() > s.line() { e.line() - 1 } else { e.line() };
                (s.line(), last)
            }
            None => {
                let l = b.iter_at_mark(&b.get_insert()).line();
                (l, l)
            }
        }
    }

    fn duplicate(&self) {
        let Some(d) = self.current() else { return };
        let b = d.view().buffer();
        b.begin_user_action();
        if let Some((s, mut e)) = b.selection_bounds() {
            let t = b.text(&s, &e, true);
            b.insert(&mut e, &t);
        } else {
            let (l, _) = Self::sel_lines(&b);
            let t = file::line_text(&b, l as usize);
            let mut end = b.iter_at_line(l).unwrap();
            if !end.ends_line() {
                end.forward_to_line_end();
            }
            b.insert(&mut end, &format!("\n{t}"));
        }
        b.end_user_action();
    }

    fn delete_lines(&self) {
        let Some(d) = self.current() else { return };
        let b = d.view().buffer();
        let (a, z) = Self::sel_lines(&b);
        let mut s = b.iter_at_line(a).unwrap();
        let mut e = b.iter_at_line(z).unwrap();
        if !e.forward_line() {
            e = b.end_iter();
            if a > 0 {
                s.backward_char();
            }
        }
        b.begin_user_action();
        b.delete(&mut s, &mut e);
        b.end_user_action();
    }

    fn move_lines(&self, down: bool) {
        if let Some(d) = self.current() {
            d.view().emit_by_name::<()>("move-lines", &[&down]);
        }
    }

    fn toggle_comment(&self) {
        let Some(d) = self.current() else { return };
        let b = d.view().buffer();
        let sb = b.clone().downcast::<sourceview5::Buffer>().ok();
        let mark = sb.and_then(|s| s.language()).and_then(|l| l.metadata("line-comment-start")).map(|s| s.to_string()).unwrap_or_else(|| "#".into());
        let (a, z) = Self::sel_lines(&b);
        let lines: Vec<String> = (a..=z).map(|l| file::line_text(&b, l as usize)).collect();
        let all = lines.iter().filter(|l| !l.trim().is_empty()).all(|l| l.trim_start().starts_with(&mark));
        b.begin_user_action();
        for (k, l) in lines.iter().enumerate() {
            if l.trim().is_empty() {
                continue;
            }
            let new = if all {
                let ind = l.len() - l.trim_start().len();
                let rest = &l[ind + mark.len()..];
                format!("{}{}", &l[..ind], rest.strip_prefix(' ').unwrap_or(rest))
            } else {
                format!("{mark} {l}")
            };
            file::set_line(&b, a as usize + k, &new);
        }
        b.end_user_action();
    }

    // ---- main/more pairs ----

    fn wire_pair(&self, d: &Rc<Doc>) {
        let me = self.me();
        for (p, halves) in d.pairs.clone().into_iter().enumerate() {
            for (side, fi) in halves.into_iter().enumerate() {
                let v = &d.views[fi];
                let g = gtk::GestureClick::builder().button(1).propagation_phase(gtk::PropagationPhase::Capture).build();
                let wa = Rc::downgrade(&me);
                let wd = Rc::downgrade(d);
                let vv = v.clone();
                g.connect_pressed(move |g, n, x, y| {
                    let (Some(a), Some(d)) = (wa.upgrade(), wd.upgrade()) else { return };
                    // a click with move_click held (Control)
                    let m = a.move_mod.get();
                    if n != 1 || m.is_empty() || !g.current_event_state().contains(m) {
                        return;
                    }
                    g.set_state(gtk::EventSequenceState::Claimed);
                    let (bx, by) = vv.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
                    if let Some(it) = vv.iter_at_location(bx.max(0), by) {
                        d.last.set(fi);
                        a.pair_move(&d, fi, it.line() as usize, it.line() as usize);
                        a.update_pos(&d);
                    }
                });
                v.add_controller(g);
                let keys = gtk::EventControllerKey::new();
                keys.set_propagation_phase(gtk::PropagationPhase::Capture);
                let (wa, wd) = (Rc::downgrade(&me), Rc::downgrade(d));
                keys.connect_key_pressed(move |_, key, _, state| {
                    let (Some(a), Some(d)) = (wa.upgrade(), wd.upgrade()) else { return glib::Propagation::Proceed };
                    let state = state & gtk::accelerator_get_default_mod_mask();
                    let k = key.to_lower();
                    let ctrl = gdk::ModifierType::CONTROL_MASK;
                    let undo = state == ctrl && k == gdk::Key::z;
                    let redo = (state == ctrl | gdk::ModifierType::SHIFT_MASK && k == gdk::Key::z) || (state == ctrl && k == gdk::Key::y);
                    if (undo || redo) && a.joint_undo(&d, redo) {
                        return glib::Propagation::Stop;
                    }
                    if !a.move_keys.borrow().iter().any(|&(k, m)| k.to_lower() == key.to_lower() && m == state) {
                        return glib::Propagation::Proceed;
                    }
                    d.last.set(fi);
                    a.move_at_cursor();
                    a.update_pos(&d);
                    glib::Propagation::Stop
                });
                v.add_controller(keys);
                let wd = Rc::downgrade(d);
                v.buffer().connect_changed(move |_| {
                    if let Some(d) = wd.upgrade() {
                        d.follow[p].sides.take();
                        schedule_retag(&d);
                    }
                });
                self.wire_follow(d, p, side, v);
            }
        }
        retag(d);
    }

    /// The other half follows this one: on its scrolling (by the top line shown) and its cursor's moves.
    fn wire_follow(&self, d: &Rc<Doc>, p: usize, side: usize, v: &sourceview5::View) {
        let lead = move |wd: &std::rc::Weak<Doc>| {
            if let Some(d) = wd.upgrade() {
                d.follow[p].lead.set(side);
            }
        };
        // (the half the wheel or the pointer is used in leads)
        let sc = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        sc.set_propagation_phase(gtk::PropagationPhase::Capture);
        let wd = Rc::downgrade(d);
        sc.connect_scroll(move |_, _, _| {
            lead(&wd);
            if let Some(d) = wd.upgrade() {
                d.follow[p].by_cursor.set(false);
                d.follow[p].quiet.set(None); // (the wheel: the user's own scrolling again)
            }
            glib::Propagation::Proceed
        });
        v.add_controller(sc);
        let fc = gtk::EventControllerFocus::new();
        let wd = Rc::downgrade(d);
        fc.connect_enter(move |_| lead(&wd));
        v.add_controller(fc);
        // (its scrollbar dragged: this half leads too -- a press anywhere in its scrolled window)
        if let Some(sw) = v.parent() {
            let gc = gtk::GestureClick::new();
            gc.set_propagation_phase(gtk::PropagationPhase::Capture);
            let wd = Rc::downgrade(d);
            gc.connect_pressed(move |_, _, _, _| {
                lead(&wd);
                if let Some(d) = wd.upgrade() {
                    d.follow[p].quiet.set(None);
                }
            });
            sw.add_controller(gc);
        }
        if let Some(adj) = v.vadjustment() {
            let wd = Rc::downgrade(d);
            adj.connect_value_changed(move |_| {
                if let Some(d) = wd.upgrade() {
                    if d.follow[p].lead.get() == side && !d.follow[p].hushed() {
                        follow_soon(&d, p, false);
                    }
                }
            });
        }
        let wd = Rc::downgrade(d);
        let vv = v.clone();
        v.buffer().connect_cursor_position_notify(move |_| {
            if let (Some(d), true) = (wd.upgrade(), vv.has_focus()) {
                d.follow[p].lead.set(side);
                follow_soon(&d, p, true);
            }
        });
    }

    /// Ctrl+Z (Ctrl+Shift+Z, Ctrl+Y) in a pair: the last move undone (redone) in both files, if they are as it left
    /// them; false -- the view's own undo, of its file alone -- when something was typed since, or there is none.
    fn joint_undo(&self, d: &Rc<Doc>, redo: bool) -> bool {
        let (from, to) = if redo { (&d.undone, &d.moves) } else { (&d.moves, &d.undone) };
        let Some(j) = from.borrow_mut().pop() else { return false };
        let now = j.files.map(|fi| fingerprint(&d.files[fi].text()));
        if now != if redo { j.before } else { j.after } {
            from.borrow_mut().clear(); // (the files changed since: the records no longer fit)
            return false;
        }
        for i in 0..2 {
            if j.stepped[i] {
                let b = &d.files[j.files[i]].buf;
                if redo { b.redo() } else { b.undo() }
            }
        }
        let got = j.files.map(|fi| fingerprint(&d.files[fi].text()));
        if got != if redo { j.after } else { j.before } {
            d.moves.borrow_mut().clear();
            d.undone.borrow_mut().clear();
            self.say("the move came back differently in the two files: check each one");
            return true;
        }
        if let Some((p, _)) = d.pair_at(j.files[0]) {
            d.follow[p].hush();
            d.follow[p].asked.set(d.follow[p].asked.get().wrapping_add(1));
        }
        to.borrow_mut().push(j);
        if let Kind::Dict(dv) = &d.kind {
            dv.moved();
        }
        self.say(if redo { "move redone in both files" } else { "move undone in both files (Ctrl+Shift+Z: redo)" });
        true
    }

    /// Ctrl+plus / minus: in a pair, the cursor to the next (previous) group line, the other half following; in any
    /// other file, a bigger (smaller) font.
    fn step_group(&self, forward: bool) {
        let Some(d) = self.current() else { return };
        let fi = d.index();
        let Some((p, _)) = d.pair_at(fi).filter(|_| !matches!(&d.kind, Kind::Dict(dv) if !dv.showing_text())) else {
            self.zoom(if forward { 1.0 } else { -1.0 });
            return;
        };
        let b = d.views[fi].buffer();
        let at = b.iter_at_mark(&b.get_insert()).line() as usize;
        let s = pair::Side::of(&d.files[fi].text(), d.fmt);
        let is_group = |i: &usize| matches!(s.kinds[*i], pair::Kind::Group { .. });
        let to = if forward { (at + 1..s.lines.len()).find(is_group) } else { (0..at.min(s.lines.len())).rev().find(is_group) };
        let Some(to) = to else {
            self.say(if forward { "no group below" } else { "no group above" });
            return;
        };
        file::show_line(&d.views[fi], to);
        d.follow[p].lead.set(d.pair_at(fi).unwrap().1);
        follow_soon(&d, p, true);
        self.update_pos(&d);
    }

    /// The rows of the group the cursor is in, alphabetically (pair::sort_group) -- or, with lines selected, the selected
    /// lines (pair::sort_lines): in a pair's half, or a CSV/text list.
    fn sort_group(&self) {
        let Some(d) = self.current() else { return };
        let csv = match &d.kind {
            Kind::Pair { csv } => *csv,
            Kind::Text => d.files[0].path.borrow().as_ref().is_some_and(|p| p.extension().is_some_and(|e| e == "csv")),
            Kind::Dict(_) => {
                self.say("sort_group: not in a dictionary's concepts view");
                return;
            }
        };
        let v = d.view();
        let b = v.buffer();
        let old = b.text(&b.start_iter(), &b.end_iter(), true).to_string();
        let line = b.iter_at_mark(&b.get_insert()).line() as usize;
        let mut s = pair::Side::new(&old, csv);
        let (sa, sz) = Self::sel_lines(&b);
        if sz > sa {
            // (a selection over several lines: those lines, not the group)
            let n = pair::sort_lines(&mut s, sa as usize, sz as usize);
            let new = s.text();
            file::replace_text(&b, &old, &new);
            let lines = sz - sa + 1;
            self.say(&match n {
                0 => format!("sort_group: no rows in the {lines} selected lines"),
                _ => format!("{lines} selected lines: {n} rows in alphabetical order{}", if old == new { " (already were)" } else { " · Ctrl+Z undoes it" }),
            });
            return;
        }
        match pair::sort_group(&mut s, line) {
            None => self.say("sort_group: no rows of its own in the group here"),
            Some((h, n)) => {
                let new = s.text();
                file::replace_text(&b, &old, &new);
                let what = h.map(|h| s.lines[h].trim().to_string()).unwrap_or_else(|| "the list".into());
                self.say(&format!("{what}: {n} rows in alphabetical order{}", if old == new { " (already were)" } else { " · Ctrl+Z undoes it" }));
            }
        }
    }

    fn move_at_cursor(&self) {
        let Some(d) = self.current() else { return };
        if let Kind::Dict(dv) = &d.kind {
            if !dv.showing_text() {
                dv.move_focused();
                return;
            }
        }
        let fi = d.index();
        if d.pair_at(fi).is_none() {
            self.say("move_item: only in a main/more pair");
            return;
        }
        let b = d.views[fi].buffer();
        let (a, z) = Self::sel_lines(&b);
        self.pair_move(&d, fi, a as usize, z as usize);
    }

    /// A move in a pair's view: the moved lines shown where they landed, the cursor left where they were.
    fn pair_move(&self, d: &Rc<Doc>, fi: usize, a: usize, z: usize) {
        match self.move_in_pair(d, fi, a, z) {
            Err(e) => self.say(&e),
            Ok(m) => {
                let (p, side) = d.pair_at(fi).unwrap();
                let dfi = d.pairs[p][1 - side];
                file::show_line(&d.views[dfi], m.at);
                flash(&d.files[dfi].buf, m.at);
                let sv = &d.views[fi];
                let n = d.files[fi].line_count().saturating_sub(1);
                if let Some(it) = sv.buffer().iter_at_line(a.min(n) as i32) {
                    sv.buffer().place_cursor(&it);
                }
                let f = &d.follow[p];
                f.asked.set(f.asked.get().wrapping_add(1)); // (the moved line shown, not the group's top)
                f.hush(); // (nor the scrolling the change makes in this half: the other one stays where the move shows)
                self.say(&m.say);
            }
        }
    }

    /// Move the items (entries, groups) on lines `a..=z` of file `fi` to the other half of its pair: both files changed
    /// as one undo step each, the move recorded for Ctrl+Z in both.
    fn move_in_pair(&self, d: &Rc<Doc>, fi: usize, a: usize, z: usize) -> Result<Moved, String> {
        let Some((p, side)) = d.pair_at(fi) else { return Err("move_item: only in a main/more pair".into()) };
        let dfi = d.pairs[p][1 - side];
        let (sf, df) = (&d.files[fi], &d.files[dfi]);
        let (st, dt) = (sf.text(), df.text());
        let mut s = pair::Side::of(&st, d.fmt);
        let mut t = pair::Side::of(&dt, d.fmt);
        if let Kind::Dict(dv) = &d.kind {
            s.sections = dv.order.clone();
        }
        let dict = d.fmt == pair::Format::Dict;
        let order = if dict { pair::Order::default() } else { pair::detect_order(&s, &t) };
        let blank = pair::blank_style(&s, &t);
        let items = |x: &pair::Side| x.kinds.iter().filter(|k| **k == pair::Kind::Item).count();
        let before = items(&s);
        let Some(at) = pair::move_lines(&mut s, &mut t, a, z, &order, &blank) else {
            return Err(if dict { "nothing to move there: an entry or a section heading moves".into() } else { "nothing to move there: an item or a group line moves".into() });
        };
        let moved = before - items(&s);
        let (sn, tn) = (s.text(), t.text());
        file::replace_text(&sf.buf, &st, &sn);
        file::replace_text(&df.buf, &dt, &tn);
        let (mut stepped, mut b4, mut af) = ([false; 2], [0; 2], [0; 2]);
        (stepped[side], stepped[1 - side]) = (st != sn, dt != tn);
        (b4[side], b4[1 - side]) = (fingerprint(&st), fingerprint(&dt));
        (af[side], af[1 - side]) = (fingerprint(&sf.text()), fingerprint(&df.text()));
        d.moves.borrow_mut().push(Joint { files: d.pairs[p], stepped, before: b4, after: af });
        d.undone.borrow_mut().clear();
        let to = if side == 0 { "more" } else { "main" };
        let say = if dict {
            let lang = match &d.kind {
                Kind::Dict(dv) => dv.lang_of(fi).map(|l| format!("{l} ")).unwrap_or_default(),
                _ => String::new(),
            };
            let first = t.lines.get(at).cloned().unwrap_or_default();
            let what = if moved == 1 { format!("`{}`", first.chars().take(60).collect::<String>()) } else { format!("{moved} entries") };
            format!("moved {lang}{what} to {to}, by FREQ · Ctrl+Z undoes it in both")
        } else {
            let cols = s.columns();
            let keys: Vec<String> = order
                .0
                .iter()
                .map(|k| match k {
                    pair::Key::Column { col, desc } => {
                        let name = cols.get(*col).cloned().unwrap_or_else(|| format!("column {}", col + 1));
                        format!("{name} {}", if *desc { "↓" } else { "↑" })
                    }
                    pair::Key::Name(_) => "name".into(),
                })
                .collect();
            let how = if keys.is_empty() { "where it stood in its group (no order found)".into() } else { format!("by {}", keys.join(", then ")) };
            format!("moved {moved} item{} to {to}, {how} · Ctrl+Z undoes it in both", if moved == 1 { "" } else { "s" })
        };
        Ok(Moved { at, to_more: side == 0, say })
    }

    fn other_side(&self) {
        let Some(d) = self.current() else { return };
        match &d.kind {
            Kind::Dict(dv) if !dv.showing_text() => {}
            _ => {
                if let Some((p, side)) = d.pair_at(d.index()) {
                    let i = d.pairs[p][1 - side];
                    d.last.set(i);
                    d.views[i].grab_focus();
                }
            }
        }
    }

    /// The cursor to the next (previous) block of lines changed since the last commit.
    fn step_change(&self, forward: bool) {
        let Some(d) = self.current() else { return };
        let v = d.view();
        let b = v.buffer();
        let at = b.iter_at_mark(&b.get_insert()).line() as usize;
        match d.files[d.index()].changes.step(at, forward) {
            Some(l) => file::show_line(v, l),
            None => self.say("no changes since the last commit"),
        }
    }

    fn toggle_view(&self) {
        if let Some(Kind::Dict(dv)) = self.current().as_deref().map(|d| &d.kind) {
            dv.toggle_view();
        }
    }
}

/// In a CSV: the name of the column the cursor is in (its header's), and which of how many.
fn csv_field(f: &FileBuf, b: &gtk::TextBuffer, at: &gtk::TextIter) -> Option<String> {
    let is_csv = f.path.borrow().as_ref().and_then(|p| p.extension().map(|e| e == "csv"))?;
    if !is_csv {
        return None;
    }
    let line = file::line_text(b, at.line() as usize);
    if line.starts_with('#') || line.starts_with('[') || line.starts_with('<') || line.is_empty() {
        return None;
    }
    let before: String = line.chars().take(at.line_offset() as usize).collect();
    let mut quoted = false;
    let k = before.chars().filter(|&c| {
        if c == '"' {
            quoted = !quoted;
        }
        c == ',' && !quoted
    }).count();
    // (the header: the first line not a comment, within the first lines)
    let head = (0..b.line_count().min(60)).map(|i| file::line_text(b, i as usize)).find(|l| !l.starts_with('#') && !l.trim().is_empty())?;
    let cols = pair::csv_fields(&head);
    let name = cols.get(k).cloned().unwrap_or_else(|| "?".into());
    Some(format!("{name} ({}/{})", k + 1, cols.len()))
}

/// A modifier as people write it: "Ctrl+", "Ctrl+Shift+".
fn mod_label(m: gdk::ModifierType) -> String {
    [(gdk::ModifierType::CONTROL_MASK, "Ctrl+"), (gdk::ModifierType::ALT_MASK, "Alt+"), (gdk::ModifierType::SHIFT_MASK, "Shift+"), (gdk::ModifierType::SUPER_MASK, "Super+")]
        .iter()
        .filter(|(f, _)| m.contains(*f))
        .map(|(_, s)| *s)
        .collect()
}

// ---- the pair's look: group lines bold, comments dim, a moved line lit a moment; the halves' counts ----

fn tags(buf: &gtk::TextBuffer) -> (gtk::TextTag, gtk::TextTag) {
    let t = buf.tag_table();
    let g = t.lookup("plume-group").unwrap_or_else(|| {
        let g = gtk::TextTag::builder().name("plume-group").weight(700).foreground("#3584e4").build();
        t.add(&g);
        g
    });
    let c = t.lookup("plume-comment").unwrap_or_else(|| {
        let c = gtk::TextTag::builder().name("plume-comment").foreground("#888a85").style(gtk::pango::Style::Italic).build();
        t.add(&c);
        c
    });
    (g, c)
}

fn flash(buf: &impl IsA<gtk::TextBuffer>, line: usize) {
    let b = buf.as_ref().clone();
    let t = b.tag_table();
    let tag = t.lookup("plume-moved").unwrap_or_else(|| {
        let x = gtk::TextTag::builder().name("plume-moved").paragraph_background("rgba(246,211,45,0.45)").build();
        t.add(&x);
        x
    });
    let Some(s) = b.iter_at_line(line as i32) else { return };
    let mut e = s;
    e.forward_line();
    b.apply_tag(&tag, &s, &e);
    glib::timeout_add_local_once(std::time::Duration::from_millis(1600), move || {
        b.remove_tag(&tag, &b.start_iter(), &b.end_iter());
    });
}

/// The other half to the lead's group, a moment after (scrolling asks many times).
fn follow_soon(d: &Rc<Doc>, p: usize, by_cursor: bool) {
    let f = &d.follow[p];
    let n = f.asked.get().wrapping_add(1);
    f.asked.set(n);
    if by_cursor {
        f.by_cursor.set(true); // (till the wheel is used: a cursor's move scrolls too, animated)
    }
    let w = Rc::downgrade(d);
    glib::timeout_add_local_once(std::time::Duration::from_millis(30), move || {
        if let Some(d) = w.upgrade() {
            if d.follow[p].asked.get() == n {
                follow(&d, p);
            }
        }
    });
}

/// Scroll the other half so its line of the lead's group stands where the lead's group line does (not past that
/// group's end there, while the lead shows its group's lower part).
fn follow(d: &Doc, p: usize) {
    let fw = &d.follow[p];
    let [m, o] = d.pairs[p];
    let src = fw.lead.get().min(1);
    let (sv, dv) = if src == 0 { (&d.views[m], &d.views[o]) } else { (&d.views[o], &d.views[m]) };
    if !sv.is_mapped() || !dv.is_mapped() {
        return;
    }
    let sides = fw.sides.borrow().clone();
    let sides = sides.unwrap_or_else(|| {
        let s = Rc::new((pair::Side::of(&d.files[m].text(), d.fmt), pair::Side::of(&d.files[o].text(), d.fmt)));
        *fw.sides.borrow_mut() = Some(s.clone());
        s
    });
    let (ss, ds) = if src == 0 { (&sides.0, &sides.1) } else { (&sides.1, &sides.0) };
    let rect = sv.visible_rect();
    // (the cursor's line after it moved, while shown; else the top line shown)
    let b = sv.buffer();
    let cur = b.iter_at_mark(&b.get_insert());
    let (cy, ch) = sv.line_yrange(&cur);
    let line = if fw.by_cursor.get() && cy + ch > rect.y() && cy < rect.y() + rect.height() {
        cur.line()
    } else {
        sv.line_at_y(rect.y()).0.line()
    };
    let Some((h, at, end)) = pair::counterpart(ss, ds, line.max(0) as usize) else { return };
    let y_of = |v: &sourceview5::View, n: usize| v.buffer().iter_at_line(n as i32).map(|it| v.line_yrange(&it).0);
    let (Some(hy), Some(ty), Some(ey), Some(adj)) = (y_of(sv, h), y_of(dv, at), y_of(dv, end), dv.vadjustment()) else { return };
    let page = adj.page_size();
    let want = (ty - (hy - rect.y())) as f64;
    let want = want.min((ty as f64).max(ey as f64 - page / 3.0));
    let want = want.clamp(adj.lower(), (adj.upper() - page).max(adj.lower()));
    if (adj.value() - want).abs() >= 1.0 {
        adj.set_value(want);
    }
}

fn schedule_retag(d: &Rc<Doc>) {
    if d.retag_due.replace(true) {
        return;
    }
    let w = Rc::downgrade(d);
    glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
        if let Some(d) = w.upgrade() {
            d.retag_due.set(false);
            retag(&d);
        }
    });
}

fn retag(d: &Doc) {
    let dict = d.fmt == pair::Format::Dict;
    for halves in &d.pairs {
        for (k, &fi) in halves.iter().enumerate() {
            let f = &d.files[fi];
            let b: &gtk::TextBuffer = f.buf.upcast_ref();
            let (g, c) = tags(b);
            b.remove_tag(&g, &b.start_iter(), &b.end_iter());
            b.remove_tag(&c, &b.start_iter(), &b.end_iter());
            let side = pair::Side::of(&f.text(), d.fmt);
            let (mut items, mut groups) = (0, 0);
            for (i, kind) in side.kinds.iter().enumerate() {
                let tag = match kind {
                    pair::Kind::Group { .. } => {
                        groups += 1;
                        &g
                    }
                    pair::Kind::Comment | pair::Kind::Pre if side.lines[i].starts_with('#') => &c,
                    pair::Kind::Item => {
                        items += !(dict && pair::is_child(&side.lines[i])) as usize;
                        continue;
                    }
                    _ => continue,
                };
                if let Some(s) = b.iter_at_line(i as i32) {
                    let mut e = s;
                    if !e.ends_line() {
                        e.forward_to_line_end();
                    }
                    b.apply_tag(tag, &s, &e);
                }
            }
            let which = if k == 0 { "main" } else { "more" };
            let unsaved = if f.buf.is_modified() { "  <span foreground=\"#c64600\"><b>● not saved</b></span>" } else { "" };
            let (it, gr) = if dict { ("families", "sections") } else { ("items", "groups") };
            if let Some(Some(h)) = d.heads.get(fi) {
                h.set_markup(&format!("<b>{which}</b>  <small>{} · {items} {it} in {groups} {gr}</small>{unsaved}", glib::markup_escape_text(&f.name())));
            }
        }
    }
}
