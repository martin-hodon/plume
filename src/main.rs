//! plume: a small text editor for GNOME (GTK 4, GtkSourceView 5) -- line numbers, the open files listed on the
//! left, shortcuts in a plain text file, welle's main/more list pairs side by side (moving items and groups between
//! them by a click) and its dictionaries as concepts across languages.

mod app;
mod changes;
mod dict;
mod dictview;
mod file;
mod fold;
mod folder;
mod keys;
mod pair;
mod quickopen;
mod words;

use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::rc::Rc;

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id("io.github.plume.Editor").flags(gio::ApplicationFlags::HANDLES_OPEN).build();
    let state: Rc<RefCell<Option<Rc<app::App>>>> = Rc::new(RefCell::new(None));
    let window = {
        let state = state.clone();
        move |a: &gtk::Application| -> (Rc<app::App>, bool) {
            if let Some(s) = state.borrow().as_ref() {
                return (s.clone(), false);
            }
            sourceview5::init();
            // (the feather: data/io.github.plume.Editor.svg, installed into the icon theme by install.sh)
            gtk::Window::set_default_icon_name("io.github.plume.Editor");
            let s = app::App::new(a);
            *state.borrow_mut() = Some(s.clone());
            (s, true)
        }
    };
    let w = window.clone();
    app.connect_activate(move |a| {
        let (s, fresh) = w(a);
        if fresh {
            s.restore_session();
        }
        s.win.present();
    });
    app.connect_open(move |a, files, _| {
        let (s, _) = window(a);
        s.open_paths(&file::paths(files));
        s.win.present();
    });
    app.run()
}
