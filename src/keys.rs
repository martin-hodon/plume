//! THE SHORTCUTS IN A PLAIN TEXT FILE: `action = shortcut [shortcut ...]` (data/keys.txt is the default, copied to
//! ~/.config/plume/keys.txt on the first start; a user's file need only name what it changes).

use std::collections::BTreeMap;
use std::path::PathBuf;

pub const DEFAULTS: &str = include_str!("../data/keys.txt");

/// Keys that are no window action: `move_click` (a modifier, for the mouse) and `move_key` (in a pair's views only,
/// so Tab elsewhere still indents).
pub const SPECIAL: &[&str] = &["move_click", "move_key"];

/// The actions a shortcut can run.
pub const ACTIONS: &[&str] = &[
    "new", "open", "quick_open", "save", "save_as", "save_all", "close", "quit", "reload", "next_file", "prev_file", "toggle_files", "files_or_folder",
    "find", "find_next", "find_prev", "replace", "goto_line", "duplicate_line", "delete_line", "move_line_up",
    "move_line_down", "toggle_comment", "wrap_lines", "zoom_in", "zoom_out", "zoom_reset", "next_group", "prev_group", "sort_group", "move_item", "other_side",
    "toggle_view", "next_change", "prev_change", "edit_keys", "reload_keys", "edit_words",
];

pub fn path() -> PathBuf {
    gtk::glib::user_config_dir().join("plume").join("keys.txt")
}

/// The user's file, made from the defaults if there is none.
pub fn ensure_file() -> PathBuf {
    let p = path();
    if !p.exists() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(&p, DEFAULTS);
    }
    p
}

/// `action -> shortcuts` of a file's text; the lines it could not read, as messages.
pub fn parse(text: &str) -> (BTreeMap<String, Vec<String>>, Vec<String>) {
    let mut out = BTreeMap::new();
    let mut bad = vec![];
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            bad.push(format!("line {}: no `=`", n + 1));
            continue;
        };
        let k = k.trim().to_string();
        if !SPECIAL.contains(&k.as_str()) && !ACTIONS.contains(&k.as_str()) {
            bad.push(format!("line {}: no action `{k}`", n + 1));
            continue;
        }
        let accels: Vec<String> = v.split_whitespace().map(str::to_string).collect();
        for a in &accels {
            let probe = if k == "move_click" { format!("{a}a") } else { a.clone() };
            if gtk::accelerator_parse(&probe).is_none() {
                bad.push(format!("line {}: `{a}` is no shortcut", n + 1));
            }
        }
        out.insert(k, accels);
    }
    (out, bad)
}

/// The defaults with the user's file over them.
pub fn load() -> (BTreeMap<String, Vec<String>>, Vec<String>) {
    let (mut map, _) = parse(DEFAULTS);
    let text = std::fs::read_to_string(ensure_file()).unwrap_or_default();
    let (user, bad) = parse(&text);
    map.extend(user);
    (map, bad)
}

#[cfg(test)]
mod tests {
    #[test]
    fn defaults_read() {
        // (no GTK here: only the file's form)
        for line in super::DEFAULTS.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            let k = line.split('=').next().unwrap().trim();
            assert!(super::SPECIAL.contains(&k) || super::ACTIONS.contains(&k), "{k}");
        }
    }
}
