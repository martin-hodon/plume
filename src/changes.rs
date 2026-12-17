//! LINES CHANGED SINCE THE LAST COMMIT: the file as git's HEAD has it, compared line by line with the buffer and
//! shown as a bar beside the line numbers -- green added, blue changed, a red notch where lines were deleted. A
//! file git does not have yet (but would) is all added; one outside git, or ignored, shows nothing.
//!
//! Only a hash a line is kept of the committed copy; the comparison runs a moment after the typing stops.

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene};
use sourceview5::prelude::*;
use sourceview5::subclass::prelude::*;
use std::cell::{Cell, RefCell};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::{Rc, Weak};

pub const ADDED: u8 = 1;
pub const CHANGED: u8 = 2;
/// lines deleted just above this one
pub const DEL_ABOVE: u8 = 4;
/// lines deleted below this one (the last)
pub const DEL_BELOW: u8 = 8;
const BAR: u8 = ADDED | CHANGED;

/// The most edits the comparison looks for before calling the whole differing middle changed.
const MAX_EDITS: i32 = 1500;

// ---- the comparison ----

/// A hash a line (the empty line GTK shows after a final newline left out: never marked).
pub fn hashes(text: &str) -> Vec<u64> {
    text.strip_suffix('\n').unwrap_or(text).split('\n')
        .map(|l| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            l.hash(&mut h);
            h.finish()
        })
        .collect()
}

/// A mark a line of `cur`, as against `base`.
pub fn marks(base: &[u64], cur: &[u64]) -> Vec<u8> {
    let mut m = vec![0u8; cur.len()];
    let pre = base.iter().zip(cur).take_while(|(a, b)| a == b).count();
    let suf = base[pre..].iter().rev().zip(cur[pre..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&base[pre..base.len() - suf], &cur[pre..cur.len() - suf]);
    let same = myers(a, b).unwrap_or_default();
    let (mut i, mut j) = (0, 0);
    for (si, sj) in same.into_iter().chain(std::iter::once((a.len(), b.len()))) {
        hunk(&mut m, pre + j, si - i, sj - j);
        (i, j) = (si + 1, sj + 1);
    }
    m
}

/// `dels` lines of the old text in place of `ins` lines at line `at`: as many changed as both have, the rest added
/// or a notch for the deleted.
fn hunk(m: &mut [u8], at: usize, dels: usize, ins: usize) {
    let ch = dels.min(ins);
    m[at..at + ch].iter_mut().for_each(|x| *x |= CHANGED);
    m[at + ch..at + ins].iter_mut().for_each(|x| *x |= ADDED);
    if dels > ins {
        let below = at + ins;
        if below < m.len() {
            m[below] |= DEL_ABOVE;
        } else if below > 0 {
            m[below - 1] |= DEL_BELOW;
        }
    }
}

/// The lines `a` and `b` have in common, as (index in a, index in b) in order -- Myers' shortest edit script; `None`
/// when they differ in more than MAX_EDITS lines (then the caller takes them as all different).
fn myers(a: &[u64], b: &[u64]) -> Option<Vec<(usize, usize)>> {
    let (n, m) = (a.len() as i32, b.len() as i32);
    if n == 0 || m == 0 {
        return Some(vec![]);
    }
    let max = (n + m).min(MAX_EDITS);
    let off = max + 1;
    let mut v = vec![0i32; (2 * off + 1) as usize];
    // trace[d]: the furthest x on each diagonal k (-d..=d) after d edits
    let mut trace: Vec<Vec<i32>> = Vec::new();
    for d in 0..=max {
        for k in (-d..=d).step_by(2) {
            let down = k == -d || (k != d && v[(off + k - 1) as usize] < v[(off + k + 1) as usize]);
            let mut x = if down { v[(off + k + 1) as usize] } else { v[(off + k - 1) as usize] + 1 };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[(off + k) as usize] = x;
            if x >= n && y >= m {
                trace.push(v[(off - d) as usize..=(off + d) as usize].to_vec());
                return Some(back(&trace, n, m));
            }
        }
        trace.push(v[(off - d) as usize..=(off + d) as usize].to_vec());
    }
    None
}

/// The common lines, from the path Myers found (walked back from the end).
fn back(trace: &[Vec<i32>], n: i32, m: i32) -> Vec<(usize, usize)> {
    let at = |d: i32, k: i32| trace[d as usize][(k + d) as usize];
    let (mut x, mut y) = (n, m);
    let mut same = vec![];
    for d in (1..trace.len() as i32).rev() {
        let k = x - y;
        let down = k == -d || (k != d && at(d - 1, k - 1) < at(d - 1, k + 1));
        let pk = if down { k + 1 } else { k - 1 };
        let px = at(d - 1, pk);
        let py = px - pk;
        while x > px && y > py {
            x -= 1;
            y -= 1;
            same.push((x as usize, y as usize));
        }
        (x, y) = (px, py);
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        same.push((x as usize, y as usize));
    }
    same.reverse();
    same
}

// ---- git ----

/// git's HEAD copy of a file: empty when git does not have it yet but would (new), `None` outside git or ignored.
pub fn committed(path: &Path) -> Option<String> {
    let dir = path.parent()?;
    let name = path.file_name()?.to_str()?;
    let git = |args: &[&str]| {
        Command::new("git").arg("-C").arg(dir).args(args).env("GIT_OPTIONAL_LOCKS", "0").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()
    };
    let out = git(&["show", &format!("HEAD:./{name}")])?;
    if out.status.success() {
        return String::from_utf8(out.stdout).ok();
    }
    let st = git(&["status", "--porcelain", "--", name])?;
    (st.status.success() && st.stdout.starts_with(b"??")).then(String::new)
}

// ---- a buffer's changes ----

pub struct Changes {
    buf: glib::WeakRef<sourceview5::Buffer>,
    base: RefCell<Option<Vec<u64>>>,
    marks: RefCell<Vec<u8>>,
    bars: RefCell<Vec<glib::WeakRef<Bar>>>,
    pending: Cell<bool>,
    /// which git read is the latest (an older one answering late is dropped)
    asked: Cell<u32>,
    /// told when the marks change (the status line)
    pub on_update: RefCell<Option<Box<dyn Fn()>>>,
}

impl Changes {
    pub fn new(buf: &sourceview5::Buffer) -> Rc<Changes> {
        let c = Rc::new(Changes {
            buf: buf.downgrade(),
            base: RefCell::new(None),
            marks: RefCell::new(vec![]),
            bars: RefCell::new(vec![]),
            pending: Cell::new(false),
            asked: Cell::new(0),
            on_update: RefCell::new(None),
        });
        let w = Rc::downgrade(&c);
        buf.connect_changed(move |_| {
            if let Some(c) = w.upgrade() {
                c.schedule();
            }
        });
        c
    }

    /// The bar beside a view's line numbers.
    pub fn attach(self: &Rc<Self>, v: &sourceview5::View) {
        let bar: Bar = glib::Object::new();
        bar.set_width_request(5);
        *bar.imp().changes.borrow_mut() = Rc::downgrade(self);
        ViewExt::gutter(v, gtk::TextWindowType::Left).insert(&bar, -10); // (right of the line numbers, -30)
        self.bars.borrow_mut().push(bar.downgrade());
    }

    /// Read git's copy again (in the background).
    pub fn load(self: &Rc<Self>, path: PathBuf) {
        let n = self.asked.get().wrapping_add(1);
        self.asked.set(n);
        let w = Rc::downgrade(self);
        let job = gtk::gio::spawn_blocking(move || committed(&path).map(|t| if t.is_empty() { vec![] } else { hashes(&t) }));
        glib::spawn_future_local(async move {
            let Ok(base) = job.await else { return };
            let Some(c) = w.upgrade() else { return };
            if c.asked.get() == n {
                *c.base.borrow_mut() = base;
                c.update();
            }
        });
    }

    fn schedule(self: &Rc<Self>) {
        if self.base.borrow().is_none() || self.pending.replace(true) {
            return;
        }
        let w: Weak<Changes> = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            if let Some(c) = w.upgrade() {
                c.pending.set(false);
                c.update();
            }
        });
    }

    fn update(&self) {
        let new = match (self.base.borrow().as_ref(), self.buf.upgrade()) {
            (Some(base), Some(b)) => marks(base, &hashes(&b.text(&b.start_iter(), &b.end_iter(), true))),
            _ => vec![],
        };
        if *self.marks.borrow() == new {
            return;
        }
        *self.marks.borrow_mut() = new;
        self.bars.borrow_mut().retain(|w| w.upgrade().map(|b| b.queue_draw()).is_some());
        if let Some(f) = self.on_update.borrow().as_ref() {
            f();
        }
    }

    /// Lines added, lines changed, places lines were deleted.
    pub fn counts(&self) -> (usize, usize, usize) {
        let m = self.marks.borrow();
        let n = |f: u8| m.iter().filter(|&&x| x & f != 0).count();
        (n(ADDED), n(CHANGED), n(DEL_ABOVE) + n(DEL_BELOW))
    }

    /// The first line of the next (or previous) change from line `from`, round the end.
    pub fn step(&self, from: usize, forward: bool) -> Option<usize> {
        let m = self.marks.borrow();
        let start = |l: usize| m[l] & (DEL_ABOVE | DEL_BELOW) != 0 || (m[l] & BAR != 0 && (l == 0 || m[l - 1] & BAR == 0));
        let n = m.len();
        (1..=n).map(|i| if forward { (from + i) % n } else { (from + n * 2 - i) % n }).find(|&l| start(l))
    }
}

// ---- the bar ----

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Bar {
        pub changes: RefCell<Weak<Changes>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Bar {
        const NAME: &'static str = "PlumeChangeBar";
        type Type = super::Bar;
        type ParentType = sourceview5::GutterRenderer;
    }

    impl ObjectImpl for Bar {}
    impl WidgetImpl for Bar {}

    impl GutterRendererImpl for Bar {
        fn snapshot_line(&self, snap: &gtk::Snapshot, lines: &sourceview5::GutterLines, line: u32) {
            let Some(c) = self.changes.borrow().upgrade() else { return };
            let m = c.marks.borrow().get(line as usize).copied().unwrap_or(0);
            if m == 0 {
                return;
            }
            let (y, h) = lines.line_yrange(line, sourceview5::GutterRendererAlignmentMode::Cell);
            let (y, h, w) = (y as f32, h as f32, self.obj().width() as f32);
            if m & BAR != 0 {
                let col = if m & ADDED != 0 { gdk::RGBA::new(0.18, 0.76, 0.49, 1.0) } else { gdk::RGBA::new(0.21, 0.52, 0.89, 1.0) };
                snap.append_color(&col, &graphene::Rect::new(1.0, y, 3.0, h));
            }
            let red = gdk::RGBA::new(0.88, 0.11, 0.14, 1.0);
            if m & DEL_ABOVE != 0 {
                snap.append_color(&red, &graphene::Rect::new(0.0, y - 2.0, w, 4.0));
            }
            if m & DEL_BELOW != 0 {
                snap.append_color(&red, &graphene::Rect::new(0.0, y + h - 2.0, w, 4.0));
            }
        }
    }
}

glib::wrapper! {
    pub struct Bar(ObjectSubclass<imp::Bar>) @extends sourceview5::GutterRenderer, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(a: &str, b: &str) -> Vec<u8> {
        marks(&hashes(a), &hashes(b))
    }

    #[test]
    fn same() {
        assert!(run("a\nb\nc\n", "a\nb\nc\n").iter().all(|&m| m == 0));
    }

    #[test]
    fn added_changed_deleted() {
        // b changed, x added after c, e deleted (notch on f)
        assert_eq!(run("a\nb\nc\nd\ne\nf", "a\nB\nc\nx\nd\nf"), vec![0, CHANGED, 0, ADDED, 0, DEL_ABOVE]);
        // the end deleted
        assert_eq!(run("a\nb\nc", "a"), vec![DEL_BELOW]);
        // a file git does not have yet: all added
        assert_eq!(marks(&[], &hashes("a\nb")), vec![ADDED, ADDED]);
    }

    #[test]
    fn moved_line() {
        // c moved to the top: one added, one deleted
        let m = run("a\nb\nc\nd", "c\na\nb\nd");
        assert_eq!(m.iter().filter(|&&x| x & ADDED != 0).count(), 1);
        assert_eq!(m.iter().filter(|&&x| x & (DEL_ABOVE | DEL_BELOW) != 0).count(), 1);
    }

    #[test]
    fn edits_found_are_least() {
        // many scattered edits: the same lines kept wherever they are
        let a: Vec<String> = (0..400).map(|i| format!("l{i}")).collect();
        let mut b = a.clone();
        for i in (0..400).step_by(7) {
            b[i] = format!("x{i}");
        }
        let m = run(&a.join("\n"), &b.join("\n"));
        assert_eq!(m.iter().filter(|&&x| x == CHANGED).count(), (0..400).step_by(7).count());
        assert_eq!(m.iter().filter(|&&x| x != 0 && x != CHANGED).count(), 0);
    }
}
