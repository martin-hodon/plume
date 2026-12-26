# plume

A small text editor for GNOME (Rust, GTK 4, GtkSourceView 5), made for welle's data files: line numbers, the open
files listed on the left, shortcuts in a plain text file, **main/more list pairs** side by side with items moved
between them by a click, and **dictionaries** shown as concepts across their languages.

    cargo run --release -- FILE...      # or ./install.sh: ~/.local/bin/plume and an entry in the app grid

Its icon is a feather (`data/io.github.plume.Editor.svg`, drawn by `data/icon.py`): install.sh puts it into
`~/.local/share/icons/hicolor/scalable/apps/`, the menu entry names it, and the window takes it as its icon.

Needs `gtk4-devel` and `gtksourceview5-devel` (Fedora) to build. About 90 MB of memory with a few 10,000-line files
open; the binary is under 1 MB.

## What a file opens as

| file | opens as |
|---|---|
| a file in a language's folder (`…/de/life/animals.txt`, or a half of it: `animals.main.txt`, `animals.more.txt`) or named by its language (`phrases/de.txt`), with the same topic in other languages, its lines `… = …` | the **dictionary**: concepts across the languages, a row each (not a file under a `rules` folder: a grammar, opened as a text; not `_staging/`) |
| `NAME.main.EXT` or `NAME.more.EXT` with the other one beside it | the **pair**, side by side: main left, more right |
| anything else | text |

Every file has line numbers, the colours of its language (GtkSourceView's guess), and undo. A file that another
program changed is read again when the window is focused (if it has no changes here; else the status line says so).
The files open when plume closes open again next time (`~/.config/plume/session.txt`). Files dropped on the window open.
In the sidebar's *Folder* a main/more pair is one row (`animals.txt ⇄`), opened as the pair.

### Main/more pairs

welle's map lists (`data/map/*.main.csv`, `*.more.csv`): comments and the CSV header, then group lines and items —

    <gold>                  a section (level 0)
    [US] United States      a country (level 1)
    [US-AL] Alabama         a state: a code with `-` (level 2)
    Huntsville,...          an item, in the groups above it
    - Madison [Huntsville]  a line that belongs to the item above (stays, plain, when that moves)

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

### Dictionary pairs

A dictionary's topic in two halves (welle's `data/dictionaries/<lang>/<folder>/<file>.main.txt` + `.more.txt`, read
as one by its `code/tools/deutsch/pairs.py`) is a pair too — in the dictionary's **Text** tabs (below), or opened as a
pair where it has no other languages. Its groups are the `# section` lines (every `#` line, as pairs.py reads them),
its item an **entry** `FREQ POS WORD … = …`, which moves **alone**: the `- ` lines under a root stay behind where they
are, plain (their `- ` gone); a `- ` line moved goes plain. Only a selection of a root with `- ` lines under it keeps
those together, and a whole section its families. An entry goes into the same section of the other file — made if missing, among the
sections in both files' order (by the concept index where only one file has them) — at its place **by FREQ**: after the last family there of FREQ ≤ its own (at the
section's top if there is none); one blank line between sections, an emptied section taken out. Ctrl+click a section
heading and the whole section moves. Ctrl+Z undoes a move in both files, the halves follow each other by section, as
in any pair. The status line: `moved de `3 AN zahm …` to main, by FREQ`.

### Dictionaries

welle's `data/dictionaries/<lang>/<folder>/<file>.txt` (and `data/phrases/<lang>.txt`): `# section` headings, then
entry lines `… = translation, translation`. A topic split into **halves** (`<file>.main.txt` + `<file>.more.txt`) is
read as the one text welle's pairs.py makes of them — main's entries first in each section, then more's, the sections
in both halves' order (one only a half has: by the concept index, `data/dictionaries/concepts/<folder>/<file>.txt`,
else main's first) — wherever plume takes the topic as one: its sections, its concepts, search, gaps. Each entry
stays in its own half: an edit goes into the file it is in.

A **concept** is what the entries mean: their translation (the first, else any of them). The **Concepts** page lists
the sections — `main · more · gaps` counts — and shows the one chosen as **rows**, a concept a row:
`concept | primary language's entry | the other languages' …`, the languages the buttons show:

- the rows in two lists, **main** above and **more** below, split by the **primary language** (the *primary* menu, or
  click a language's header; the file opened makes the first one; the session remembers it): a concept is in main
  when the primary language's entry for it is in its main file, in more when it is in its more file **or the
  primary has no entry for it**;
- the primary's entries in the normal colour, the other languages' dimmer and in italics (light and dark theme);
- **Ctrl+click a row**, or **Tab** in it (move_key; Ctrl+M or the Move button on the row the focus is in), and the
  primary language's **entry** moves to its other file — that language's files only, and that entry only (the pair's
  rules above — the row moves to the other list, lit a moment); a concept the primary lacks: the status line says so, nothing moves.
  **Ctrl+Z** undoes the move in both files (Ctrl+Shift+Z redoes it);
- edit an entry in place — the change goes into its file at once;
- **Enter in an empty entry** (`add · … = koza`) adds the line to that language's **more** file (a topic in one
  file: that file), at the end of the section (the section made, in the sections' order, if the file has none);
- Enter in an entry made empty deletes its line (a half's section left with no entry: its heading too);
- *search all sections* finds concepts by any of their words; *gaps only* shows the concepts some language lacks —
  both over the two halves.

**Text** (`toggle_view`, Ctrl+T) shows the files themselves, a tab per language: a language in halves as its **pair**,
main beside more, with everything a pair does (moving entries, Ctrl+Z in both, following, Ctrl+plus/minus,
`other_side`). Concepts or Text is one choice for every dictionary, and the session remembers it. Save (Ctrl+S) writes every changed file, each half on its own.

### The selected word, everywhere

Select a word — or anything within one line, no space at its ends, two characters or more — and its other places in
the whole text light up with a faint blue background: in a pair (and a dictionary's Text tab) in both halves.
Case-sensitive; 150 ms after the selection settles; the first 5,000 places of a file. Nothing else changes: the
cursor, the selection, the scrolling, the find bar's own matches (drawn over it) and undo stay as they are. Another
selection lights its own; no selection, nothing lit.

## Shortcuts

In `~/.config/plume/keys.txt`, made from [data/keys.txt](data/keys.txt) on the first start: `action = shortcut
[shortcut ...]` in GTK's writing (`<Control>s`, `<Control><Shift>s`, `F3`). The file needs only what it changes;
`edit_keys` (Ctrl+,) opens it, and saving it applies it. `move_click = <Control>` is the key held to move by a click; `move_key = Tab` moves at the cursor (in a pair's
views and a dictionary's rows only: Tab writes nothing there, and still indents elsewhere).

| | |
|---|---|
| new, open, quick_open | Ctrl+N, Ctrl+O, Ctrl+P (a file of the project — its git work tree — by a few letters of its path) |
| save, save_as, save_all, reload | Ctrl+S, Ctrl+Shift+S, Ctrl+Alt+S, Ctrl+Shift+R |
| close, quit | Ctrl+W, Ctrl+Q (asking about unsaved changes) |
| next_file, prev_file, toggle_files | Ctrl+Page Down / Up, F9 (the list on the left) |
| find, find_next, find_prev, replace | Ctrl+F, F3, Shift+F3, Ctrl+H — case, whole word, regular expressions. Ctrl+F keeps the last text (all of it selected: typing replaces it), or takes the selection; F3 with the bar closed finds the last text again. In a **pair** find runs through both halves as one text — main, then more, then round to main — the match selected and shown in the half that has it (`2 of 5 · in more`); Replace All replaces in both |
| (loosely) | find, *search all sections* and quick open ignore **diacritics** and the separators **`\|`** and **`_`**, in the text and in what is typed: `verarg` finds `ver\|ärgern`. Exactly: with *regular expressions* on, and while the replace row is shown (Ctrl+H) |
| goto_line | Ctrl+L: `:123` in the find bar |
| duplicate_line, delete_line, move_line_up/down, toggle_comment | Ctrl+Shift+D, Ctrl+Shift+K, Alt+Up/Down, Ctrl+/ |
| wrap_lines, zoom_in/out/reset | Alt+Z, Ctrl+Alt+plus/minus, Ctrl+0 |
| next_group, prev_group | Ctrl+plus / minus: in a pair the next / previous group line; in any other file they zoom |
| sort_group | Alt+S: the rows of the group the cursor is in (the innermost; the whole list without groups -- in a text such as a grammar's rules, the block of rows round the cursor, between blank lines and comments), or, with several lines selected, the selected lines in alphabetical order by name -- an item's `- ` lines go with it; inner groups, blank lines, comments and `{...}` lines stay put; Ctrl+Z undoes it |
| move_item, other_side, toggle_view | Ctrl+M (a pair's lines; a dictionary's row), Ctrl+E (pairs, a dictionary's Text tab: the other half), Ctrl+T (dictionaries) |
| next_change, prev_change | Alt+Page Down / Up: the next block of lines changed since the last commit |

In a CSV the status line names the column the cursor is in (`population (4/11)`).

## Words and sentences

What a **double-click** selects (a word), a **triple-click** (a sentence), and what **Ctrl+Left/Right** (Shift:
selecting) move over and **Ctrl+Backspace/Delete** delete, by file: [data/words.txt](data/words.txt) under the user's
`~/.config/plume/words.txt` (made on the first start; `edit_words` in the menu opens it, saving it applies it). A line
`GLOB word = DEF` or `GLOB sentence = DEF`, DEF `default` (GTK's own), `line`, `cell SEP` (the cells between SEPs,
`\t` a tab; a cell that starts with `"` runs to its closing quote, its commas in it) or `regex PATTERN` (each match in
a line). The first line whose glob fits the file's name (its path, if the glob has a `/`) wins. By default a CSV's
word is a **cell** — `Huntsville`, `"Washington, D.C."`, the whole of it between the commas — and its sentence the
row; other files keep GTK's words.

## Changes since the last commit

A bar beside the line numbers marks the lines that differ from git's HEAD copy: **green** added, **blue** changed,
a **red notch** where lines were deleted. A file git does not have yet is all green; one outside git, or ignored
(like welle's `temp/`, `local/`), shows nothing. The status line counts them (`since commit: +3 ~2 −1`). It follows
the typing (a quarter second after it stops), and git's copy is read again when the window comes back to the front
(a commit made meanwhile). Only a hash a line of git's copy is kept.

## Code

| | |
|---|---|
| `src/pair.rs` | the main/more model: lines, groups, the order found, moving; `Format::Dict` for a dictionary's halves (sections, families, FREQ) (no GTK; unit tests, and `cargo test -- --ignored` round-trips welle's own lists and dictionary halves) |
| `src/dict.rs` | the dictionary model: a topic across languages (its halves), the halves read as one (`merge`, as pairs.py; `--ignored` compares with `pairs.py cat`), sections, concepts, where a new line goes (no GTK; tests) |
| `src/fold.rs` | searching loosely: no diacritics, through `\|` and `_` |
| `src/app.rs` | the window, actions, find, saving, the pairs of a document (a pair; a dictionary's per language): moving, joint undo, following |
| `src/dictview.rs` | the dictionary page: sections, the rows split main/more by the primary language, the Text tabs |
| `src/file.rs` | a file in a buffer; editor views; line edits that keep the cursor and undo; the selected word's other places lit (`Same`) |
| `src/keys.rs`, `data/keys.txt` | the shortcuts file |
| `src/words.rs`, `data/words.txt` | what a word and a sentence are, by file: cells, regex (tests); file.rs wires them into the views |
| `src/quickopen.rs` | quick open |
| `src/changes.rs` | the lines changed since the last commit: git's copy, a line diff (Myers), the bar (tests) |

Writing a file: a temporary file beside it, then renamed over it (never half a file on disk). A move replaces only
the lines that changed, so the cursor, the view and undo stay as they were.
