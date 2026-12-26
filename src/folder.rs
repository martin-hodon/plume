//! The sidebar's folder page: the folder the current file is in, its files and subfolders (opened by a click,
//! a folder unfolded), beside the list of the open files. A main/more pair is one row (`animals.txt ⇄`).
use crate::dict::topic_name;
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const ATTRS: &str = "standard::name,standard::display-name,standard::type,standard::is-hidden";
/// not shown: build and cache folders
const SKIP: &[&str] = &["__pycache__", "node_modules", "target"];

pub struct Folder {
    pub page: gtk::Box,
    view: gtk::ListView,
    head: gtk::Label,
    root: RefCell<Option<PathBuf>>,
}

fn file_of(fi: &gio::FileInfo) -> Option<gio::File> {
    fi.attribute_object("standard::file").and_downcast::<gio::File>()
}

fn is_dir(fi: &gio::FileInfo) -> bool {
    fi.file_type() == gio::FileType::Directory
}

/// `X.main.EXT` or `X.more.EXT` with the other one beside it.
fn is_half(fi: &gio::FileInfo) -> bool {
    let name = fi.name();
    let n = name.to_string_lossy();
    let other = if n.contains(".main.") { n.replacen(".main.", ".more.", 1) } else { n.replacen(".more.", ".main.", 1) };
    other != n && !is_dir(fi) && file_of(fi).and_then(|f| f.path()).is_some_and(|p| p.with_file_name(other).is_file())
}

/// A folder's entries: no hidden ones, of a pair its main file alone (it opens as the pair), the folders first, then by name (case aside).
fn listing(dir: &gio::File) -> gio::ListModel {
    let dl = gtk::DirectoryList::new(Some(ATTRS), Some(dir));
    let filter = gtk::CustomFilter::new(|o| {
        let Some(fi) = o.downcast_ref::<gio::FileInfo>() else { return false };
        let n = fi.name();
        let n = n.to_string_lossy();
        !fi.is_hidden() && !n.starts_with('.') && !SKIP.contains(&n.as_ref()) && !(n.contains(".more.") && is_half(fi))
    });
    let sorter = gtk::CustomSorter::new(|a, b| {
        let (a, b) = (a.downcast_ref::<gio::FileInfo>().unwrap(), b.downcast_ref::<gio::FileInfo>().unwrap());
        let key = |f: &gio::FileInfo| (!is_dir(f), topic_name(&f.display_name()).to_lowercase());
        key(a).cmp(&key(b)).into()
    });
    gtk::SortListModel::new(Some(gtk::FilterListModel::new(Some(dl), Some(filter))), Some(sorter)).upcast()
}

impl Folder {
    /// `open`: a file clicked.
    pub fn new(open: impl Fn(PathBuf) + 'static) -> Rc<Folder> {
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().unwrap();
            let l = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Middle).build();
            let e = gtk::TreeExpander::new();
            e.set_child(Some(&l));
            li.set_child(Some(&e));
        });
        factory.connect_bind(|_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().unwrap();
            let (Some(e), Some(row)) = (li.child().and_downcast::<gtk::TreeExpander>(), li.item().and_downcast::<gtk::TreeListRow>()) else { return };
            e.set_list_row(Some(&row));
            let (Some(l), Some(fi)) = (e.child().and_downcast::<gtk::Label>(), row.item().and_downcast::<gio::FileInfo>()) else { return };
            let n = fi.display_name();
            if is_dir(&fi) {
                l.set_markup(&format!("<b>{}/</b>", glib::markup_escape_text(&n)));
            } else if is_half(&fi) {
                l.set_markup(&format!("{} <span alpha=\"55%\">⇄</span>", glib::markup_escape_text(&topic_name(&n))));
            } else {
                l.set_text(&n);
            }
            l.set_tooltip_text(is_half(&fi).then_some("main ⇄ more: two files, opened as one"));
        });
        let view = gtk::ListView::new(None::<gtk::NoSelection>, Some(factory));
        view.set_single_click_activate(true);
        view.add_css_class("navigation-sidebar");
        view.connect_activate(move |lv, pos| {
            let Some(row) = lv.model().and_then(|m| m.item(pos)).and_downcast::<gtk::TreeListRow>() else { return };
            let Some(fi) = row.item().and_downcast::<gio::FileInfo>() else { return };
            if is_dir(&fi) {
                row.set_expanded(!row.is_expanded());
            } else if let Some(p) = file_of(&fi).and_then(|f| f.path()) {
                open(p);
            }
        });
        let head = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::Start).css_classes(["dim-label", "caption"]).build();
        let up = gtk::Button::builder().icon_name("go-up-symbolic").css_classes(["flat"]).tooltip_text("the folder above").build();
        let bar = gtk::Box::builder().spacing(4).margin_start(8).margin_end(4).build();
        bar.append(&head);
        bar.append(&up);
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.append(&bar);
        page.append(&gtk::ScrolledWindow::builder().child(&view).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
        let f = Rc::new(Folder { page, view, head, root: RefCell::new(None) });
        let w = Rc::downgrade(&f);
        up.connect_clicked(move |_| {
            if let Some(f) = w.upgrade() {
                let above = f.root.borrow().as_ref().and_then(|r| r.parent().map(Path::to_path_buf));
                if let Some(p) = above {
                    f.set_root(&p);
                }
            }
        });
        f
    }

    /// Shown for the file at `p`: its folder -- unless it is already within the one shown (gone up to, or a
    /// subfolder's file opened from it).
    pub fn show_for(&self, p: Option<&Path>) {
        let Some(dir) = p.and_then(Path::parent) else { return };
        if self.root.borrow().as_ref().is_some_and(|r| dir.starts_with(r)) {
            return;
        }
        self.set_root(dir);
    }

    fn set_root(&self, dir: &Path) {
        *self.root.borrow_mut() = Some(dir.to_path_buf());
        let home = glib::home_dir();
        let shown = match dir.strip_prefix(&home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => dir.display().to_string(),
        };
        self.head.set_text(&shown);
        self.head.set_tooltip_text(Some(&dir.display().to_string()));
        let tree = gtk::TreeListModel::new(listing(&gio::File::for_path(dir)), false, false, |o| {
            let fi = o.downcast_ref::<gio::FileInfo>()?;
            if !is_dir(fi) {
                return None;
            }
            file_of(fi).map(|f| listing(&f))
        });
        self.view.set_model(Some(&gtk::NoSelection::new(Some(tree))));
    }
}
