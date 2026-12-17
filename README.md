# plume

A small text editor for GNOME (Rust, GTK 4, GtkSourceView 5), made for welle's data files: line numbers, the open
files listed on the left, shortcuts in a plain text file, **main/more list pairs** side by side with items moved
between them by a click, and **dictionaries** shown as concepts across their languages.

    cargo run --release -- FILE...      # or ./install.sh: ~/.local/bin/plume and an entry in the app grid

Needs `gtk4-devel` and `gtksourceview5-devel` (Fedora) to build. About 90 MB of memory with a few 10,000-line files
open; the binary is under 1 MB.

## What a file opens as

| file | opens as |
|---|---|
| `NAME.main.EXT` or `NAME.more.EXT` with the other one beside it | the **pair**, side by side: main left, more right |
| a file in a language's folder (`…/de/life/animals.txt`) or named by its language (`phrases/de.txt`), with the same file in other languages, its lines `… = …` | the **dictionary**: concepts across the languages |
| anything else | text |

Every file has line numbers, the colours of its language (GtkSourceView's guess), and undo. A file that another
program changed is read again when the window is focused (if it has no changes here; else the status line says so).
The files open when plume closes open again next time (`~/.config/plume/session.txt`). Files dropped on the window open.

### Main/more pairs

welle's map lists (`data/map/*.main.csv`, `*.more.csv`): comments and the CSV header, then group lines and items —

    <gold>                  a section (level 0)
    [US] United States      a country (level 1)
    [US-AL] Alabama         a state: a code with `-` (level 2)
    Huntsville,...          an item, in the groups above it
    - Madison [Huntsville]  a line that belongs to the item above (moves with it)

**Ctrl+click** an item — or press **Tab** (or Ctrl+M) on its line, or on several selected lines — and it moves to the other
file:

- into the **same group** there — its group lines (country, state) made first if that file has none, among the other
  groups in their order (by name where the files keep them so, else after the ones before it in its own file);
- at its place in the **list's order**, which plume finds from both files: the columns every group is sorted by —
  islands by area then name, rivers by length then name, natural points by level then height, cities by population.
  The status line says which (`moved 1 item to main, by population ↓`). A list of no order found: as far down its
  group as it stood;
- **blank lines** as the files have them (welle: one before a country, none before a state); a group left with no
  items is taken out.
- **`- ` lines** (welle's `- Omdurman [Khartoum]`: right under its city, in the same file): a city moved leaves its
  `- ` lines behind, plain, at their place in the group; a `- ` line moved goes plain, or under its city when that
  file's group has it; and a city arriving takes the group's rows by it (`X [City]`) under it as its `- ` lines.

Ctrl+click a **group line** (or Tab on it) and the whole group moves. **Ctrl+Z** right after a move undoes it in both files
(Ctrl+Shift+Z or Ctrl+Y does it again); once something is typed after it, Ctrl+Z undoes the typing, in its file only, as
always. **Ctrl+plus / Ctrl+minus** take the cursor to the next / previous group line, and the other file follows. Group lines are bold, comments
grey; the headings count items and groups. The moved line lights up a moment where it landed. `other_side` (Ctrl+E)
goes to the other half.

The halves **follow each other**: scroll one, or move its cursor, and the other scrolls to the same group, its group
line level with this one's — or, a group it has not, to where that group would go. After a cursor move it is the
cursor's group (while shown), after the wheel the group of the top line.

### Dictionaries

welle's `data/dictionaries/<lang>/<folder>/<file>.txt` (and `data/phrases/<lang>.txt`): `# section` headings, then
entry lines `… = translation, translation`. A **concept** is what the entries mean: their translation (the first,
else any of them). The **Concepts** page lists the sections (with their concepts and how many a language lacks) and,
for the one chosen, every concept with its entry in each language:

- edit an entry in place — the change goes into that language's file at once;
- **Enter in an empty entry** (`add · … = koza`) adds the line to that language's file, at the end of the section
  (the section made, in its place, if the file has none);
- Enter in an entry made empty deletes its line;
- *search all sections* finds concepts by any of their words; *gaps only* shows the concepts some language lacks;
  the language buttons hide or show languages.

**Text** (`toggle_view`, Ctrl+T) shows the files themselves, a tab per language. Save (Ctrl+S) writes every changed
language file.

## Shortcuts

In `~/.config/plume/keys.txt`, made from [data/keys.txt](data/keys.txt) on the first start: `action = shortcut
[shortcut ...]` in GTK's writing (`<Control>s`, `<Control><Shift>s`, `F3`). The file needs only what it changes;
`edit_keys` (Ctrl+,) opens it, and saving it applies it. `move_click = <Control>` is the key held to move by a click; `move_key = Tab` moves at the cursor (in a pair's
views only: Tab writes nothing there, and still indents elsewhere).

| | |
|---|---|
| new, open, quick_open | Ctrl+N, Ctrl+O, Ctrl+P (a file of the project — its git work tree — by a few letters of its path) |
| save, save_as, save_all, reload | Ctrl+S, Ctrl+Shift+S, Ctrl+Alt+S, Ctrl+Shift+R |
| close, quit | Ctrl+W, Ctrl+Q (asking about unsaved changes) |
| next_file, prev_file, toggle_files | Ctrl+Page Down / Up, F9 (the list on the left) |
| find, find_next, find_prev, replace | Ctrl+F, F3, Shift+F3, Ctrl+H — case, whole word, regular expressions |
| goto_line | Ctrl+L: `:123` in the find bar |
| duplicate_line, delete_line, move_line_up/down, toggle_comment | Ctrl+Shift+D, Ctrl+Shift+K, Alt+Up/Down, Ctrl+/ |
| wrap_lines, zoom_in/out/reset | Alt+Z, Ctrl+Alt+plus/minus, Ctrl+0 |
| next_group, prev_group | Ctrl+plus / minus: in a pair the next / previous group line; in any other file they zoom |
| move_item, other_side, toggle_view | Ctrl+M, Ctrl+E (pairs), Ctrl+T (dictionaries) |
| next_change, prev_change | Alt+Page Down / Up: the next block of lines changed since the last commit |

In a CSV the status line names the column the cursor is in (`population (4/11)`).

## Changes since the last commit

A bar beside the line numbers marks the lines that differ from git's HEAD copy: **green** added, **blue** changed,
a **red notch** where lines were deleted. A file git does not have yet is all green; one outside git, or ignored
(like welle's `temp/`, `local/`), shows nothing. The status line counts them (`since commit: +3 ~2 −1`). It follows
the typing (a quarter second after it stops), and git's copy is read again when the window comes back to the front
(a commit made meanwhile). Only a hash a line of git's copy is kept.

## Code

| | |
|---|---|
| `src/pair.rs` | the main/more model: lines, groups, the order found, moving (no GTK; unit tests, and `cargo test -- --ignored` round-trips welle's own lists) |
| `src/dict.rs` | the dictionary model: sections, concepts, where a new line goes (no GTK; tests) |
| `src/app.rs` | the window, actions, find, saving, the pair page |
| `src/dictview.rs` | the dictionary page |
| `src/file.rs` | a file in a buffer; editor views; line edits that keep the cursor and undo |
| `src/keys.rs`, `data/keys.txt` | the shortcuts file |
| `src/quickopen.rs` | quick open |
| `src/changes.rs` | the lines changed since the last commit: git's copy, a line diff (Myers), the bar (tests) |

Writing a file: a temporary file beside it, then renamed over it (never half a file on disk). A move replaces only
the lines that changed, so the cursor, the view and undo stay as they were.
