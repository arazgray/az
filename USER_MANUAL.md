# az 4.10 — User Manual

`az` is a ridiculously fast, lightweight & sane terminal text editor built in Rust. Batteries included. Open fast, type immediately, stay keyboard-first.

## 1. Install & Run

```sh
./install.sh              # prebuilt v4.10.0 package for your OS
./compile-and-install.sh  # build from source instead (installs ~/.local/bin/az)
az --help
az --version
```

Requirements for source builds: `cargo` (recommended) or `rustc`. No external Rust crates. GitHub releases publish versioned Linux, macOS, and Windows packages.

Remote install (also upgrades an existing install in place):

```sh
curl -fsSL https://raw.githubusercontent.com/arazgray/az/refs/heads/main/install.sh | sh
```

`az` draws the editor first, then checks for updates without blocking input. It reuses the last successful automatic check for up to 24 hours. An available update appears in the status bar; `Alt+U` or `Ctrl+P` → `Check for update` opens the update flow. The installer runs with the terminal restored. Set `AZ_NO_UPDATE_CHECK=1` to skip automatic checks; manual checks still work.

## 2. Opening Things

```sh
az file.php          # open file (parent dir becomes project root)
az project/          # open folder (workspace screen or restored session)
az file.php:20       # open file at line 20
az :20               # open CWD, same as `az .` (line arg ignored for folders)
az newfile.txt       # non-existent path -> new file tab with that path
az --autosave --indent=spaces file.php   # launch flags (persisted to settings.txt)
az -h / --help
az -V / --version
```

Launch flags (all persisted to `settings.txt`, CLI beats the file):
`--autosave` / `--no-autosave` (`--as=1` / `--as=0`), `--indent=tabs|spaces`
(`--tabs` / `--spaces`), `--wrap` / `--no-wrap`, `--rtl` / `--no-rtl`.
Unknown `--flags` are ignored; `--` ends flag parsing (`az -- --weird`).

The empty workspace offers **Open file**, **Recent files**, and **Shortcuts**. Press `Enter` on a file in the focused tree or `Ctrl+O` from anywhere. `Ctrl+P` → **Recent files** works even while editing.

## 3. Screen Layout

```
┌ az  [Open] [Commands] [Shortcuts]                        02:30 PM 30/09/2026 ┐
├──────────────────────────────────────────────────────────────────────────┤
│ ▾ project                  │ tabs 1:main.rs 2:README.md (`*` = modified)          ┤
│ tree (28 cols default) │ gutter Ln │ editor text (horizontal scroll)        │
│                        │           │                                        │
├──────────────────────────────────────────────────────────────────────────┤
└ status chips: path state(modified-only) syntax tree | message | stats    ┘
  └ popups: welcome, shortcuts (Ctrl+K), quick open (Ctrl+O), palette (Ctrl+P) ┘
```

- Titlebar: clickable **Open**, **Commands**, **Shortcuts**, and **Quit**. The clock gives up space before commands do. At 54 columns or fewer the sidebar starts collapsed; click **Tree** or press `Ctrl+T` to open the drawer. Picking a file closes it. The tab bar always keeps the active tab and `+` visible, shortening names as needed. `*` marks modified tabs. Click a tab to switch, middle-click to close, or click `+` for an empty unsaved tab.
- Tree: `▾` open dir, `▸` closed dir. Colors by extension (PHP purple, HTML orange, JS yellow, shell rc files red, etc.). The selected row is a highlight. The blinking caret is only in the editor.
- Gutter: line numbers, min width 4.
- Status: one chip per item — path, state (`modified`, orange, only when the text differs from the last save), syntax (purple), tree (`tree shown/hidden`), `wrap` (green, only when word wrap is on), `rtl` (yellow, only when RTL is on), `autosave:on/off`, and `tabs` / `spaces:4` (indent style) | message (flashes light blue on change, red on a permission error, then one clear frame) | stats (yellow). Click the tree chip to show/hide the sidebar, the autosave chip to toggle it, or the indent chip to switch between Tabs and Spaces. `Col` is the screen column. On a narrow terminal optional chips drop so the message stays. Prompts blink light blue until answered. The root-password prompt blinks red.
- Welcome uses a compact text-only layout below 64 columns or 18 rows so its version, `Ctrl+K` hint, and continue instruction stay visible.
- Word wrap (`Alt+Z`, palette `Toggle word wrap`, editor right-click): soft-folds long lines onto the next screen row instead of scrolling horizontally. Continuation rows show a blank gutter. The horizontal scrollbar hides while wrap is on and `col_offset` stays at 0. `Up/Down` still move by file line. Status shows a `wrap` chip.
- Direction (`Alt+R`, palette `Enable RTL Mode` / `Disable RTL Mode`, editor right-click): switches the editor between LTR and RTL. RTL right-aligns each line (each wrapped segment) inside an RTL isolate (`RLI…PDI`) and mirrors the caret and click mapping so logical start sits on the right. The context menu text is right-aligned too. The tree, gutter, dialogs, and row framing stay LTR. Status shows an `rtl` chip.

## 4. Keyboard — Complete Map

### Global (works in tree + editor)

| Keys | Action |
|------|--------|
| `Ctrl+S` | Save (asks `Filename:` for an unsaved tab) |
| `Ctrl+O` | Quick open file / symbol / `file:line` / `:line` |
| `Ctrl+P` | Command palette |
| `Ctrl+F` | Find bar for this file (highlighted matches and case toggle) |
| `Ctrl+L` | Find next (uses last pattern; also inside the find dialog) |
| `Ctrl+R` | Search & replace dialog |
| `Ctrl+G` | Go to line |
| `Ctrl+T` | Toggle tree focus (shows tree if hidden) |
| `Ctrl+H` | Hide/show tree — **tree focus only**. In editor, `0x08` acts as Backspace for terminals sending `^H` |
| `Ctrl+N` | New empty unsaved tab |
| `Ctrl+D` | Close tab (Save / Discard / Cancel if modified) |
| `Ctrl+Q` | Quit (review modified tabs) |
| `Ctrl+Z` / `Ctrl+Y` / `Ctrl+Shift+Z` | Undo / Redo |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Ctrl+A` | Copy / Cut / Paste / Select all. A confirmed OS copy pastes from the system clipboard; `Copied (OSC52)` pastes the editor text |
| `Ctrl+W` / `Ctrl+Backspace` | Delete current line |
| `Ctrl+K` | Keyboard shortcuts (searchable dialog, `Enter`/`Esc` closes) |
| `Ctrl+Shift+O` | Find in files (separate modal, `%term` = case-sensitive) |
| `Ctrl+Shift+H` | Search & replace dialog for the project (`%term` = case-sensitive) |
| `Alt+1`..`Alt+9` (`Esc` then `1..9`) | Switch a tab in the visible window |
| `Alt+Z` | Toggle word wrap (soft-fold long lines) |
| `Alt+R` | Enable/disable RTL mode (right-aligns editor text) |
| `Alt+A` | Enable/disable autosave |
| `Alt+T` / `Alt+I` | Indent with Tabs / Spaces (4) |
| `Alt+F` | Format selection or file (re-indent) |
| `Alt+S` | Save as |
| `Alt+N` / `Alt+M` | New file / New folder in project |
| `F2` | Rename selected file or folder |
| `Alt+D` | Delete selected file or folder (asks) |
| `Alt+U` | Check for update |
| `Alt+W` | Welcome dialog |
| `Alt+L` | Set syntax menu (palette prefilled with `set `) |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous open tab |
| Click tab | Switch tab (inactive tabs shaded lighter) |
| Middle-click tab | Close tab (asks if modified) |
| Right-click | Context menu: tab (Close, Copy file path), sidebar and editor menus (see Mouse) |
| `Esc` | Clear selection + show Alt hints |

### Editor Only

| Keys | Action |
|------|--------|
| Arrows, Home/End, PgUp/PgDn | Move (Shift = select) |
| `Ctrl+Left/Right` | Word jump (Shift = select) |
| `Ctrl+E` | Go to end of line |
| `Ctrl+Home` / `Alt+Up` | Go to start of file (Shift = select) |
| `Ctrl+End` / `Alt+Down` | Go to end of file (Shift = select) |
| `Backspace` (`0x7F` or `0x08`) / `Del` | Delete backward / forward |
| `Enter` | Newline with auto-indent (`{ [ ( :` adds 4 spaces) |
| `(` `{` `[` | Auto-close an empty pair. On a selection, these and `"` `'` wrap it |
| `>` | Auto-close HTML tag e.g. `<div>` -> `<div></div>` (skips void `<br>`, `<img>`) |
| `Tab` | Accept autocomplete, else insert `\t` (renders 4 spaces) |
| `Up/Down` in autocomplete | Navigate, `Enter/Tab` accept, `Esc` close |

### Tree Only

| Keys | Action |
|------|--------|
| `Up/Down`, `PgUp/PgDn` | Move selection |
| `Enter` or click | Open file / expand-collapse dir |
| `Left` / `Right` | Collapse / Expand dir |
| `F2` | Rename selected file/folder (never root, refuses existing target) |
| Click editor | Move cursor there |
| Wheel over tree/editor | One row: sidebar selection, or the editor viewport (caret stays) |
| `n` / `N` (Shift+N) | New file / New folder in selected dir |
| `r` / `R` | Rename (never root, refuses existing target) |
| `Del` | Delete file/folder (asks, closes affected tabs) |
| `+` / `=` / `-` / `_` | Tree width +2 / -2 (18..44) |

Popups (`Ctrl+O`, `Ctrl+Shift+O`, `Ctrl+P`, `Ctrl+K`, search & replace): `Up/Down` or `Ctrl+P`/`Ctrl+N` navigate a list, `Enter` confirm, `Esc` cancel, `Ctrl+U` clear the line, click a row to activate it, click outside to close. Prompts: Left/Right/Home/End move the cursor, Up/Down walk recent answers (not the root-password prompt).

## 5. Core Workflows

### Tabs
- `Ctrl+N` or `+` on the tab bar opens an empty unsaved tab. `Ctrl+S` asks `Filename:` and writes that path. `Ctrl+D` closes (asks if modified).
- At most nine tabs are drawn, windowed around the current one. `Alt+1-9` switches inside that window. `Ctrl+Tab` / `Ctrl+Shift+Tab` cycle every open tab. The wheel on the tab bar does the same. Modified `*` in the tab bar. The initial Untitled stays hidden until edited when a folder is opened.
- Session auto-saves open file paths + cursor + syntax + expanded dirs per project root. Reopens on next `az project/`.

### Quick Open (`Ctrl+O`)
Type to fuzzy-match files + symbols. Forms:
- `main` -> files
- `run` -> symbols (`file #symbol`)
- `app.php:20` -> file at line
- `:20` -> go to line in current file
- Empty -> first 14 files

The tree, Quick Open, Find in Files, and Replace in Files share project `.gitignore` rules and a built-in generated-directory list. `Ctrl+P` → **Toggle include ignored files** includes those paths for the workspace; `.git` itself is always excluded. Quick Open considers up to 2,500 files, with symbols from programming files under 1 MB.

### Command Palette (`Ctrl+P`)
`Save, Save as, New file/folder, Rename/Delete, Go to line, Go to Start/End of Line, Go to Start/End of File, Welcome, Author, Contact, Support, Check for update, Undo, Redo, Select all, Find in files, Replace in files, Set syntax …, Find/Replace, Toggle sidebar, Focus tree/editor, Toggle word wrap (Alt+Z), Enable/Disable RTL Mode (Alt+R), Enable/Disable autosave, Indent with Tabs / Spaces, Format selection or file, Close tab, Keyboard shortcuts, Quit`. `Author`, `Contact`, and `Support` all open the same dialog: az, made by Araz Gray, `arazgray.com`, and `hi@arazgray.com`. Every row shows its shortcut or access hint in parentheses; the 150+ language rows show their `set <name>` filter instead — `Alt+L` jumps straight there. Type `set php` to force language. `Welcome` opens the welcome dialog again. The same keys are listed in `Ctrl+K`.

### Autosave & Indent (`Ctrl+P`)
**Autosave** saves named dirty tabs after a short typing pause, at most once per second per file. It pauses on disk conflicts, skips files it cannot write, and never asks for a password. Untitled tabs are recovered separately but still need a filename to save.

`az` reads `.editorconfig` for `indent_style` and `indent_size` (1–16 spaces, including `indent_size = tab` with `tab_width`). Closer files and later matching sections win; `root = true` stops the lookup. The indentation chip and palette commands can override the current tab and change the default for files without a project setting. Without config, the default is tabs or four spaces. Existing tab characters still display four cells.

`Format selection or file` re-indents with the configured Tabs/Spaces unit: the selected lines when there is a selection, otherwise the whole file. One undo entry.

### Find
`Ctrl+F` opens a two-row Find bar and highlights matches in the file. The count shows the current position (`3 of 12`). Press `Enter`, `Down`, or `Ctrl+L` for the next match, `Up` for the previous match, and `Esc` to close. Click **Case sensitive** (compact label **Aa**) or focus it with `Tab` to toggle it. `%Foo` is still accepted as a case-sensitive query. `Ctrl+L` repeats the last search from the editor.

### Replace
`Ctrl+R` opens Search & Replace for the current file. `Ctrl+Shift+H` opens the same dialog on the project:
- Path, find, and replace are editable. An empty path, or the path of the current file, means this buffer. A directory searches that folder. Another file rewrites that file.
- The title names the scope, and the count updates as you type (`%Foo` = case-sensitive). **Replace all** applies directly to the current buffer in one undo entry; other files or folders require a **Preview** first.
- The project preview lists files and edit counts. Press `Enter` on a file for before/after snippets, `Space` to toggle inclusion, or select **Apply** to confirm only the selected files. `Esc` cancels without writing. Changes made on disk after preview and open dirty buffers are skipped.
- Project replacement considers up to 3,000 files (individual files over 5 MB are skipped) and applies at most 10,000 edits. Unchanged bytes, including line endings, are preserved.

### Find in Files (palette or `Ctrl+Shift+O`)
Separate modal from Quick Open. Type to live-search file contents across the opened folder:
- Case-insensitive by default, `%Foo` = case-sensitive (same `%` rule as `Ctrl+F`).
- Substring match across ≤3000 files, skips >5MB and binaries (via `read_to_string` failure). Shows `file:line + snippet` (80 results max).
- `Enter` opens the selected match at that line, `Esc` cancels.
- Requires a Kitty-protocol terminal for the direct shortcut (`CSI-u`); otherwise use `Ctrl+P` → `Find in files`. (`Ctrl+Shift+O` is used because most terminals reserve `Ctrl+Shift+F` for their own search.)

### Replace in Files (palette or `Ctrl+Shift+H`)
Same dialog as Replace, explicitly scoped to `.` (the project root) or a sidebar folder via right-click → **Search & Replace here**. Disk changes require the preview and explicit **Apply**. The direct shortcut requires a terminal that sends the modified key; otherwise use `Ctrl+P` → **Replace in files**.

### Go to Line / Start / End
- `Ctrl+G`, `:20` in quick open, or `az file:20` for a numbered line. Clamps to EOF.
- `Home` / `Ctrl+P` → `Go to Start of Line`, `End` or `Ctrl+E` / `Go to End of Line` for line ends.
- `Ctrl+Home` or `Alt+Up` / `Go to Start of File`, `Ctrl+End` or `Alt+Down` / `Go to End of File` for file top/bottom. Hold `Shift` with any of these to select.

### Autocomplete (`Tab`)
Context-aware per language + document words. `Tab`/`Enter` accept, `Esc` close. Sources:
- PHP: `$vars`, `->`/`::` members, keywords/functions/symbols
- HTML: `<tag`, attributes inside tags
- CSS: properties, `prop: value`, `@rules`
- JS: `obj.` members, keywords/builtins/snippets
- Blade: `@directives`
- All other languages: keywords (+types/builtins where relevant) and file symbols (`def`/`class`/`func`/`fn`/…)

### Syntax Modes
Auto by extension (`.blade.php` -> Blade, `.php/.phtml` -> PHP, `.html/.htm` -> HTML, `.css` -> CSS, `.js/.mjs/.cjs/.jsx` -> JS, `.ts/.tsx/.mts/.cts` -> TS, `.xml/.svg` -> XML, `.py` -> Python, `.java` -> Java, `.cs` -> C#, `.cpp/.hpp` -> C++, `.c/.h` -> C, `.go` -> Go, `.kt` -> Kotlin, `.swift` -> Swift, `.rb` (+`Gemfile`) -> Ruby, `.dart` -> Dart, `.scala` -> Scala, `.r` -> R, `.lua` -> Lua, `.pl` -> Perl, `.hs` -> Haskell, `.ex` -> Elixir, `.clj` -> Clojure, `.zig` -> Zig, `.jl` -> Julia, `.m/.mm` -> Objective-C, `.proto` -> Proto, `.graphql/.gql` -> GraphQL, `.tf/.hcl` -> Terraform, `.vue` -> Vue, `.svelte` -> Svelte, `.[sS]/.asm` -> Asm, `.tex/.bib/.cls/.sty` -> TeX, `.erl/.hrl` -> Erlang, `.sol` -> Solidity, `.ps1/.psm1/.psd1` -> PowerShell, plus Markdown/JSON/TOML/YAML/Bash/Dotenv/INI/Log/Rust/Nginx/Apache/Dockerfile/systemd/SQL, `Makefile`/`*.mk` -> Makefile, `CMakeLists.txt`/`*.cmake` -> CMake, else Plain; the 98 micro-parity modes (Ada, Awk, Batch, Caddyfile, Crystal, D, Erlang-family extras, Fish, Fortran, GraphQL-adjacent configs, Nix, Pascal, PowerShell-adjacent scripts, Terraform-adjacent IaC, V, VHDL, Vimscript, and the rest — full list in README) detect by their own extensions and stay selectable via `Set syntax …`, else Plain). Bash also matches `.bashrc`, `.bash_profile`, `.zshrc`, `.profile`, and the other shell startup names, and a `#!/bin/bash` or `#!/usr/bin/env sh` first line when the filename itself is plain (that is why `~/.bashrc` highlights). A `.py` file keeps Python even if the shebang says bash. Override via palette `Set syntax …` or `Set syntax Auto` to revert. Status shows `PHP manual` when forced. A manual mode wins over the filename and the shebang. Plain (`.txt` and any other unrecognized file) colors `()` blue, `[]` yellow, `{}` magenta, and digits plus the rest of the ASCII punctuation orange, and paints alternate rows in `#1a1b26` and `#1f2335`. Other languages keep a single background.

### Tree File Ops
Select dir or file, then `n/N/r/Del` or palette equivalents. Create auto-makes parent dirs. Rename updates open tabs (including children if dir renamed). Delete removes tabs pointing inside.

### Mouse
Requires a terminal with SGR mouse reporting (`1000`/`1002`/`1006`; most modern terminals, works over SSH).
- Titlebar + tab bar: click a tab to switch (inactive tabs render lighter). Middle-click a tab to close it (asks if modified).
- Status bar: click `tree shown/hidden` to toggle the sidebar, `autosave:on/off` to toggle autosave, or `tabs` / `spaces:4` to switch the indent mode.
- Sidebar: click a folder to expand/collapse, click a file to open it. A second click on the same row within 500ms is treated as the same activation; rename with `F2` or the right-click menu. The open file's row is highlighted.
- Editor: click to move the cursor there (gutter click goes to line start; tab/wide chars map correctly). Drag with the button held to select text (selection follows the cursor). Double-click selects the word under the caret, triple-click selects the whole line. Clicking focuses the editor.
- Wheel: one row per notch. Repeated identical tree reports within 40ms count as one, avoiding Konsole's tripled wheel reports. The sidebar (including its root row beside the tabs) moves its selection. The editor pans, and the caret and selection stay. The tab area to the right of the tree cycles tabs. A horizontal scrollbar row moves that pane by four columns. A vertical bar, drawn only when that pane is taller than the viewport, pans on click or drag and leaves the caret where it is. A right-click on the bar does not open a menu. Picker dialogs move their selection by one, and a click outside the box closes them. Mouse bursts are processed before one redraw; duplicate tree-wheel reports are coalesced. Scroll never steals focus; clicks set it. Terminals without SGR mouse fall back to legacy X10 reports.
- Autocomplete: click an item to accept it. A click outside the list closes it and still lands on the editor or the sidebar.
- Right-click opens a context menu (`Up/Down` or `Ctrl+P`/`Ctrl+N`, `Enter` confirm, `Esc` or click-away cancels, `1-9` quick-pick):
  - Tab: `Close tab`, `Copy file path`.
  - Sidebar: `Open`, `Copy file path`, `Rename`, `Delete`, `Search here`, `Search & Replace here` (each opens its dialog; searches scope to that folder).
  - Editor: `Cut`, `Copy`, `Paste`, `Select All`, `Find in File`, `Replace in File`, `Find in Files`, `Replace in Files`, `Go to Line`, `Toggle word wrap`, `Enable/Disable RTL Mode` (right-click keeps an active selection so Copy/Cut work on it).

## 6. Recovery & Sessions

State dir: `$XDG_STATE_HOME/az-rust` or `~/.local/state/az-rust`.

- `session-<hash>.txt`: per-project open tabs, cursor, `tab_index`, expanded dirs. Restored only when starting from empty Untitled (folder open).
- `recovery/<buffer-id>.rec`: one snapshot per unsaved buffer, even for multiple Untitled tabs. The latest edits flush after a short idle; saving or discarding removes the snapshot.
- On launch, choose **Recover**, **Later (keep snapshot)**, or **Discard snapshot**. Recovery never silently overwrites a changed disk file.

**File Changed on Disk:** Clean files reload while preserving the cursor where possible. A dirty file keeps your edits and pauses autosave; press `Ctrl+S` to compare, save a copy, reload and discard, or explicitly overwrite. Normal saves use an atomic rename, preserve permissions, and write through symlinks to their targets without replacing the link. Binary or invalid UTF-8 files open read-only.

If a manual Unix save fails with permission denied, `az` can ask for the root password. The password is sent to `sudo` on stdin, never on the command line. `Esc` cancels.

## 7. Copy/Paste

- System copy cascade: `wl-copy` (Wayland) → `xclip`/`xsel` (X11) → `pbcopy` (macOS) → Wayland `ext-data-control` (no extra tool; a helper process holds the selection until the next copy), then best-effort OSC52 `\x1b]52;c;BASE64\a`. Over SSH, OSC52 goes first (only path to the local clipboard). Status shows `Copied` when a tool or the compositor confirmed, `Copied (OSC52)` when only the terminal sequence was sent.
- Copy or cut with no selection takes the current line, including its newline, except on the last line (there is no extra newline to take).
- `Ctrl+V` prefers the system clipboard after a copy that a tool or the compositor confirmed. After `Copied (OSC52)` it pastes the editor text, so an older system clipboard does not replace the copy you just made. If the editor clipboard is empty, it tries the system clipboard.
- Bracketed paste (`\x1b[200~ … \x1b[201~`) and a raw burst of text insert in one step (up to 5MB), so a long paste is one undo entry. A single typed Enter is still a newline with auto-indent.

## 8. Troubleshooting

| Symptom | Fix |
|---------|-----|
| Backspace toggles tree | Your terminal sends `^H (0x08)`. In editor it now acts as Backspace; use tree focus for `Ctrl+H`. If still wrong, use `Del` or remap terminal Backspace to `0x7F`. |
| Colors look wrong | Needs truecolor (`38;2`/`48;2`). Use modern terminal (Kitty, WezTerm, Alacritty, recent GNOME). `TERM=xterm-256color` minimum. |
| `Alt+1-9` doesn't switch | Terminal sends `Esc+num`. Press `Esc` alone to see hints, then `Esc 1`. Or enable Alt-as-Esc in terminal settings. |
| Quick open slow / missing files | Large `target/` ignored by default, but 600-file symbol scan can still stall on huge repos. Open subfolder as root to narrow scope. |
| Clock frozen | Topbar clock caches per minute + per render; minute change triggers re-render. Normal. |
| Recovery prompts again | **Later** keeps the snapshot. Choose **Discard snapshot** only if you no longer need it. |
| `az file:20` opens file named `file:20` | Fixed in 2.0.1+: colon splits line. Quote paths with spaces. |
| Narrow terminal | At 54 columns or fewer, use the **Tree** button or `Ctrl+T` to show/hide the sidebar. |
| Copy says `Copied` but outside paste is empty | Plain `Copied` means a clipboard tool or the Wayland compositor accepted the text. `Copied (OSC52)` means only the terminal sequence was sent (common miss in Guake/VTE). On Wayland, `az` speaks `ext-data-control` itself when `wl-copy` is not installed. In tmux set `set -g set-clipboard on`. |
| `sudo az` says command not found | `sudo` does not search `~/.local/bin`. Re-run `./build.sh` and approve the prompt so it can install `/usr/local/bin/az`. |
| Save says permission denied | The status line blinks red and asks for the root password, then saves with `sudo`. `Esc` cancels. |
| Mouse clicks/scroll do nothing | Terminal doesn't forward SGR mouse (`1000`/`1002`/`1006`). Try Kitty, WezTerm, Alacritty, or recent GNOME Terminal. Legacy X10 (`ESC[M`) is handled as fallback. Keyboard works everywhere. |
| Wheel does nothing | Needs content to move (short files / few tree rows won't visibly scroll). The editor pans; the caret stays. Pickers scroll their selection. |

## 9. Known Limitations (by design)

- Word wrap is soft-fold by visual width (no word-boundary or regex-aware folding). `Up/Down` move by file line, not display row. No split panes.
- RTL is a right-aligned RTL isolate with a mirrored caret/click map (v1). The tree, gutter, and dialogs stay LTR. Shaping relies on the terminal bidi algorithm.
- No regex search, no multi-cursor.
- Mouse: click + drag-select + wheel supported in tree/editor; requires a terminal with SGR mouse reporting (`1000`/`1002`/`1006`).
- Undo `revision` stays monotonic so redo keeps working. `modified` clears when the buffer matches the last save, including an undo back to that text.
- In-file Find and replace use a 10,000-match cap. Find in Files shows 80 results. Quick Open shows 14. Project scans advance in chunks while the dialog is open.
- The read-only preview of binary and non-UTF-8 files is lossy; it is not a hex editor or an encoding converter.

## 10. Tips

- `az .` + `Ctrl+O` is fastest project navigation.
- `Ctrl+P` then `set js` forces JS highlighting in mixed files.
- `+`/`-` in tree to fit long filenames.
- `Tab` in PHP after `$` lists all `$vars` in file (up to 20k lines scanned).
- `Ctrl+L` repeatedly to hop through matches; watch `(wrapped)`.
