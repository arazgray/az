use std::cmp::{max, min};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::fs::File;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(unix)]
use std::os::unix::io::AsRawFd;
#[cfg(unix)]
use std::os::raw::{c_int, c_ulong, c_ushort};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod disk;
mod plugins;
mod terminal_guard;
mod workspace;
#[cfg(target_os = "linux")]
mod wayland_clip;
/// The built-in Wayland transport uses Linux socket layouts and constants.
/// Other platforms still use their clipboard tools or OSC52.
#[cfg(not(target_os = "linux"))]
mod wayland_clip {
    pub(crate) fn copy(_: &str) -> bool { false }
    pub(crate) fn paste() -> Option<String> { None }
    pub(crate) fn hold_and_serve() -> ! { std::process::exit(1) }
}

const BG: &str = "#1a1b26";
const BG_DARK: &str = "#16161e";
const BG_FLOAT: &str = "#1f2335";
const BG_HIGHLIGHT: &str = "#292e42";
const BG_TAB: &str = "#3a405c";
const FG: &str = "#c0caf5";
const FG_DARK: &str = "#a9b1d6";
const GUTTER: &str = "#3b4261";
const COMMENT: &str = "#565f89";
const BLUE: &str = "#7aa2f7";
const CYAN: &str = "#7dcfff";
const GREEN: &str = "#9ece6a";
const GREEN2: &str = "#73daca";
const MAGENTA: &str = "#bb9af7";
const PURPLE: &str = "#9d7cd8";
const ORANGE: &str = "#ff9e64";
const YELLOW: &str = "#e0af68";
const RED: &str = "#f7768e";
const ACCENT: &str = BLUE;
const QUIT_LABEL: &str = " Quit ";
// Keep the tree on the left when a row has no filename. An RTL line would
// otherwise be the first strong character and the terminal would mirror the
// whole row into the sidebar. Isolates stop the gutter digits from joining
// that run. All four are zero-width.
const BIDI_LRM: &str = "\u{200E}";
const BIDI_LRI: &str = "\u{2066}";
const BIDI_RLI: &str = "\u{2067}";
const BIDI_FSI: &str = "\u{2068}";
const BIDI_PDI: &str = "\u{2069}";
const HISTORY_LIMIT: usize = 400;
const QUICK_OPEN_LIMIT: usize = 2500;
const PROJECT_SEARCH_LIMIT: usize = 80;
const REPLACE_MATCH_LIMIT: usize = 10_000;
const HUGE_SCAN_LIMIT: usize = 20_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveCheck { Written, Unchanged, Conflict }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SyntaxMode {
    Php,
    Blade,
    Html,
    Css,
    JavaScript,
    TypeScript,
    Xml,
    Markdown,
    Json,
    Toml,
    Yaml,
    Bash,
    Dotenv,
    Ini,
    Log,
    Rust,
    Nginx,
    Apache,
    Dockerfile,
    Systemd,
    Sql,
    Python,
    Java,
    Csharp,
    Cpp,
    C,
    Go,
    Kotlin,
    Swift,
    Ruby,
    Dart,
    Scala,
    R,
    Lua,
    Perl,
    Haskell,
    Elixir,
    Clojure,
    Zig,
    Julia,
    Objc,
    Makefile,
    Cmake,
    Powershell,
    Proto,
    Graphql,
    Terraform,
    Vue,
    Svelte,
    Asm,
    Tex,
    Erlang,
    Solidity,
    Ada,
    Arduino,
    Asciidoc,
    Ats,
    Awk,
    B,
    Bat,
    Caddyfile,
    Cake,
    Coffeescript,
    Conky,
    Crontab,
    Crystal,
    Cuda,
    Cython,
    D,
    Dot,
    Ebuild,
    Elm,
    Erb,
    Etcportage,
    Fish,
    Forth,
    Fortran,
    Freebsd,
    Fsharp,
    Gdscript,
    Gemini,
    Gitcommit,
    Gitconfig,
    Gitrebase,
    Gleam,
    Glsl,
    Gnuplot,
    Godoc,
    Golo,
    Gomod,
    Groff,
    Groovy,
    Haml,
    Hare,
    Hc,
    Inputrc,
    Jinja2,
    Jsonnet,
    Justfile,
    Keymap,
    Kickstart,
    Kvlang,
    Ledger,
    Lfe,
    Lilypond,
    Lisp,
    Mail,
    Man,
    Mc,
    Meson,
    Micro,
    Mpd,
    Msbuild,
    Nanorc,
    Nftables,
    Nim,
    Nix,
    Nu,
    Ocaml,
    Octave,
    Odin,
    Pascal,
    Patch,
    Peg,
    Pkgconfig,
    Po,
    Pony,
    Pov,
    Privoxy,
    Prql,
    Puppet,
    Raku,
    Renpy,
    Rest,
    Rpmspec,
    Sage,
    Salt,
    Scad,
    Sed,
    Smalltalk,
    Stata,
    Tcl,
    Twig,
    V,
    Vala,
    Verilog,
    Vhdl,
    Vi,
    Xresources,
    Yum,
    Zscript,
    Plain,
}

impl SyntaxMode {
    fn label(self) -> &'static str { plugins::mode_label(self) }
    fn from_word(word: &str) -> Option<Self> { plugins::from_word(word) }
    fn from_path(path: Option<&Path>) -> Self { plugins::from_path(path) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pos {
    line: usize,
    col: usize,
}

#[derive(Clone)]
enum TextOp {
    Insert { pos: Pos, text: String },
    Delete { pos: Pos, text: String },
}

#[derive(Clone)]
struct HistoryEntry {
    ops: Vec<TextOp>,
    before: Pos,
    after: Pos,
}

struct Tab {
    id: String,
    disk: Option<disk::Version>,
    disk_unknown: bool,
    conflict: bool,
    read_only: bool,
    last_edit: Option<Instant>,
    last_recovery: Option<Instant>,
    recovery_revision: Option<u64>,
    project_indent: workspace::Indentation,
    indent_override: Option<bool>,
    path: Option<PathBuf>,
    name: String,
    lines: Vec<String>,
    cursor: Pos,
    row_offset: usize,
    col_offset: usize,
    modified: bool,
    revision: u64,
    saved_revision: u64,
    /// Hash of `lines` at the last successful save. `modified` compares this,
    /// so undo back to the saved text clears the dirty flag. `revision` stays
    /// monotonic (decrementing it would break redo).
    saved_hash: u64,
    syntax_mode: Option<SyntaxMode>,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    large_file: bool,
    /// File on disk used CRLF. The buffer is LF; save writes CRLF back.
    crlf: bool,
}

struct ReplaceFile {
    path: PathBuf,
    version: disk::Version,
    ranges: Vec<std::ops::Range<usize>>,
    snippets: Vec<String>,
    selected: bool,
}

#[derive(Default)]
struct ReplacePlan {
    files: Vec<ReplaceFile>,
    dirty: usize,
    unsupported: usize,
    errors: usize,
    capped: bool,
}

impl ReplacePlan {
    fn skip_summary(&self) -> String {
        let mut out = String::new();
        if self.capped { out.push_str(" · Limit reached"); }
        if self.dirty > 0 { out.push_str(&format!(" · {} unsaved", self.dirty)); }
        if self.unsupported > 0 { out.push_str(&format!(" · {} large/binary", self.unsupported)); }
        if self.errors > 0 { out.push_str(&format!(" · {} unreadable", self.errors)); }
        out
    }
}

impl Tab {
    fn empty() -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let id = format!("{}-{time}-{}", std::process::id(), NEXT_ID.fetch_add(1, Ordering::Relaxed));
        let lines = vec![String::new()];
        let saved_hash = buffer_hash(&lines);
        Self {
            id,
            disk: None,
            disk_unknown: false,
            conflict: false,
            read_only: false,
            last_edit: None,
            last_recovery: None,
            recovery_revision: None,
            project_indent: workspace::Indentation::default(),
            indent_override: None,
            path: None,
            name: "Untitled".to_string(),
            lines,
            cursor: Pos { line: 0, col: 0 },
            row_offset: 0,
            col_offset: 0,
            modified: false,
            revision: 0,
            saved_revision: 0,
            saved_hash,
            syntax_mode: None,
            undo: Vec::new(),
            redo: Vec::new(),
            large_file: false,
            crlf: false,
        }
    }

    fn from_path(path: PathBuf) -> io::Result<Self> {
        let (disk, bytes) = disk::read(&path)?;
        if disk.is_none() { return Err(io::ErrorKind::NotFound.into()); }
        let mut tab = Self::empty();
        tab.load_bytes(disk, &bytes);
        tab.name = path.file_name().and_then(OsStr::to_str).unwrap_or("Untitled").to_string();
        tab.set_path(path);
        Ok(tab)
    }

    fn set_path(&mut self, path: PathBuf) {
        self.project_indent = workspace::indentation(&path);
        self.path = Some(path);
    }

    fn load_bytes(&mut self, disk: Option<disk::Version>, bytes: &[u8]) {
        let large_file = bytes.len() >= 2 * 1024 * 1024;
        let crlf = bytes.windows(2).any(|w| w == b"\r\n");
        let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n").replace('\r', "\n");
        self.lines = text.split('\n').map(str::to_string).collect();
        self.cursor.line = self.cursor.line.min(self.lines.len() - 1);
        self.cursor.col = clamp_char_boundary(&self.lines[self.cursor.line], self.cursor.col);
        self.row_offset = self.row_offset.min(self.lines.len() - 1);
        self.saved_hash = buffer_hash(&self.lines);
        self.saved_revision = self.revision;
        self.modified = false;
        self.undo.clear();
        self.redo.clear();
        self.disk = disk;
        self.disk_unknown = false;
        self.read_only = !disk::is_text(bytes);
        self.conflict = false;
        self.last_edit = None;
        self.last_recovery = None;
        self.recovery_revision = None;
        self.large_file = large_file;
        self.crlf = crlf;
    }

    fn syntax(&self) -> SyntaxMode {
        if let Some(mode) = self.syntax_mode {
            return mode;
        }
        let named = SyntaxMode::from_path(self.path.as_deref());
        if named != SyntaxMode::Plain {
            return named;
        }
        self.lines
            .first()
            .and_then(|line| plugins::syntax_from_shebang(line))
            .unwrap_or(SyntaxMode::Plain)
    }

    fn text(&self) -> String {
        let sep = if self.crlf { "\r\n" } else { "\n" };
        self.lines.join(sep)
    }
}

#[derive(Clone)]
struct TreeRow {
    path: PathBuf,
    is_dir: bool,
    depth: usize,
    name: String,
}

#[derive(Clone)]
struct PickerItem {
    label: String,
    detail: String,
    path: Option<PathBuf>,
    line: Option<usize>,
    action: Option<String>,
}

struct TitlebarLayout {
    prefix_width: usize,
    clock: String,
    quit_start: usize,
    buttons: Vec<(&'static str, &'static str, usize, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StatusClickAction {
    ToggleAutosave,
    ToggleIndent,
    ToggleTree,
}

#[derive(Clone, Copy)]
struct TreeWheelStamp {
    at: Instant,
    scroll_up: bool,
    x: usize,
    y: usize,
}

#[derive(Clone)]
pub(crate) struct CompletionItem {
    pub(crate) label: String,
    pub(crate) insert: String,
    pub(crate) detail: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Editor,
    Tree,
}

struct Editor {
    root: PathBuf,
    tabs: Vec<Tab>,
    tab_index: usize,
    running: bool,
    original_stty: String,
    terminal_active: bool,
    terminal_watchdog: Option<terminal_guard::Watchdog>,
    message: String,
    clipboard: String,
    last_find: String,
    focus: Focus,
    expanded: HashSet<PathBuf>,
    tree_rows: Vec<TreeRow>,
    tree_index: usize,
    tree_scroll: usize,
    needs_tree_refresh: bool,
    rows: usize,
    cols: usize,
    tree_width: usize,
    base_tree_width: usize,
    sidebar_hidden: bool,
    content_height: usize,
    status_line: usize,
    autosave_hitbox: Option<(usize, usize)>,
    indent_hitbox: Option<(usize, usize)>,
    tree_hitbox: Option<(usize, usize)>,
    selection_anchor: Option<Pos>,
    hide_initial_untitled: bool,
    alt_tab_hints_until: Option<Instant>,
    autocomplete_visible: bool,
    autocomplete_items: Vec<CompletionItem>,
    autocomplete_index: usize,
    autocomplete_line: usize,
    autocomplete_start_col: usize,
    autocomplete_prefix: String,
    last_disk_poll: Option<Instant>,
    cached_clock_minute: u64,
    cached_clock_text: String,
    last_tree_click_time: Option<Instant>,
    last_tree_click_path: Option<PathBuf>,
    last_tree_wheel: Option<TreeWheelStamp>,
    mouse_drag_start: Option<(usize, Pos)>,
    last_editor_click: Option<(Instant, Pos, u8)>,
    last_rendered_message: String,
    message_is_error: bool,
    rendered_message_is_error: bool,
    status_flash_until: Option<Instant>,
    pending_input: VecDeque<u8>,
    update_check: Option<(Child, bool)>,
    update_available: Option<String>,
    /// Last copy was confirmed by a clipboard tool or the compositor.
    /// An OSC52-only copy leaves this false so paste keeps the editor text.
    clipboard_verified: bool,
    /// When false, wheel and scrollbar movement keep the caret where it is
    /// and `ensure_editor_visible` does not pull the viewport back.
    follow_cursor: bool,
    /// Sidebar horizontal offset, in terminal columns.
    tree_h_offset: usize,
    show_hscroll: bool,
    editor_max_visual: usize,
    tree_max_visual: usize,
    line_width_cache: Option<(usize, u64, usize)>,
    prompt_history: Vec<String>,
    /// `Some(true)` drags the editor bar, `Some(false)` the sidebar bar.
    hscroll_drag: Option<bool>,
    /// `Some(true)` drags the editor vertical bar, `Some(false)` the sidebar bar.
    vscroll_drag: Option<bool>,
    show_editor_vscroll: bool,
    show_tree_vscroll: bool,
    /// When false, a sidebar scrollbar pan keeps `tree_scroll` and
    /// `ensure_tree_visible` does not pull the list back to the selection.
    follow_tree: bool,
    /// Soft word wrap: long lines fold onto the next screen row instead of
    /// scrolling horizontally. `col_offset` is forced to 0 while on.
    word_wrap: bool,
    /// Right-to-left editor direction. Text is right-aligned inside an RTL
    /// isolate (`RLI...PDI`) and the caret/click mapping is mirrored.
    rtl: bool,
    /// Autosave: when true, open files with a path save to disk automatically
    /// after edits (throttled) instead of only on `Ctrl+S`.
    autosave: bool,
    /// Indent style for `Tab` + auto-indent, all languages. `false` = `\t`,
    /// `true` = 4 spaces.
    use_spaces: bool,
    /// Launch-flag overrides (`--autosave=1 --indent=spaces …`), applied over
    /// `settings.txt` in `run()` and persisted back to it.
    cli_flags: CliFlags,
    /// Last autosave write per file path (throttles one write/sec per file).
    last_autosave_write: HashMap<String, Instant>,
    word_stats: Option<(String, u64, usize)>,
    suppress_exit_recovery: bool,
    include_ignored: bool,
    compact_sidebar_restore: Option<bool>,
    recent_files: Vec<PathBuf>,
    find_highlights: Vec<(Pos, Pos)>,
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--clipboard-hold") {
        wayland_clip::hold_and_serve();
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("az {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let mut editor = Editor::new(args);
    if let Err(err) = editor.run() {
        let _ = editor.cleanup();
        eprintln!("az: {err}");
        std::process::exit(1);
    }
}

fn print_help() {
    println!("az {} - A ridiculously fast, lightweight & sane terminal text editor built in Rust. Batteries included.", env!("CARGO_PKG_VERSION"));
    println!();
    println!("USAGE:");
    println!("  az [OPTIONS] [PATH]");
    println!();
    println!("ARGS:");
    println!("  [PATH]  File, folder, file:line (e.g. main.rs:20), or :line for current file");
    println!("          Use `--` before a path starting with `-` (e.g. `az -- --weird`).");
    println!();
    println!("OPTIONS:");
    println!("  -h, --help     Show this help");
    println!("  -V, --version  Show version");
    println!("  --autosave / --no-autosave    Autosave on/off (Alt+A)");
    println!("  --as=1 / --as=0               Alias for --autosave");
    println!("  --indent=tabs|spaces          Tab or 4-space indent (Alt+T / Alt+I)");
    println!("  --tabs / --spaces             Aliases for --indent");
    println!("  --wrap / --no-wrap            Word wrap on/off (Alt+Z)");
    println!("  --rtl / --no-rtl              RTL mode on/off (Alt+R)");
    println!();
    println!("KEYS:");
    println!("  Ctrl+S save, Ctrl+O quick open, Ctrl+P commands, Ctrl+F find bar, Ctrl+L find next,");
    println!("  Ctrl+Shift+O find in files (%Foo = case-sensitive), Ctrl+R search & replace, Ctrl+G go to line,");
    println!("  Ctrl+Shift+H replace in files, Ctrl+E end of line, Ctrl+Home/End or Alt+Up/Down top/bottom,");
    println!("  Ctrl+T tree focus, Ctrl+H tree hide (tree), Ctrl+D close tab, Ctrl+N new empty tab,");
    println!("  Ctrl+Q quit, Ctrl+K shortcuts, Alt+1-9 visible tabs, Ctrl+Tab cycle tabs,");
    println!("  Alt+Z word wrap, Alt+R enable/disable RTL mode, Alt+A autosave,");
    println!("  Alt+T/I indent tabs/spaces, Alt+F format, Alt+W welcome, Alt+L syntax menu,");
    println!("  Alt+S save as, Alt+N new file, Alt+M new folder, F2 rename, Alt+D delete, Alt+U update");
    println!("  Recent files and Toggle include ignored files are in the command palette.");
    println!("MOUSE:");
    println!("  Click sidebar: expand dir / open file, F2 or right-click: rename, wheel: scroll one row;");
    println!("  Click editor: move cursor, drag: select, double-click: word, triple-click: line;");
    println!("  Click tab: switch, + : new tab, middle-click tab: close. Wheel on the tab bar cycles tabs.");
    println!("  Click status tree/autosave/indent chips: toggle sidebar, autosave, or Tabs/Spaces.");
    println!("  Click outside a dialog: close it.");
    println!("  Right-click sidebar/editor/tab: context menu (open, copy path, rename, delete, search).");
}

impl Editor {
    fn new(args: Vec<String>) -> Self {
        let (cli_flags, positional) = parse_cli_args(&args);
        let raw_target = positional.first().cloned().unwrap_or_else(|| ".".to_string());
        // Support `file:line` and `:line` CLI forms. `:line` alone opens CWD.
        let (target_str, cli_line) = parse_cli_path(&raw_target);
        let target = PathBuf::from(&target_str);
        let abs = absolute_path(&target, None);
        let mut tabs = Vec::new();
        let root;
        let mut focus = Focus::Editor;
        let mut hide_initial_untitled = false;
        let mut message = "Welcome to Az".to_string();
        let pending_go_line: Option<usize> = cli_line;

        if abs.is_file() {
            root = abs.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
            match Tab::from_path(abs.clone()) {
                Ok(mut tab) => {
                    if let Some(n) = pending_go_line {
                        let max_line = tab.lines.len().saturating_sub(1);
                        tab.cursor.line = min(n.saturating_sub(1), max_line);
                        tab.cursor.col = 0;
                        message = format!("Opened {}:{}", tab.name, n);
                    }
                    tabs.push(tab);
                }
                Err(_) => tabs.push(Tab::empty()),
            }
        } else if abs.is_dir() {
            root = abs;
            tabs.push(Tab::empty());
            focus = Focus::Tree;
            hide_initial_untitled = true;
            message = "Folder opened. Ctrl+O quick open, Ctrl+P commands, Ctrl+T switches tree/editor".to_string();
        } else {
            // Non-existent path: treat as a new file to create (e.g. `az newfile.txt`
            // or `az sub/dir/file.rs:10`). Root is the nearest existing ancestor or CWD.
            let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let mut ancestor = abs.parent();
            let mut root_candidate: Option<PathBuf> = None;
            while let Some(a) = ancestor {
                if a.is_dir() {
                    root_candidate = Some(a.to_path_buf());
                    break;
                }
                ancestor = a.parent();
            }
            root = root_candidate.unwrap_or(cwd);
            let name = abs.file_name().and_then(OsStr::to_str).unwrap_or("Untitled").to_string();
            let mut tab = Tab::empty();
            tab.set_path(abs.clone());
            tab.name = name;
            if let Some(n) = pending_go_line {
                // New file only has 1 line; keep cursor at top but remember intent.
                message = format!("New file {} (line {} beyond EOF)", tab.name, n);
            } else {
                message = format!("New file {}", tab.name);
            }
            tabs.push(tab);
        }

        let mut expanded = HashSet::new();
        expanded.insert(root.clone());

        Self {
            root,
            tabs,
            tab_index: 0,
            running: true,
            original_stty: String::new(),
            terminal_active: false,
            terminal_watchdog: None,
            message,
            clipboard: String::new(),
            last_find: String::new(),
            focus,
            expanded,
            tree_rows: Vec::new(),
            tree_index: 0,
            tree_scroll: 0,
            needs_tree_refresh: true,
            rows: 24,
            cols: 80,
            tree_width: 28,
            base_tree_width: 28,
            sidebar_hidden: false,
            content_height: 20,
            status_line: 23,
            autosave_hitbox: None,
            indent_hitbox: None,
            tree_hitbox: None,
            selection_anchor: None,
            hide_initial_untitled,
            alt_tab_hints_until: None,
            autocomplete_visible: false,
            autocomplete_items: Vec::new(),
            autocomplete_index: 0,
            autocomplete_line: 0,
            autocomplete_start_col: 0,
            autocomplete_prefix: String::new(),
            last_disk_poll: None,
            cached_clock_minute: 0,
            cached_clock_text: String::new(),
            last_tree_click_time: None,
            last_tree_click_path: None,
            last_tree_wheel: None,
            mouse_drag_start: None,
            last_editor_click: None,
            last_rendered_message: String::new(),
            message_is_error: false,
            rendered_message_is_error: false,
            status_flash_until: None,
            pending_input: VecDeque::new(),
            update_check: None,
            update_available: None,
            clipboard_verified: false,
            follow_cursor: true,
            tree_h_offset: 0,
            show_hscroll: false,
            editor_max_visual: 0,
            tree_max_visual: 0,
            line_width_cache: None,
            prompt_history: Vec::new(),
            hscroll_drag: None,
            vscroll_drag: None,
            show_editor_vscroll: false,
            show_tree_vscroll: false,
            follow_tree: true,
            word_wrap: false,
            rtl: false,
            autosave: false,
            use_spaces: false,
            cli_flags,
            last_autosave_write: HashMap::new(),
            word_stats: None,
            suppress_exit_recovery: false,
            include_ignored: false,
            compact_sidebar_restore: None,
            recent_files: Vec::new(),
            find_highlights: Vec::new(),
        }
    }

    fn run(&mut self) -> io::Result<()> {
        self.try_restore_session();
        if let Some(path) = self.tab().path.clone() { self.track_recent(path); }
        self.load_settings();
        // Launch flags beat the settings file and are kept for next time.
        if self.cli_flags.any() {
            if let Some(v) = self.cli_flags.autosave { self.autosave = v; }
            if let Some(v) = self.cli_flags.spaces { self.use_spaces = v; }
            if let Some(v) = self.cli_flags.wrap {
                self.word_wrap = v;
                self.follow_cursor = true;
                self.line_width_cache = None;
                self.refresh_hscroll();
            }
            if let Some(v) = self.cli_flags.rtl { self.rtl = v; }
            self.save_settings();
        }
        self.enable_raw_mode()?;
        print!("\x1b[2J\x1b[H");
        io::stdout().flush()?;
        self.offer_recovery();

        let mut needs_render = true;
        let mut start_update_after_frame = true;
        let mut last_minute = current_minute();
        let mut was_flashing = false;
        while self.running {
            if self.poll_update_check() { needs_render = true; }
            if self.maintain_buffers() {
                needs_render = true;
            }
            let minute = current_minute();
            let flashing = self.status_flash_until.map(|t| Instant::now() < t).unwrap_or(false);
            let resized = self.terminal_resized();
            // `was_flashing` paints one more frame after the timer ends so the
            // highlight does not stick on the last "on" phase.
            if needs_render || minute != last_minute || flashing || was_flashing || resized {
                self.render()?;
                needs_render = false;
                if start_update_after_frame {
                    start_update_after_frame = false;
                    self.start_update_check(false);
                    needs_render = self.update_available.is_some();
                }
                last_minute = minute;
            }
            was_flashing = flashing;
            if let Some(key) = self.read_key()? {
                self.handle_key(key);
                needs_render = true;
            }
        }
        self.cleanup()
    }

    /// True when the terminal size changed since the last check.
    /// The input loop wakes about every 100ms (`stty time 1`), so this
    /// picks up a resize without a SIGWINCH handler.
    fn terminal_resized(&mut self) -> bool {
        let (rows, cols) = (self.rows, self.cols);
        self.read_terminal_size();
        self.rows != rows || self.cols != cols
    }

    fn enable_raw_mode(&mut self) -> io::Result<()> {
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "az needs an interactive terminal"));
        }
        #[cfg(unix)]
        {
            let out = stty_output(["-g"])?;
            self.original_stty = String::from_utf8_lossy(&out).trim().to_string();
            self.terminal_watchdog = Some(terminal_guard::Watchdog::start(&self.original_stty)?);
        }
        self.terminal_active = true;
        #[cfg(unix)]
        stty_status(["-echo", "-icanon", "-isig", "-ixon", "-ixoff", "min", "0", "time", "1"])?;
        let mut out = io::stdout().lock();
        out.write_all(b"\x1b[?1049h\x1b[2J\x1b[H\x1b[?25l\x1b[?2004h\x1b[?1000h\x1b[?1002h\x1b[?1006h")?;
        out.flush()
    }

    fn cleanup(&mut self) -> io::Result<()> {
        if !self.terminal_active { return Ok(()); }
        if !self.suppress_exit_recovery { self.flush_recovery(); }
        self.save_session();
        self.terminal_active = false;
        if let Some((mut child, _)) = self.update_check.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let restored = self.original_stty.is_empty() || stty_status([self.original_stty.as_str()]).is_ok();
        let screen = {
            let mut out = io::stdout().lock();
            out.write_all(terminal_guard::LEAVE_SCREEN.as_bytes()).and_then(|()| out.flush())
        };
        if let Some(guard) = self.terminal_watchdog.take() {
            guard.finish(restored && screen.is_ok());
        }
        screen
    }

    fn read_terminal_size(&mut self) {
        if let Some((r, c)) = terminal_size_from_ioctl() {
            self.apply_terminal_size(r, c);
            return;
        }
        if let Ok(out) = stty_output(["size"]) {
            let s = String::from_utf8_lossy(&out);
            let parts: Vec<&str> = s.split_whitespace().collect();
            if parts.len() == 2 {
                if let (Ok(r), Ok(c)) = (parts[0].parse::<usize>(), parts[1].parse::<usize>()) {
                    self.apply_terminal_size(r, c);
                    return;
                }
            }
        }
        let rows = env::var("LINES").ok().and_then(|v| v.parse().ok()).unwrap_or(24);
        let cols = env::var("COLUMNS").ok().and_then(|v| v.parse().ok()).unwrap_or(80);
        self.apply_terminal_size(rows, cols);
    }

    fn apply_terminal_size(&mut self, rows: usize, cols: usize) {
        if cols <= 54 {
            if self.compact_sidebar_restore.is_none() {
                self.compact_sidebar_restore = Some(self.sidebar_hidden);
                self.sidebar_hidden = true;
                self.focus = Focus::Editor;
            }
        } else if let Some(hidden) = self.compact_sidebar_restore.take() {
            self.sidebar_hidden = hidden;
            if hidden && self.focus == Focus::Tree { self.focus = Focus::Editor; }
        }
        self.rows = max(10, rows);
        self.cols = max(30, cols);
        self.status_line = self.rows;
        self.content_height = self.rows.saturating_sub(5);
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.tab_index]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.tab_index]
    }

    fn read_key_blocking(&mut self) -> io::Result<String> {
        loop {
            if let Some(k) = self.read_key()? {
                return Ok(k);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Fill `pending_input` from whatever stdin already has (or one VTIME wait).
    fn pull_stdin(&mut self) -> io::Result<bool> {
        let mut buf = [0u8; 8192];
        let n = io::stdin().read(&mut buf)?;
        if n == 0 {
            return Ok(false);
        }
        self.pending_input.extend(&buf[..n]);
        Ok(true)
    }

    fn next_byte(&mut self) -> io::Result<Option<u8>> {
        if self.pending_input.is_empty() && !self.pull_stdin()? {
            return Ok(None);
        }
        Ok(self.pending_input.pop_front())
    }

    fn prepend_pending(&mut self, bytes: &[u8]) {
        for byte in bytes.iter().rev() {
            self.pending_input.push_front(*byte);
        }
    }

    fn read_key(&mut self) -> io::Result<Option<String>> {
        let Some(first) = self.next_byte()? else {
            return Ok(None);
        };
        if first == 0x1b {
            return self.read_escape();
        }
        let mut bytes = vec![first];
        if first >= 0xC0 {
            let want = utf8_sequence_len(first);
            while bytes.len() < want {
                match self.next_byte()? {
                    Some(b) => bytes.push(b),
                    None => break,
                }
            }
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if is_fast_paste_byte(first) {
            self.coalesce_burst(text)
        } else {
            Ok(Some(text))
        }
    }

    /// A long paste that the terminal did not wrap in bracketed-paste markers
    /// arrives as a burst of ordinary bytes. Inserting each one redraws the
    /// screen, which looks like the editor is typing the paste. A typed
    /// character plus Enter is not a paste (that skipped auto-indent). A burst
    /// is a paste once 16 bytes are waiting, or a newline arrives with enough
    /// other text to be a real paste.
    fn coalesce_burst(&mut self, first: String) -> io::Result<Option<String>> {
        if stdin_pending() {
            let _ = self.pull_stdin()?;
        }
        if !pending_is_paste_burst(&self.pending_input) {
            return Ok(Some(first));
        }
        let mut raw = Vec::new();
        loop {
            while self.pending_input.front().copied().is_some_and(is_fast_paste_byte) {
                raw.push(self.pending_input.pop_front().unwrap());
            }
            if self.pending_input.front().is_some() || !stdin_pending() {
                break;
            }
            if !self.pull_stdin()? {
                break;
            }
        }
        if raw.is_empty() {
            return Ok(Some(first));
        }
        let mut text = first;
        text.push_str(&String::from_utf8_lossy(&raw));
        Ok(Some(format!("\0AZPASTE:{text}")))
    }

    fn read_escape(&mut self) -> io::Result<Option<String>> {
        let mut bytes = vec![0x1b];
        let start = Instant::now();
        let mut paste_stalls = 0u8;
        loop {
            if let Some((body, rest)) = take_bracketed_paste(&bytes) {
                self.prepend_pending(&rest);
                let text = String::from_utf8_lossy(&body).into_owned();
                return Ok(Some(format!("\0AZPASTE:{text}")));
            }
            // `\x1b[200~` is a prefix of a bracketed paste even when the body
            // arrived in the same read. Keep going until the end marker;
            // the old 60ms escape timeout used to drop the head of a long
            // paste and then insert the tail one byte at a time.
            let in_paste = bytes.starts_with(PASTE_START) || PASTE_START.starts_with(&bytes);
            if bytes.starts_with(PASTE_START) && bytes.len() > 5 * 1024 * 1024 {
                let text = String::from_utf8_lossy(&bytes[PASTE_START.len()..]).into_owned();
                return Ok(Some(format!("\0AZPASTE:{text}")));
            }
            if !in_paste && escape_sequence_done(&bytes) {
                return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
            }
            if !in_paste && bytes.len() > 1 && start.elapsed() > Duration::from_millis(60) {
                return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
            }
            if bytes.len() == 1
                && start.elapsed() > Duration::from_millis(25)
                && self.pending_input.is_empty()
                && !stdin_pending()
            {
                return Ok(Some("\x1b".to_string()));
            }
            if self.pending_input.is_empty() {
                if !self.pull_stdin()? {
                    if bytes.starts_with(PASTE_START) {
                        // `stty time 1` already waited ~100ms. A few quiet
                        // reads means the terminal never sent the end marker.
                        paste_stalls += 1;
                        if paste_stalls >= 3 {
                            let text = String::from_utf8_lossy(&bytes[PASTE_START.len()..]).into_owned();
                            return Ok(Some(format!("\0AZPASTE:{text}")));
                        }
                        continue;
                    }
                    if start.elapsed() > Duration::from_millis(25) {
                        return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
                    }
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
            }
            if let Some(byte) = self.pending_input.pop_front() {
                paste_stalls = 0;
                bytes.push(byte);
            }
        }
    }

    fn handle_key(&mut self, key: String) {
        if let Some(pasted) = key.strip_prefix("\0AZPASTE:") {
            self.close_autocomplete();
            if self.focus == Focus::Editor {
                self.insert_text(pasted);
                self.message = "Pasted".to_string();
            }
            return;
        }
        if key.starts_with("\x1b[<") || key.starts_with("\x1b[M") {
            // Fast wheel scrolling (and touchpads) deliver several mouse
            // reports in one stdin read; dispatch each instead of parsing the
            // whole chunk as one event (which fails and drops the burst).
            for ev in parse_mouse_events(&key) {
                self.handle_mouse(ev);
            }
            return;
        }

        if self.focus == Focus::Editor && self.handle_autocomplete_key(&key) {
            return;
        }
        if self.focus != Focus::Editor {
            self.close_autocomplete();
        }
        if self.handle_global_shortcut(&key) {
            return;
        }
        match self.focus {
            Focus::Tree => self.handle_tree_key(&key),
            Focus::Editor => self.handle_editor_key(&key),
        }
    }

    fn handle_global_shortcut(&mut self, key: &str) -> bool {
        if key == "\x1b" {
            self.alt_tab_hints_until = Some(Instant::now() + Duration::from_millis(1200));
            self.message = "Alt+1-9 switches tabs".to_string();
            return true;
        }
        match key {
            "\x11" => { self.confirm_quit(); true }
            "\x13" => { self.save_current_tab(); true }
            "\x1a" => { self.undo(); true }
            "\x19" => { self.redo(); true }
            "\x0f" => { self.quick_open(); true }
            "\x10" => { self.command_palette(); true }
            "\x07" => { self.go_to_line_prompt(); true }
            "\x14" => { self.toggle_tree_focus(); true }
            // NOTE: 0x08 is both Ctrl+H and Backspace-on-some-terminals.
            // In Editor focus, let it fall through to backspace handling so
            // Backspace never toggles the tree. In Tree focus, toggle sidebar.
            "\x08" => {
                if self.focus == Focus::Editor {
                    return false;
                } else {
                    self.toggle_sidebar();
                    return true;
                }
            }
            "\x06" => { self.find_prompt(); true }
            "\x0c" => {
                // Ctrl+L: find next using last pattern (F3-style). Falls back to prompt.
                if self.last_find.is_empty() {
                    self.find_prompt();
                } else {
                    let q = self.last_find.clone();
                    self.find_next(&q);
                }
                true
            }
            "\x12" => { self.replace_prompt(); true }
            "\x0e" => { self.new_tab(true); self.message = "New file. Ctrl+S to choose a filename".to_string(); true }
            "\x04" => { self.close_current_tab(); true }
            "\x03" => { self.copy_selection_or_line(); true }
            "\x18" => { self.cut_selection_or_line(); true }
            "\x16" => { self.paste_clipboard(); true }
            "\x01" => { self.select_all(); true }
            "\x17" => { self.delete_current_line(); true }
            _ => {
                if is_ctrl_k(key) { self.shortcuts_dialog(); return true; }
                if is_ctrl_shift_o(key) { self.project_search_prompt(); return true; }
                if is_ctrl_shift_h(key) { self.replace_in_files_prompt(); return true; }
                if is_ctrl_shift_z(key) { self.redo(); return true; }
                if is_ctrl_backspace(key) { self.delete_current_line(); return true; }
                if is_alt_z(key) { self.toggle_word_wrap(); return true; }
                if is_alt_r(key) { self.toggle_rtl(); return true; }
                if is_alt_key(key, b's') { self.save_current_tab_as(); return true; }
                if is_alt_key(key, b'n') { self.create_file_prompt(None); return true; }
                if is_alt_key(key, b'm') { self.create_folder_prompt(None); return true; }
                if is_alt_key(key, b'd') { self.delete_tree_path_prompt(true); return true; }
                if is_alt_key(key, b'u') { self.check_for_update_now(); return true; }
                if is_alt_key(key, b'a') { self.toggle_autosave(); return true; }
                if is_alt_key(key, b't') { self.set_indent_tabs(); return true; }
                if is_alt_key(key, b'i') { self.set_indent_spaces(); return true; }
                if is_alt_key(key, b'f') { self.format_indent(); return true; }
                if is_alt_key(key, b'w') { self.show_welcome_command(); return true; }
                if is_alt_key(key, b'l') { self.command_palette_query("set "); return true; }
                if is_f2(key) { self.rename_tree_path_prompt(true); return true; }
                if let Some(n) = tab_number(key) { self.switch_to_tab_number(n); return true; }
                if is_ctrl_tab(key) { self.cycle_tab(1); return true; }
                if is_ctrl_shift_tab(key) { self.cycle_tab(-1); return true; }
                false
            }
        }
    }

    fn handle_mouse(&mut self, ev: MouseEvent) {
        if ev.is_release {
            self.mouse_drag_start = None;
            self.hscroll_drag = None;
            self.vscroll_drag = None;
            return;
        }
        if ev.is_scroll() {
            self.handle_mouse_wheel(ev);
            return;
        }
        // Button-drag motion (1002 tracking): extend an editor drag selection
        // or drag a scrollbar. A vertical drag keeps the pane that was grabbed.
        if ev.button & 32 != 0 {
            if ev.button & 3 == 0 {
                if self.vscroll_drag.is_some() {
                    self.handle_vscroll_click(ev.x, ev.y);
                } else if self.hscroll_drag.is_some() {
                    self.handle_hscroll_click(ev.x, ev.y);
                } else {
                    self.handle_mouse_drag(ev.x, ev.y);
                }
            }
            return;
        }
        match ev.button & 3 {
            1 => {
                if self.vscroll_hit(ev.x, ev.y) {
                    return;
                }
                self.handle_mouse_middle(ev);
                return;
            }
            2 => {
                if self.vscroll_hit(ev.x, ev.y) {
                    return;
                }
                self.handle_mouse_right(ev);
                return;
            }
            _ => {}
        }
        // Left press (+modifiers) falls through.
        if ev.y == 1 {
            if let Some(action) = self.titlebar_button_action(ev.x) {
                match action {
                    "quick-open" => self.quick_open(),
                    "commands" => self.command_palette(),
                    "quit" => self.confirm_quit(),
                    "tree-drawer" => self.toggle_sidebar(),
                    _ => self.shortcuts_dialog(),
                }
            }
            return;
        }
        if ev.y == 2 {
            return;
        }
        if ev.y == 3 {
            if !self.sidebar_hidden && ev.x <= self.tree_width.max(1) {
                self.handle_mouse_tree(ev.y);
            } else {
                self.handle_mouse_topbar(ev.x);
            }
            return;
        }
        if ev.y == self.status_line {
            self.handle_status_click(ev.x);
            return;
        }
        if ev.y < 4 || ev.y >= 4 + self.content_height {
            return;
        }
        if self.show_hscroll && ev.y == 3 + self.content_height {
            self.handle_hscroll_click(ev.x, ev.y);
            return;
        }
        if self.vscroll_hit(ev.x, ev.y) {
            self.handle_vscroll_click(ev.x, ev.y);
            return;
        }
        if self.autocomplete_click(ev.x, ev.y) {
            return;
        }
        if !self.sidebar_hidden && ev.x <= self.tree_width.max(1) {
            self.handle_mouse_tree(ev.y);
        } else if !self.handle_home_click(ev.x, ev.y) {
            self.handle_mouse_editor(ev.x, ev.y);
        }
    }

    fn handle_status_click(&mut self, col: usize) {
        match status_click_action(col, self.autosave_hitbox, self.indent_hitbox, self.tree_hitbox) {
            Some(StatusClickAction::ToggleAutosave) => self.toggle_autosave(),
            Some(StatusClickAction::ToggleIndent) => {
                if self.indent_with_spaces() { self.set_indent_tabs(); } else { self.set_indent_spaces(); }
            }
            Some(StatusClickAction::ToggleTree) => self.toggle_sidebar(),
            None => {}
        }
    }

    fn handle_mouse_wheel(&mut self, ev: MouseEvent) {
        let down = !ev.scroll_up();
        if ev.y == 3 {
            if !self.sidebar_hidden && ev.x <= self.tree_width.max(1) {
                if self.consume_duplicate_tree_wheel(ev) { return; }
                self.follow_tree = true;
                let next = self.tree_index as isize + if down { 1 } else { -1 };
                self.tree_index = next.clamp(0, self.tree_rows.len().saturating_sub(1) as isize) as usize;
            } else {
                self.cycle_tab(if down { 1 } else { -1 });
            }
            return;
        }
        if ev.y < 4 || ev.y >= 4 + self.content_height {
            return;
        }
        if self.show_hscroll && ev.y == 3 + self.content_height {
            self.scroll_hscroll_by(ev.x, if down { 4 } else { -4 });
            return;
        }
        if !self.sidebar_hidden && ev.x <= self.tree_width.max(1) {
            if self.consume_duplicate_tree_wheel(ev) { return; }
            self.follow_tree = true;
            let line = self.tree_index as isize + if down { 1 } else { -1 };
            self.tree_index = line.clamp(0, self.tree_rows.len().saturating_sub(1) as isize) as usize;
            return;
        }
        // Pan the editor. The caret and the selection stay put.
        self.close_autocomplete();
        self.follow_cursor = false;
        let view = self.editor_view_rows().max(1);
        let max_off = if self.word_wrap {
            self.tab().lines.len().saturating_sub(1)
        } else {
            self.tab().lines.len().saturating_sub(view)
        };
        let tab = self.tab_mut();
        if down {
            tab.row_offset = min(max_off, tab.row_offset + 1);
        } else {
            tab.row_offset = tab.row_offset.saturating_sub(1);
        }
    }

    fn consume_duplicate_tree_wheel(&mut self, ev: MouseEvent) -> bool {
        let now = Instant::now();
        let duplicate = duplicate_tree_wheel_report(self.last_tree_wheel, ev, now);
        if !duplicate {
            self.last_tree_wheel = Some(TreeWheelStamp { at: now, scroll_up: ev.scroll_up(), x: ev.x, y: ev.y });
        }
        duplicate
    }

    fn cycle_tab(&mut self, delta: isize) {
        let all = self.open_tab_indexes();
        if all.is_empty() {
            return;
        }
        let pos = all.iter().position(|i| *i == self.tab_index).unwrap_or(0);
        let n = all.len() as isize;
        let next = (pos as isize + delta).rem_euclid(n) as usize;
        self.tab_index = all[next];
        self.clear_selection();
        self.follow_cursor = true;
        self.close_autocomplete();
        self.message = format!("Tab {}/{}", next + 1, all.len());
    }

    fn titlebar_button_action(&mut self, col: usize) -> Option<&'static str> {
        for (_, action, start, end) in self.titlebar_button_regions() {
            if col >= start && col <= end {
                return Some(action);
            }
        }
        None
    }

    fn handle_mouse_topbar(&mut self, col: usize) {
        let (prefix_w, widths) = self.topbar_tab_widths();
        let visible = self.visible_tab_indexes();
        if let Some(pos) = tab_hit_index(prefix_w, &widths, col) {
            if pos == visible.len() {
                self.new_tab(true);
                self.message = "New file. Ctrl+S to choose a filename".to_string();
                return;
            }
            if let Some(idx) = visible.get(pos) {
                self.tab_index = *idx;
                self.focus = Focus::Editor;
                self.follow_cursor = true;
                self.clear_selection();
                self.close_autocomplete();
                self.message = format!("Tab {}", pos + 1);
            }
        }
    }

    fn topbar_tab_widths(&self) -> (usize, Vec<usize>) {
        // Tabs live above the editor, not the sidebar. The last width is the `+` button.
        let prefix_w = self.editor_start_col().saturating_sub(1);
        let visible = self.visible_tab_indexes();
        let desired: Vec<usize> = visible
            .iter()
            .enumerate()
            .map(|(pos, tab_index)| {
                let tab = &self.tabs[*tab_index];
                let modified = if tab.modified { "*" } else { "" };
                visual_width(&format!(" {}:{}{modified} ", pos + 1, escape_control(&tab.name)))
            })
            .collect();
        let budget = self.cols.saturating_sub(prefix_w + 3);
        let active = visible.iter().position(|idx| *idx == self.tab_index).unwrap_or(0);
        let mut widths: Vec<usize> = desired.iter().map(|w| (*w).min(8).min(budget)).collect();
        let mut remaining = budget.saturating_sub(widths.iter().sum());
        for i in std::iter::once(active).chain((0..widths.len()).filter(|i| *i != active)) {
            if i >= widths.len() { break; }
            let extra = remaining.min(desired[i] - widths[i]);
            widths[i] += extra;
            remaining -= extra;
        }
        widths.push(visual_width(" + "));
        (prefix_w, widths)
    }

    fn handle_mouse_tree(&mut self, row: usize) {
        self.follow_tree = true;
        self.refresh_tree();
        let idx = tree_row_index(self.tree_scroll, row);
        let Some(entry) = self.tree_rows.get(idx).cloned() else { return; };
        // The first click already opens/toggles. Treat its second click as the
        // same activation rather than unexpectedly opening the rename prompt.
        let now = Instant::now();
        let double = is_tree_double_click(
            self.last_tree_click_path.as_deref(),
            self.last_tree_click_time,
            &entry.path,
            now,
        );
        self.tree_index = idx;
        self.ensure_tree_visible();
        if double {
            self.last_tree_click_time = None;
            self.last_tree_click_path = None;
            self.focus = Focus::Tree;
            return;
        }
        self.last_tree_click_time = Some(now);
        self.last_tree_click_path = Some(entry.path.clone());
        self.focus = Focus::Tree;
        if entry.is_dir {
            if self.expanded.contains(&entry.path) {
                self.expanded.remove(&entry.path);
            } else {
                self.expanded.insert(entry.path);
            }
            self.needs_tree_refresh = true;
            return;
        }
        self.open_file(entry.path, true);
    }

    /// Map a 1-based content click to a buffer position (None past EOF).
    fn click_to_pos(&self, col: usize, row: usize) -> Option<Pos> {
        let text_first = self.editor_start_col() + self.line_number_gutter_width();
        let width = self.editor_text_width().max(1);
        if self.word_wrap {
            // Map the screen row back through wrapped segments.
            let start = min(self.tab().row_offset, self.tab().lines.len().saturating_sub(1));
            let rel = row.saturating_sub(4);
            let mut disp = 0usize;
            for line_no in start..self.tab().lines.len() {
                let line = &self.tab().lines[line_no];
                let segs = wrap_segments(line, width);
                for (s, e) in &segs {
                    if disp == rel {
                        let byte = if col < text_first {
                            *s
                        } else {
                            let click_off = col - text_first;
                            if self.rtl {
                                let target = width.saturating_sub(1).saturating_sub(click_off.min(width.saturating_sub(1)));
                                min(*e, editor_click_col(line, *s, target))
                            } else {
                                min(*e, editor_click_col(line, *s, click_off))
                            }
                        };
                        return Some(Pos { line: line_no, col: byte });
                    }
                    disp += 1;
                }
                if disp > rel {
                    break;
                }
            }
            return None;
        }
        let line_no = self.tab().row_offset + row.saturating_sub(4);
        if line_no >= self.tab().lines.len() {
            return None;
        }
        // Gutter clicks go to line start.
        let byte = if col < text_first {
            0
        } else {
            let line = &self.tab().lines[line_no];
            let start = byte_at_visual(line, self.tab().col_offset);
            let click_off = col - text_first;
            if self.rtl {
                let target = width.saturating_sub(1).saturating_sub(click_off.min(width.saturating_sub(1)));
                editor_click_col(line, start, target)
            } else {
                editor_click_col(line, start, click_off)
            }
        };
        Some(Pos { line: line_no, col: byte })
    }

    fn handle_mouse_editor(&mut self, col: usize, row: usize) {
        let Some(pos) = self.click_to_pos(col, row) else { return; };
        self.focus = Focus::Editor;
        self.follow_cursor = true;
        self.close_autocomplete();
        // Single click moves; double-click selects the word, triple-click the line.
        let now = Instant::now();
        let line = self.tab().lines[pos.line].clone();
        let (quick, same_line, prev_count, prev_col) = match &self.last_editor_click {
            Some((t, p, c)) => (t.elapsed() < Duration::from_millis(500), p.line == pos.line, *c, p.col),
            None => (false, false, 0, 0),
        };
        let in_same_word = quick
            && same_line
            && word_range_at(&line, pos.col)
                .map(|(s, e)| prev_col >= s && prev_col < e)
                .unwrap_or(false);
        let count = if in_same_word {
            prev_count.saturating_add(1).min(3)
        } else if quick && same_line && prev_count >= 2 {
            3
        } else {
            1
        };
        self.last_editor_click = Some((now, pos, count));
        match (count, word_range_at(&line, pos.col)) {
            (2, Some((s, e))) => {
                self.selection_anchor = Some(Pos { line: pos.line, col: s });
                self.tab_mut().cursor = Pos { line: pos.line, col: e };
                self.mouse_drag_start = Some((self.tab_index, Pos { line: pos.line, col: s }));
            }
            (3, _) => {
                self.selection_anchor = Some(Pos { line: pos.line, col: 0 });
                self.tab_mut().cursor = Pos { line: pos.line, col: line.len() };
                self.mouse_drag_start = Some((self.tab_index, Pos { line: pos.line, col: 0 }));
            }
            _ => {
                self.clear_selection();
                self.tab_mut().cursor = pos;
                self.mouse_drag_start = Some((self.tab_index, pos));
            }
        }
    }

    fn handle_mouse_drag(&mut self, col: usize, row: usize) {
        let Some((tab_index, start)) = self.mouse_drag_start else { return; };
        if tab_index != self.tab_index {
            self.mouse_drag_start = None;
            return;
        }
        let Some(pos) = self.click_to_pos(col, row) else { return; };
        self.focus = Focus::Editor;
        self.selection_anchor = Some(start);
        self.tab_mut().cursor = pos;
    }

    fn handle_mouse_middle(&mut self, ev: MouseEvent) {
        if ev.y != 3 {
            return;
        }
        let (prefix_w, widths) = self.topbar_tab_widths();
        let visible = self.visible_tab_indexes();
        if let Some(pos) = tab_hit_index(prefix_w, &widths, ev.x) {
            if pos == visible.len() {
                return;
            }
            if let Some(&idx) = visible.get(pos) {
                self.close_tab_at(idx);
            }
        }
    }

    fn close_tab_at(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.tab_index = idx;
        self.clear_selection();
        self.close_current_tab();
    }

    fn handle_mouse_right(&mut self, ev: MouseEvent) {
        if ev.y == 3 {
            if !self.sidebar_hidden && ev.x <= self.tree_width.max(1) {
                self.handle_tree_right_click(ev.x, ev.y);
                return;
            }
            let (prefix_w, widths) = self.topbar_tab_widths();
            let visible = self.visible_tab_indexes();
            let Some(pos) = tab_hit_index(prefix_w, &widths, ev.x) else { return; };
            if pos == visible.len() {
                return;
            }
            let Some(&idx) = visible.get(pos) else { return; };
            self.tab_index = idx;
            self.clear_selection();
            let items = vec!["Close tab".to_string(), "Copy file path".to_string()];
            match self.context_menu(" Tab ", &items, ev.x, 4) {
                Some(0) => self.close_current_tab(),
                Some(1) => self.copy_current_tab_path(),
                _ => {}
            }
            return;
        }
        if ev.y < 4 || ev.y >= 4 + self.content_height {
            return;
        }
        if !self.sidebar_hidden && ev.x <= self.tree_width.max(1) {
            self.handle_tree_right_click(ev.x, ev.y);
        } else {
            self.handle_editor_right_click(ev.x, ev.y);
        }
    }

    fn handle_tree_right_click(&mut self, x: usize, y: usize) {
        self.follow_tree = true;
        self.refresh_tree();
        let idx = tree_row_index(self.tree_scroll, y);
        let Some(entry) = self.tree_rows.get(idx).cloned() else { return; };
        self.tree_index = idx;
        self.focus = Focus::Tree;
        let items = vec![
            "Open".to_string(),
            "Copy file path".to_string(),
            "Rename".to_string(),
            "Delete".to_string(),
            "Search here".to_string(),
            "Search & Replace here".to_string(),
        ];
        let Some(choice) = self.context_menu(" File ", &items, x, y) else { return; };
        match choice {
            0 => {
                if entry.is_dir {
                    if self.expanded.contains(&entry.path) {
                        self.expanded.remove(&entry.path);
                    } else {
                        self.expanded.insert(entry.path);
                    }
                    self.needs_tree_refresh = true;
                } else {
                    self.open_file(entry.path, true);
                }
            }
            1 => self.copy_file_path_to_clipboard(&entry.path),
            2 => self.rename_tree_path_prompt(false),
            3 => self.delete_tree_path_prompt(false),
            4 => {
                let scope = self.search_scope_for_path(&entry.path);
                self.project_search_prompt_in(scope);
            }
            _ => {
                let scope = self.search_scope_for_path(&entry.path);
                self.replace_in_files_prompt_scoped(scope);
            }
        }
    }

    fn handle_editor_right_click(&mut self, x: usize, y: usize) {
        if self.selection_range().is_none() {
            self.handle_mouse_editor(x, y);
        } else {
            self.focus = Focus::Editor;
        }
        let rtl_label = if self.rtl { "Disable RTL Mode" } else { "Enable RTL Mode" };
        let items = vec![
            "Cut".to_string(),
            "Copy".to_string(),
            "Paste".to_string(),
            "Select All".to_string(),
            "Find in File".to_string(),
            "Replace in File".to_string(),
            "Find in Files".to_string(),
            "Replace in Files".to_string(),
            "Go to Line".to_string(),
            "Toggle word wrap".to_string(),
            rtl_label.to_string(),
        ];
        let Some(choice) = self.context_menu(" Edit ", &items, x, y) else { return; };
        match choice {
            0 => self.cut_selection_or_line(),
            1 => self.copy_selection_or_line(),
            2 => self.paste_clipboard(),
            3 => self.select_all(),
            4 => self.find_prompt(),
            5 => self.replace_prompt(),
            6 => self.project_search_prompt(),
            7 => self.replace_in_files_prompt(),
            8 => self.go_to_line_prompt(),
            9 => self.toggle_word_wrap(),
            _ => self.toggle_rtl(),
        }
    }

    /// Scope dir for "Search here": the dir itself, or the parent of a file.
    fn search_scope_for_path(&self, path: &Path) -> PathBuf {
        if path.is_dir() {
            return path.to_path_buf();
        }
        path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| self.root.clone())
    }

    fn copy_file_path_to_clipboard(&mut self, path: &Path) {
        let s = path.to_string_lossy().into_owned();
        self.clipboard = s.clone();
        let rel = relative_path(&self.root, path);
        self.message = if self.copy_to_system_clipboard(&s) {
            format!("Copied {rel}")
        } else {
            format!("Copied {rel} (OSC52)")
        };
    }

    fn copy_current_tab_path(&mut self) {
        let path = self.tab().path.clone();
        match path {
            Some(p) => self.copy_file_path_to_clipboard(&p),
            None => self.message = "No path to copy (unsaved file)".to_string(),
        }
    }

    fn context_menu(&mut self, title: &str, items: &[String], col: usize, row: usize) -> Option<usize> {
        if items.is_empty() {
            return None;
        }
        self.mouse_drag_start = None;
        let max_w = items.iter().map(|s| visual_width(s)).max().unwrap_or(0).max(visual_width(title)) + 4;
        let mut geometry = context_menu_geometry(items.len(), max_w, col, row, self.cols, self.rows);
        let mut selected = 0usize;
        let mut offset = 0usize;
        let mut redraw = true;
        loop {
            if self.terminal_resized() {
                geometry = context_menu_geometry(items.len(), max_w, col, row, self.cols, self.rows);
                redraw = true;
            }
            let (sc, sr, width, height) = geometry;
            if redraw {
                // top, title, rule, bottom
                let vis = height.saturating_sub(4).max(1);
                if selected < offset {
                    offset = selected;
                }
                if selected >= offset + vis {
                    offset = selected + 1 - vis;
                }
                let dialog = self.context_menu_string(title, items, selected, offset, sc, sr, width, height);
                let _ = self.present_overlay(&dialog, true);
                redraw = false;
            }
            let key = match self.read_key() {
                Ok(Some(key)) => key,
                Ok(None) => continue,
                Err(_) => return None,
            };
            if let Some(m) = parse_sgr_mouse(&key).or_else(|| parse_legacy_mouse(&key)) {
                if m.is_release || m.button & 32 != 0 {
                    continue;
                }
                if m.is_scroll() {
                    if m.scroll_up() {
                        selected = selected.saturating_sub(1);
                    } else {
                        selected = min(items.len().saturating_sub(1), selected + 1);
                    }
                    redraw = true;
                    continue;
                }
                let btn = m.button & 3;
                if btn == 0 && m.button & 32 == 0 {
                    let inside = m.x >= sc && m.x < sc + width && m.y >= sr && m.y < sr + height;
                    if !inside {
                        return None;
                    }
                    let item_top = sr + 3;
                    if m.y >= item_top && m.y < sr + height - 1 {
                        let idx = offset + (m.y - item_top);
                        if idx < items.len() {
                            return Some(idx);
                        }
                    }
                    continue;
                }
                if btn == 2 {
                    return None;
                }
                continue;
            }
            match key.as_str() {
                "\r" | "\n" => return Some(selected),
                "\x1b" => return None,
                "\x1b[A" | "\x10" => {
                    selected = selected.saturating_sub(1);
                    redraw = true;
                }
                "\x1b[B" | "\x0e" => {
                    selected = min(items.len() - 1, selected + 1);
                    redraw = true;
                }
                _ => {
                    if key.len() == 1 && key.as_bytes()[0].is_ascii_digit() {
                        let idx = (key.as_bytes()[0] - b'0') as usize;
                        if idx >= 1 && idx <= items.len() {
                            return Some(idx - 1);
                        }
                    }
                }
            }
        }
    }

    fn context_menu_string(&self, title: &str, items: &[String], selected: usize, offset: usize, start_col: usize, start_row: usize, width: usize, height: usize) -> String {
        let inner = width.saturating_sub(2);
        let border = dialog_border();
        let title_style = dialog_title();
        let body = dialog_body();
        let active = dialog_selected();
        // Overlay rows are painted over editor text. Without an isolate,
        // row-level bidi merges this LTR chrome with surrounding RTL runs
        // and the menu comes out garbled (split borders, interleaved words).
        // First-strong isolates keep English menu labels LTR without the
        // explicit LRI marker that Konsole showed as a stray title glyph.
        let mut out = String::new();
        out.push_str("\x1b[?25l");
        out.push_str(&format!("\x1b[{start_row};{start_col}H{border}╔{}╗\x1b[0m", "═".repeat(inner)));
        out.push_str(&format!(
            "\x1b[{};{start_col}H{border}║\x1b[0m{BIDI_FSI}{title_style}{}\x1b[0m{BIDI_PDI}{border}║\x1b[0m",
            start_row + 1,
            if self.rtl { fit_plain_right(title, inner) } else { fit_plain(title, inner) }
        ));
        out.push_str(&format!("\x1b[{};{start_col}H{border}╠{}╣\x1b[0m", start_row + 2, "═".repeat(inner)));
        let vis = height.saturating_sub(4);
        for i in 0..vis {
            let r = start_row + 3 + i;
            let cell = if let Some(label) = items.get(offset + i) {
                let plain = format!(" {} {}", offset + i + 1, label);
                let style = if offset + i == selected { &active } else { &body };
                // RTL mode right-aligns menu text (padding on the left).
                let fitted = if self.rtl { fit_plain_right(&plain, inner) } else { fit_plain(&plain, inner) };
                format!("{style}{fitted}\x1b[0m")
            } else {
                format!("{body}{}\x1b[0m", fit_plain("", inner))
            };
            out.push_str(&format!("\x1b[{r};{start_col}H{border}║\x1b[0m{BIDI_FSI}{cell}{BIDI_PDI}{border}║\x1b[0m"));
        }
        out.push_str(&format!("\x1b[{};{start_col}H{border}╚{}╝\x1b[0m", start_row + height - 1, "═".repeat(inner)));
        out
    }

    fn handle_tree_key(&mut self, key: &str) {
        self.follow_tree = true;
        self.refresh_tree();
        match key {
            "n" => self.new_tree_file_prompt(),
            "N" => self.new_tree_folder_prompt(),
            "r" | "R" => self.rename_tree_path_prompt(false),
            "+" | "=" => {
                self.base_tree_width = min(44, self.base_tree_width + 2);
                self.message = format!("Tree width {}", self.base_tree_width);
            }
            "-" | "_" => {
                self.base_tree_width = max(18, self.base_tree_width.saturating_sub(2));
                self.message = format!("Tree width {}", self.base_tree_width);
            }
            "\x1b[3~" => self.delete_tree_path_prompt(false),
            "\x1b[A" => self.tree_index = self.tree_index.saturating_sub(1),
            "\x1b[B" => self.tree_index = min(self.tree_rows.len().saturating_sub(1), self.tree_index + 1),
            "\x1b[5~" => self.tree_index = self.tree_index.saturating_sub(self.tree_view_rows()),
            "\x1b[6~" => self.tree_index = min(self.tree_rows.len().saturating_sub(1), self.tree_index + self.tree_view_rows()),
            "\r" | "\n" => {
                if let Some(row) = self.tree_rows.get(self.tree_index).cloned() {
                    if row.is_dir {
                        if self.expanded.contains(&row.path) { self.expanded.remove(&row.path); } else { self.expanded.insert(row.path); }
                        self.needs_tree_refresh = true;
                    } else {
                        self.open_file(row.path, true);
                        self.focus = Focus::Editor;
                    }
                }
            }
            "\x1b[D" => {
                if let Some(row) = self.tree_rows.get(self.tree_index) {
                    if row.is_dir {
                        self.expanded.remove(&row.path);
                        self.needs_tree_refresh = true;
                    }
                }
            }
            "\x1b[C" => {
                if let Some(row) = self.tree_rows.get(self.tree_index) {
                    if row.is_dir {
                        self.expanded.insert(row.path.clone());
                        self.needs_tree_refresh = true;
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_editor_key(&mut self, key: &str) {
        if is_ctrl_left(key) { self.move_word_left(false); return; }
        if is_ctrl_right(key) { self.move_word_right(false); return; }
        if is_ctrl_shift_left(key) { self.move_word_left(true); return; }
        if is_ctrl_shift_right(key) { self.move_word_right(true); return; }
        if is_ctrl_home(key) || is_alt_up(key) { self.go_to_file_top(false); return; }
        if is_ctrl_end(key) || is_alt_down(key) { self.go_to_file_bottom(false); return; }
        if is_ctrl_shift_home(key) || is_alt_shift_up(key) { self.go_to_file_top(true); return; }
        if is_ctrl_shift_end(key) || is_alt_shift_down(key) { self.go_to_file_bottom(true); return; }
        if is_ctrl_shift_e(key) { self.end(true); return; }

        match key {
            "\x05" => self.go_to_line_end(),
            "\x1b[A" => { self.close_autocomplete(); self.move_cursor(-1, 0, false); }
            "\x1b[B" => { self.close_autocomplete(); self.move_cursor(1, 0, false); }
            "\x1b[C" => { self.close_autocomplete(); self.move_right(false); }
            "\x1b[D" => { self.close_autocomplete(); self.move_left(false); }
            "\x1b[1;2A" => self.move_cursor(-1, 0, true),
            "\x1b[1;2B" => self.move_cursor(1, 0, true),
            "\x1b[1;2C" => self.move_right(true),
            "\x1b[1;2D" => self.move_left(true),
            "\x1b[H" | "\x1bOH" | "\x1b[1~" => self.home(false),
            "\x1b[F" | "\x1bOF" | "\x1b[4~" => self.end(false),
            "\x1b[1;2H" => self.home(true),
            "\x1b[1;2F" => self.end(true),
            "\x1b[5~" => self.page(-1, false),
            "\x1b[6~" => self.page(1, false),
            "\x1b[3~" => { self.delete_forward(); self.refresh_autocomplete(false); }
            "\x7f" | "\x08" => { self.backspace(); self.refresh_autocomplete(false); }
            "\r" | "\n" => { self.close_autocomplete(); self.insert_newline(); }
            "\x1b" => { self.close_autocomplete(); self.clear_selection(); self.message = "Selection cleared".to_string(); }
            _ => {
                if is_printable(key) {
                    if self.selection_range().is_some() {
                        let close = match key {
                            "(" => Some(")"),
                            "{" => Some("}"),
                            "[" => Some("]"),
                            "\"" => Some("\""),
                            "'" => Some("'"),
                            _ => None,
                        };
                        if let Some(close) = close {
                            self.wrap_selection(key, close);
                            self.refresh_autocomplete(false);
                            return;
                        }
                    }
                    if (key == "(" || key == "{" || key == "[") && self.insert_auto_closed_pair(key) {
                        self.refresh_autocomplete(false);
                        return;
                    }
                    if key == "\t" {
                        self.insert_text(&self.indent_text());
                    } else {
                        self.insert_text(key);
                    }
                    if key == ">" { self.auto_close_html_tag(); }
                    if key != "\t" { self.refresh_autocomplete(false); }
                }
            }
        }
    }

    /// Insert unit for `Tab` and auto-indent levels: `\t` or 4 spaces.
    fn indent_with_spaces(&self) -> bool {
        self.tab().indent_override.or(self.cli_flags.spaces).or(self.tab().project_indent.spaces).unwrap_or(self.use_spaces)
    }

    fn indent_text(&self) -> String {
        if self.indent_with_spaces() {
            " ".repeat(self.tab().project_indent.width.unwrap_or(indent_unit(true).len()))
        } else { indent_unit(false).into() }
    }

    fn render(&mut self) -> io::Result<()> {
        self.paint_frame(true)
    }

    fn paint_frame(&mut self, show_cursor: bool) -> io::Result<()> {
        let out = self.frame(show_cursor);
        print!("{out}");
        io::stdout().flush()
    }

    /// Draw `dialog` over the editor. `with_base` repaints the editor in the
    /// same write so the box does not blink off and on.
    fn present_overlay(&mut self, dialog: &str, with_base: bool) -> io::Result<()> {
        let mut out = if with_base { self.frame(false) } else { String::new() };
        out.push_str(dialog);
        print!("{out}");
        io::stdout().flush()
    }

    fn frame(&mut self, show_cursor: bool) -> String {
        self.read_terminal_size();
        self.refresh_tree();
        self.update_tree_width();
        self.refresh_hscroll();
        self.ensure_editor_visible();
        self.ensure_tree_visible();
        // Any new status message flashes light blue (red on errors) to grab attention.
        if self.message != self.last_rendered_message {
            self.last_rendered_message = self.message.clone();
            self.status_flash_until = Some(Instant::now() + Duration::from_millis(750));
            self.rendered_message_is_error = self.message_is_error;
            self.message_is_error = false;
        }

        let mut out = String::new();
        out.push_str("\x1b[?25l\x1b[H");
        out.push_str(&ansi_fg(FG));
        out.push_str(&ansi_bg(BG));
        out.push_str(&self.render_titlebar());
        out.push_str(&self.render_topbar_separator());
        out.push_str(&self.render_tabbar());
        out.push_str(&self.render_content());
        out.push_str(&self.render_home());
        out.push_str(&self.render_status_separator());
        out.push_str(&self.render_status_line());

        if show_cursor {
            if let Some((cursor_row, cursor_col)) = self.cursor_screen_position() {
                out.push_str(&self.render_autocomplete_dropdown(cursor_row, cursor_col));
                out.push_str(&format!("\x1b[{};{}H\x1b[?25h", cursor_row, cursor_col));
            }
        }
        out
    }

    fn clock_text(&mut self) -> String {
        let minute = current_minute();
        if minute != self.cached_clock_minute || self.cached_clock_text.is_empty() {
            self.cached_clock_minute = minute;
            self.cached_clock_text = time_date_text();
        }
        self.cached_clock_text.clone()
    }

    /// Titlebar buttons: (label with padding, action, 1-based start/end cols).
    /// Layout: ` az `, then buttons separated by single spaces; rest is filler.
    fn focus_label(&self) -> &'static str {
        if self.focus == Focus::Tree { "tree" } else { "editor" }
    }

    fn titlebar_button_regions(&mut self) -> Vec<(&'static str, &'static str, usize, usize)> {
        let layout = titlebar_layout(self.cols, self.titlebar_mode(), &self.clock_text());
        let mut out = layout.buttons;
        if self.compact_sidebar_restore.is_some() { out.push(("Tree", "tree-drawer", 6, layout.prefix_width)); }
        let quit_w = visual_width(QUIT_LABEL);
        out.push((QUIT_LABEL, "quit", layout.quit_start, layout.quit_start + quit_w - 1));
        out
    }

    fn titlebar_mode(&self) -> &'static str {
        if self.compact_sidebar_restore.is_some() { "Tree" } else { self.focus_label() }
    }

    fn render_titlebar(&mut self) -> String {
        let style = ansi_style(Some(ACCENT), Some(BG_FLOAT), true, false, false);
        let chip = ansi_style(Some(BG_DARK), Some(ACCENT), true, false, false);
        let mode_chip = ansi_style(Some(ACCENT), Some(BG_HIGHLIGHT), true, false, false);
        let button = ansi_style(Some(ACCENT), Some(BG_FLOAT), false, false, false);
        let quit_style = ansi_style(Some(BG_DARK), Some(RED), true, false, false);
        let mode = self.titlebar_mode();
        let layout = titlebar_layout(self.cols, mode, &self.clock_text());
        let mut out = format!("\x1b[1;1H{chip} az {style} {mode_chip} {mode} ");
        let mut used = layout.prefix_width;
        for (label, _, _, _) in &layout.buttons {
            out.push_str(&format!("{style} {button}{label}"));
            used += 1 + label.len();
        }
        let mid = " ".repeat(layout.quit_start.saturating_sub(used + 1));
        out.push_str(&format!("{style}{mid}{quit_style}{QUIT_LABEL}\x1b[0m{style}{}\x1b[0m", layout.clock));
        out
    }

    /// Permanent full-width separator between titlebar and tab bar.
    fn render_topbar_separator(&self) -> String {
        let style = ansi_style(Some(GUTTER), Some(BG_FLOAT), false, false, false);
        format!("\x1b[2;1H{style}{}\x1b[0m", "─".repeat(self.cols))
    }

    /// Permanent full-width separator above the status bar.
    fn render_status_separator(&self) -> String {
        let style = ansi_style(Some(GUTTER), Some(BG_FLOAT), false, false, false);
        format!("\x1b[{};1H{style}{}\x1b[0m", self.rows - 1, "─".repeat(self.cols))
    }

    fn render_tabbar(&self) -> String {
        let style = ansi_style(Some(ACCENT), Some(BG_FLOAT), true, false, false);
        let (prefix_w, widths) = self.topbar_tab_widths();
        let tabs = fit_ansi(&self.render_tabs_text(&style), self.cols.saturating_sub(prefix_w));
        let used: usize = prefix_w + widths.iter().sum::<usize>().min(self.cols.saturating_sub(prefix_w));
        let pad = " ".repeat(self.cols.saturating_sub(used));
        let tree = if self.sidebar_hidden { format!("{style}{}", " ".repeat(prefix_w)) } else { self.render_tree_tabbar_line() };
        format!("\x1b[3;1H{tree}{tabs}{style}{pad}\x1b[0m")
    }

    fn render_tabs_text(&self, base_style: &str) -> String {
        let mut out = String::new();
        let show_alt = self.alt_tab_hints_until.map(|t| Instant::now() < t).unwrap_or(false);
        let visible = self.visible_tab_indexes();
        let (_, widths) = self.topbar_tab_widths();
        for (visible_index, tab_index) in visible.iter().enumerate() {
            let tab = &self.tabs[*tab_index];
            let mut number = (visible_index + 1).to_string();
            if show_alt { number = format!("\x1b[4m{number}\x1b[24m"); }
            let modified = if tab.modified { "*" } else { "" };
            let width = widths[visible_index];
            let name = ellipsize_visual(&escape_control(&tab.name), width.saturating_sub(4 + modified.len()));
            let label = fit_ansi(&format!(" {number}:{name}{modified} "), width);
            if *tab_index == self.tab_index {
                out.push_str(&ansi_style(Some(BG_DARK), Some(ACCENT), true, false, false));
                out.push_str(&format!("{label}\x1b[0m{base_style}"));
            } else {
                out.push_str(&ansi_style(Some(FG), Some(BG_TAB), false, false, false));
                out.push_str(&format!("{label}{base_style}"));
            }
        }
        out.push_str(&ansi_style(Some(BG_DARK), Some(GREEN), true, false, false));
        out.push_str(" + ");
        out.push_str(base_style);
        out
    }

    fn open_tab_indexes(&self) -> Vec<usize> {
        self.tabs.iter().enumerate()
            .filter(|(i, t)| !self.is_hidden_initial_tab(*i, t))
            .map(|(i, _)| i)
            .collect()
    }

    /// At most 9 tabs, windowed around the current one so a later tab stays reachable.
    fn visible_tab_indexes(&self) -> Vec<usize> {
        let all = self.open_tab_indexes();
        if all.is_empty() {
            return all;
        }
        let pos = all.iter().position(|i| *i == self.tab_index).unwrap_or(0);
        let room = self.cols.saturating_sub(self.editor_start_col().saturating_sub(1) + 3);
        let count = (room / 8).clamp(1, 9);
        let range = window_indexes(all.len(), pos, count);
        all[range].to_vec()
    }

    fn is_hidden_initial_tab(&self, index: usize, tab: &Tab) -> bool {
        self.hide_initial_untitled && index == 0 && tab.path.is_none() && !tab.modified
    }

    fn render_home(&self) -> String {
        if !self.is_hidden_initial_tab(self.tab_index, self.tab()) { return String::new(); }
        let col = self.editor_start_col() + 1;
        let width = self.cols.saturating_sub(col - 1);
        let mut out = String::new();
        for row in 4..4 + self.editor_view_rows() {
            let text = match row {
                4 => " az workspace",
                6 => " Open file   Ctrl+O",
                7 => " Recent files",
                8 => " Shortcuts   Ctrl+K",
                _ => "",
            };
            let style = ansi_style(Some(if text.is_empty() { FG } else { ACCENT }), Some(BG), row == 4, false, false);
            out.push_str(&format!("\x1b[{row};{}H{BIDI_LRI}{style}{}{}\x1b[0m{BIDI_PDI}", col - 1, " ", fit_plain(text, width)));
        }
        out
    }

    fn handle_home_click(&mut self, col: usize, row: usize) -> bool {
        if !self.is_hidden_initial_tab(self.tab_index, self.tab()) || col < self.editor_start_col() || col > self.editor_start_col() + 20 {
            return false;
        }
        match row {
            6 => self.quick_open(),
            7 => self.recent_files_prompt(),
            8 => self.shortcuts_dialog(),
            _ => return false,
        }
        true
    }

    fn render_content(&self) -> String {
        let mut out = String::new();
        let tab = self.tab();
        let gutter = self.line_number_gutter_width();
        let editor_start = self.editor_start_col();
        let text_width = self.editor_text_width();
        let syntax = tab.syntax();

        if self.word_wrap {
            return self.render_content_wrapped(editor_start, gutter, text_width, syntax);
        }
        let visible = self.visible_line_range();
        let text_rows = self.editor_view_rows();
        for screen_line in 0..self.content_height {
            let row_no = screen_line + 4;
            out.push_str(&format!("\x1b[{row_no};1H{BIDI_LRM}"));
            if self.show_hscroll && screen_line + 1 == self.content_height {
                if !self.sidebar_hidden {
                    let tree_track = self.tree_width.max(1);
                    out.push_str(&self.render_hscroll_bar(1, row_no, tree_track, self.tree_text_width(), self.tree_max_visual, self.tree_h_offset));
                }
                let x = self.editor_start_col();
                let track = self.cols.saturating_sub(x.saturating_sub(1)).max(1);
                out.push_str(&self.render_hscroll_bar(x, row_no, track, self.editor_text_width(), self.editor_max_visual, tab.col_offset));
                continue;
            }
            if !self.sidebar_hidden {
                out.push_str(&self.render_tree_line(screen_line));
            }
            let line_no = visible.0 + screen_line;
            let row_bg = editor_row_bg(syntax, line_no);
            if screen_line < text_rows && line_no < tab.lines.len() {
                let gutter_text = format!("{:>width$} ", line_no + 1, width = gutter.saturating_sub(1));
                out.push_str(&format!(
                    "\x1b[{row_no};{editor_start}H{BIDI_LRI}{}{}\x1b[0m{BIDI_PDI}",
                    ansi_style(Some(GUTTER), Some(row_bg), false, true, false),
                    fit_plain(&gutter_text, gutter)
                ));
                let line = &tab.lines[line_no];
                let rendered = self.render_editor_line(line, line_no, syntax, text_width);
                out.push_str(&rendered);
            } else {
                // `~` is one column. The fill stops on the last content column
                // so a short buffer cannot wrap onto the next row's tree.
                let reserve = usize::from(self.show_editor_vscroll);
                let fill = self.cols.saturating_sub(reserve).saturating_sub(editor_start);
                out.push_str(&format!(
                    "\x1b[{row_no};{editor_start}H{BIDI_LRI}{}~{}{}{BIDI_PDI}",
                    ansi_style(Some(GUTTER), Some(row_bg), false, true, false),
                    ansi_style(Some(FG), Some(row_bg), false, false, false),
                    " ".repeat(fill)
                ));
                out.push_str(reset_fg_bg());
            }
        }
        out.push_str(&self.render_vscroll_bars());
        out
    }

    fn visible_line_range(&self) -> (usize, usize) {
        let tab = self.tab();
        let start = min(tab.row_offset, tab.lines.len().saturating_sub(1));
        let end = min(tab.lines.len(), start + self.editor_view_rows());
        (start, end)
    }

    /// Soft-wrapped content: each file line folds into `ceil(visual/width)`
    /// screen rows. The first segment shows the line number; continuations
    /// show a blank gutter. `row_offset` is still a file line.
    fn render_content_wrapped(&self, editor_start: usize, gutter: usize, text_width: usize, syntax: SyntaxMode) -> String {
        let mut out = String::new();
        let tab = self.tab();
        let text_rows = self.editor_view_rows();
        // Collect (file_line, seg_index, seg_start, seg_end) for the viewport.
        let mut rows: Vec<(usize, usize, usize, usize)> = Vec::new();
        let mut file_line = min(tab.row_offset, tab.lines.len().saturating_sub(1));
        while rows.len() < text_rows && file_line < tab.lines.len() {
            for (seg_idx, (s, e)) in wrap_segments(&tab.lines[file_line], text_width.max(1)).iter().enumerate() {
                if rows.len() >= text_rows {
                    break;
                }
                rows.push((file_line, seg_idx, *s, *e));
            }
            file_line += 1;
        }
        for screen_line in 0..self.content_height {
            let row_no = screen_line + 4;
            out.push_str(&format!("\x1b[{row_no};1H{BIDI_LRM}"));
            if self.show_hscroll && screen_line + 1 == self.content_height {
                if !self.sidebar_hidden {
                    let tree_track = self.tree_width.max(1);
                    out.push_str(&self.render_hscroll_bar(1, row_no, tree_track, self.tree_text_width(), self.tree_max_visual, self.tree_h_offset));
                }
                let x = self.editor_start_col();
                let track = self.cols.saturating_sub(x.saturating_sub(1)).max(1);
                out.push_str(&self.render_hscroll_bar(x, row_no, track, self.editor_text_width(), self.editor_max_visual, tab.col_offset));
                continue;
            }
            if !self.sidebar_hidden {
                out.push_str(&self.render_tree_line(screen_line));
            }
            if screen_line < text_rows {
                if let Some((line_no, seg_idx, s, e)) = rows.get(screen_line) {
                    let row_bg = editor_row_bg(syntax, *line_no);
                    let gutter_text = if *seg_idx == 0 {
                        format!("{:>width$} ", line_no + 1, width = gutter.saturating_sub(1))
                    } else {
                        " ".repeat(gutter)
                    };
                    out.push_str(&format!(
                        "\x1b[{row_no};{editor_start}H{BIDI_LRI}{}{}\x1b[0m{BIDI_PDI}",
                        ansi_style(Some(GUTTER), Some(row_bg), false, true, false),
                        fit_plain(&gutter_text, gutter)
                    ));
                    let line = &tab.lines[*line_no];
                    out.push_str(&self.render_editor_slice(line, *line_no, syntax, text_width, *s, *e));
                    continue;
                }
            }
            let line_no = tab.lines.len();
            let row_bg = editor_row_bg(syntax, line_no);
            let reserve = usize::from(self.show_editor_vscroll);
            let fill = self.cols.saturating_sub(reserve).saturating_sub(editor_start);
            out.push_str(&format!(
                "\x1b[{row_no};{editor_start}H{BIDI_LRI}{}~{}{}{BIDI_PDI}",
                ansi_style(Some(GUTTER), Some(row_bg), false, true, false),
                ansi_style(Some(FG), Some(row_bg), false, false, false),
                " ".repeat(fill)
            ));
            out.push_str(reset_fg_bg());
        }
        out.push_str(&self.render_vscroll_bars());
        out
    }

    fn editor_view_rows(&self) -> usize {
        let h = self.content_height.max(1);
        if self.show_hscroll { h.saturating_sub(1).max(1) } else { h }
    }

    fn line_number_gutter_width(&self) -> usize {
        let digits = self.tab().lines.len().max(1).to_string().len();
        max(4, digits + 2)
    }

    fn editor_start_col(&self) -> usize {
        if self.sidebar_hidden { 1 } else { self.tree_width + 1 }
    }

    fn editor_text_width(&self) -> usize {
        let start = self.editor_start_col();
        let reserve = usize::from(self.show_editor_vscroll);
        self.cols.saturating_sub(start + self.line_number_gutter_width() + reserve).saturating_add(1).max(1)
    }

    fn tree_text_width(&self) -> usize {
        let width = self.tree_width.max(1);
        if self.show_tree_vscroll { width.saturating_sub(1).max(1) } else { width }
    }

    fn tree_view_rows(&self) -> usize {
        let rows = self.editor_view_rows();
        if self.sidebar_hidden { rows.max(1) } else { rows.saturating_add(1).max(1) }
    }

    fn render_tree_tabbar_line(&self) -> String {
        self.render_tree_row(tree_row_index(self.tree_scroll, 3), self.tree_width.max(1), None)
    }

    fn render_tree_line(&self, screen_line: usize) -> String {
        let row_idx = tree_row_index(self.tree_scroll, screen_line + 4);
        let shortcut = if self.content_height >= 4 && screen_line + 3 >= self.content_height {
            self.sidebar_shortcut_lines().get(screen_line + 3 - self.content_height).cloned()
        } else {
            None
        };
        self.render_tree_row(row_idx, self.tree_text_width(), shortcut.as_deref())
    }

    fn render_tree_row(&self, row_idx: usize, width: usize, shortcut: Option<&str>) -> String {
        let mut text = String::new();
        if let Some(row) = self.tree_rows.get(row_idx) {
            let prefix = if row.is_dir {
                if self.expanded.contains(&row.path) { "▾ " } else { "▸ " }
            } else { "  " };
            let indent = "  ".repeat(row.depth);
            text = format!("{indent}{prefix}{}", row.name);
            text = shift_visual(&text, self.tree_h_offset);
        } else if let Some(shortcut) = shortcut {
            text = shortcut.to_string();
        }
        let selected = row_idx == self.tree_index && row_idx < self.tree_rows.len() && self.focus == Focus::Tree;
        let style = if selected {
            ansi_style(Some(BG_DARK), Some(ACCENT), true, false, false)
        } else if row_idx < self.tree_rows.len() {
            let row = &self.tree_rows[row_idx];
            let is_open = !row.is_dir && self.tab().path.as_ref() == Some(&row.path);
            if is_open {
                ansi_style(Some(FG), Some(BG_HIGHLIGHT), true, false, false)
            } else {
                ansi_style(Some(plugins::tree_color(&row.path, row.is_dir)), Some(BG_DARK), row.is_dir, false, false)
            }
        } else {
            ansi_style(Some(FG_DARK), Some(BG_DARK), false, false, false)
        };
        format!("{BIDI_LRI}{style}{}\x1b[0m{BIDI_PDI}", fit_plain(&text, width))
    }

    fn sidebar_shortcut_lines(&self) -> Vec<String> {
        if self.tree_width < 18 {
            vec!["Enter open".to_string(), "N file  R rename".to_string(), "Del delete".to_string()]
        } else {
            vec![
                "Enter open/fold".to_string(),
                "N file  Shift+N folder".to_string(),
                "R rename  Del delete".to_string(),
                "+/- tree width".to_string(),
            ]
        }
    }

    fn render_editor_line(&self, line: &str, line_no: usize, syntax: SyntaxMode, width: usize) -> String {
        let tab = self.tab();
        let start = if self.word_wrap { 0 } else { byte_at_visual(line, tab.col_offset) };
        self.render_editor_slice(line, line_no, syntax, width, start, line.len())
    }

    fn render_editor_slice(&self, line: &str, line_no: usize, syntax: SyntaxMode, width: usize, rs: usize, re: usize) -> String {
        let rs = clamp_char_boundary(line, min(rs, line.len()));
        let re = clamp_char_boundary(line, min(re.max(rs), line.len()));
        let mut out = String::new();
        out.push_str(if self.rtl { BIDI_RLI } else { BIDI_FSI });
        let segs = highlight_segments(line, syntax);
        let sel = self.selection_range();
        let row_bg = editor_row_bg(syntax, line_no);
        // Collect cells first so RTL can right-align (pad on the left).
        let mut cells: Vec<(String, &str, bool, bool)> = Vec::new();
        let mut find_at = self.find_highlights.partition_point(|(_, end)| end.line < line_no || (end.line == line_no && end.col <= rs));
        let mut byte_i = rs;
        let mut used = 0usize;
        while byte_i < re {
            let ch = next_char(line, byte_i);
            let next_i = byte_i + ch.len();
            let rendered = display_cell(ch);
            let cell_w = visual_width(&rendered);
            if used + cell_w > width { break; }
            let selected = sel.map(|(a, b)| range_overlaps_selection(line_no, byte_i, next_i, a, b)).unwrap_or(false);
            while self.find_highlights.get(find_at).is_some_and(|(_, end)| end.line == line_no && end.col <= byte_i) {
                find_at += 1;
            }
            let matching = self.find_highlights.get(find_at).is_some_and(|&(a, b)| range_overlaps_selection(line_no, byte_i, next_i, a, b));
            let fg = color_at(&segs, byte_i).unwrap_or(FG);
            cells.push((rendered, fg, selected, matching));
            used += cell_w;
            byte_i = next_i;
        }
        if self.rtl && used < width {
            out.push_str(&ansi_style(Some(FG), Some(row_bg), false, false, false));
            out.push_str(&" ".repeat(width - used));
        }
        for (rendered, fg, selected, matching) in &cells {
            if *selected {
                out.push_str(&ansi_style(Some(BG_DARK), Some(ACCENT), false, false, false));
            } else if *matching {
                out.push_str(&ansi_style(Some(BG_DARK), Some(YELLOW), false, false, false));
            } else {
                out.push_str(&ansi_style(Some(fg), Some(row_bg), false, false, false));
            }
            out.push_str(rendered);
        }
        if !self.rtl && used < width {
            out.push_str(&ansi_style(Some(FG), Some(row_bg), false, false, false));
            out.push_str(&" ".repeat(width - used));
        }
        out.push_str("\x1b[0m");
        out.push_str(BIDI_PDI);
        out
    }

    fn render_status_line(&mut self) -> String {
        if self.words_due() {
            self.word_stats = Some((self.tab().id.clone(), self.tab().revision, word_count(&self.tab().lines)));
        }
        let tab = self.tab();
        let path = tab.path.as_ref().map(|p| relative_path(&self.root, p)).unwrap_or_else(|| tab.name.clone());
        let path = escape_control(&path);
        let syntax_label = if tab.syntax_mode.is_some() { format!("{} manual", tab.syntax().label()) } else { tab.syntax().label().to_string() };
        let tree_label = if self.sidebar_hidden { "tree hidden" } else { "tree shown" };
        let large = if tab.large_file { "  LARGE" } else { "" };
        let line = tab.lines.get(tab.cursor.line).map(String::as_str).unwrap_or("");
        let words = self.word_stats.as_ref().filter(|(id, rev, _)| id == &tab.id && *rev == tab.revision).map(|(_, _, n)| *n);
        let stats = format!("Ln {}, Col {}  Lines {}  Words {}{}", tab.cursor.line + 1, visual_at_byte(line, tab.cursor.col) + 1, tab.lines.len(), words.map_or_else(|| "…".into(), |n| n.to_string()), large);
        // One chip per item, all from the Tokyo Night palette (dark text on
        // bright chips, light text on dark ones). State color follows content.
        let mut chips: Vec<(String, &str, &str, bool)> = vec![
            (format!(" {path} "), FG, BG_FLOAT, false),
        ];
        if tab.modified {
            chips.push((" modified ".to_string(), BG_DARK, ORANGE, true));
        }
        if tab.conflict {
            chips.push((" disk changed ".to_string(), BG_DARK, RED, true));
        } else if tab.read_only {
            chips.push((" read-only ".to_string(), BG_DARK, ORANGE, true));
        }
        chips.push((format!(" {syntax_label} "), BG_DARK, PURPLE, true));
        chips.push((format!(" {tree_label} "), BG_DARK, CYAN, false));
        if self.word_wrap {
            chips.push((" wrap ".to_string(), BG_DARK, GREEN, true));
        }
        if self.rtl {
            chips.push((" rtl ".to_string(), BG_DARK, YELLOW, true));
        }
        chips.push((
            if self.autosave { " autosave:on " } else { " autosave:off " }.to_string(),
            if self.autosave { BG_DARK } else { BG_FLOAT },
            if self.autosave { GREEN } else { FG_DARK },
            self.autosave,
        ));
        let indent = if self.indent_with_spaces() { format!(" spaces:{} ", self.indent_text().len()) } else { " tabs ".into() };
        chips.push((indent, BG_DARK, CYAN, false));
        let base = ansi_style(Some(FG), Some(BG_HIGHLIGHT), false, false, false);
        // Keep a slice of the bar for the message. Drop the tree chip, then the
        // syntax chip, when a narrow terminal would otherwise hide "Saved" / "Copied".
        let msg_reserve = if self.message.is_empty() { 0 } else { min(24, self.cols / 3).max(8).min(self.cols) };
        let mut stats_text = format!(" {stats} ");
        let compact_stats_text = format!(" Ln {} Col {} ", tab.cursor.line + 1, visual_at_byte(line, tab.cursor.col) + 1);
        let line_stats_text = format!(" Ln {} ", tab.cursor.line + 1);
        let mut stats_compaction = 0;
        let mut left_w = chip_row_width(&chips);
        while !chips.is_empty() && left_w + visual_width(&stats_text) + msg_reserve + 2 > self.cols {
            let removable = if chips.len() > 2 {
                chips
                    .iter()
                    .enumerate()
                    .skip(1)
                    .rev()
                    .find(|(_, (text, _, _, _))| status_chip_action(text).is_none())
                    .map(|(index, _)| index)
            } else {
                None
            };
            if let Some(removable) = removable {
                chips.remove(removable);
            } else if stats_compaction == 0 {
                stats_text = compact_stats_text.clone();
                stats_compaction = 1;
            } else if stats_compaction == 1 {
                stats_text = line_stats_text.clone();
                stats_compaction = 2;
            } else if chips.len() > 1 {
                chips.pop();
            } else {
                let chip_budget = self.cols.saturating_sub(visual_width(&stats_text) + msg_reserve + 2);
                chips[0].0 = status_path_chip(&path, chip_budget);
                break;
            }
            left_w = chip_row_width(&chips);
            if left_w + visual_width(&stats_text) + msg_reserve + 2 <= self.cols {
                break;
            }
        }
        let mut left = String::new();
        left_w = 0;
        let mut autosave_hitbox = None;
        let mut indent_hitbox = None;
        let mut tree_hitbox = None;
        let mut chip_col = 1usize;
        for (i, (text, fg, bg, bold)) in chips.iter().enumerate() {
            if i > 0 {
                left.push_str(&format!("{base} "));
                left_w += 1;
                chip_col += 1;
            }
            left.push_str(&format!("{}{text}\x1b[0m", ansi_style(Some(*fg), Some(*bg), *bold, false, false)));
            let chip_width = visual_width(text);
            left_w += chip_width;
            let hitbox = (chip_col, chip_col + chip_width.saturating_sub(1));
            match status_chip_action(text) {
                Some(StatusClickAction::ToggleAutosave) => autosave_hitbox = Some(hitbox),
                Some(StatusClickAction::ToggleIndent) => indent_hitbox = Some(hitbox),
                Some(StatusClickAction::ToggleTree) => tree_hitbox = Some(hitbox),
                None => {}
            }
            chip_col += chip_width;
        }
        let stats_w = visual_width(&stats_text);
        let stats_rendered = format!("{}{stats_text}\x1b[0m", ansi_style(Some(BG_DARK), Some(YELLOW), true, false, false));
        // Fresh messages blink for 750ms (~250ms phases): red on errors, light blue otherwise.
        let blink_on = match self.status_flash_until {
            Some(t) => {
                let remaining = t.saturating_duration_since(Instant::now()).as_millis().min(750);
                remaining > 0 && (750 - remaining) / 250 % 2 == 0
            }
            None => false,
        };
        let alert = if self.rendered_message_is_error { RED } else { CYAN };
        let msg_style = if blink_on {
            ansi_style(Some(BG_DARK), Some(alert), true, false, false)
        } else {
            base.clone()
        };
        // Message takes whatever is left; chips always fit via fit_ansi below.
        let msg_w = self.cols.saturating_sub(left_w + stats_w + 2);
        let mut line = format!("{base}{left}{base} ");
        if msg_w > 0 {
            line.push_str(&format!("{msg_style}{}\x1b[0m", fit_plain(&format!("{} ", self.message), msg_w)));
        }
        line.push_str(&format!("{base} {stats_rendered}"));
        let rendered = format!("\x1b[{};1H{}\x1b[0m", self.status_line, fit_ansi(&line, self.cols));
        self.autosave_hitbox = autosave_hitbox.filter(|(_, end)| *end <= self.cols);
        self.indent_hitbox = indent_hitbox.filter(|(_, end)| *end <= self.cols);
        self.tree_hitbox = tree_hitbox.filter(|(_, end)| *end <= self.cols);
        rendered
    }

    fn cursor_screen_position(&self) -> Option<(usize, usize)> {
        // The sidebar selection is the highlight. A hardware caret there blinks
        // on the first cell of the row, so the tree draws none.
        if self.focus == Focus::Tree || self.is_hidden_initial_tab(self.tab_index, self.tab()) {
            return None;
        }
        let tab = self.tab();
        let width = self.editor_text_width().max(1);
        let text_first = self.editor_start_col() + self.line_number_gutter_width();
        if self.word_wrap {
            let view = self.editor_view_rows();
            // Display row of the cursor measured from `row_offset`.
            let start = min(tab.row_offset, tab.lines.len().saturating_sub(1));
            if tab.cursor.line < start {
                return None;
            }
            let mut disp: usize = 0;
            for ln in start..tab.cursor.line {
                disp = disp.saturating_add(wrap_segments(&tab.lines[ln], width).len());
                if disp >= view {
                    return None;
                }
            }
            let line = tab.lines.get(tab.cursor.line).map(String::as_str).unwrap_or("");
            let segs = wrap_segments(line, width);
            let seg_idx = wrap_segment_index(&segs, min(tab.cursor.col, line.len()));
            let row = 4 + disp + seg_idx;
            if disp + seg_idx >= view {
                return None;
            }
            let (s, _) = segs[seg_idx];
            let seg_vis_start = visual_at_byte(line, s);
            let cur_vis = visual_at_byte(line, min(tab.cursor.col, line.len()));
            let off = cur_vis.saturating_sub(seg_vis_start);
            let seg_vis_len = visual_at_byte(line, segs[seg_idx].1).saturating_sub(seg_vis_start);
            if off > seg_vis_len || off >= width {
                return None;
            }
            let col = if self.rtl {
                text_first + width.saturating_sub(1).saturating_sub(off.min(width.saturating_sub(1)))
            } else {
                text_first + off
            };
            return Some((max(1, min(self.rows, row)), max(1, min(self.cols, col))));
        }
        let view = self.editor_view_rows();
        if tab.cursor.line < tab.row_offset || tab.cursor.line >= tab.row_offset + view {
            return None;
        }
        let row = 4 + tab.cursor.line - tab.row_offset;
        let line = tab.lines.get(tab.cursor.line).map(String::as_str).unwrap_or("");
        let cur_vis = visual_at_byte(line, tab.cursor.col);
        let base_vis = visual_at_byte(line, byte_at_visual(line, tab.col_offset));
        if cur_vis < base_vis || cur_vis.saturating_sub(base_vis) >= width {
            // At or past the right edge: hidden until the viewport follows.
            if cur_vis.saturating_sub(base_vis) >= width {
                return None;
            }
            return None;
        }
        let visual = cur_vis - base_vis;
        let col = if self.rtl {
            text_first + width.saturating_sub(1).saturating_sub(visual.min(width.saturating_sub(1)))
        } else {
            text_first + visual
        };
        Some((max(1, min(self.rows, row)), max(1, min(self.cols, col))))
    }

    fn render_welcome_screen(&mut self) -> io::Result<()> {
        // The dialog is built before `present_overlay` paints. Size must already
        // be the real terminal, or the box is placed for the 80×24 default.
        self.read_terminal_size();
        let dialog = self.welcome_dialog();
        self.present_overlay(&dialog, true)
    }

    fn welcome_dialog(&self) -> String {
        // On a compact terminal, keep the instructions visible instead of
        // letting the five-row logo consume the entire popup body.
        if self.cols < 64 || self.rows < 18 {
            let lines = vec![
                "  Terminal text editor".to_string(),
                "  Keyboard + mouse ready".to_string(),
                format!("  Version: {}", env!("CARGO_PKG_VERSION")),
                "  Ctrl+K: shortcuts".to_string(),
                "  Any key to continue".to_string(),
            ];
            return self.popup_box(" Welcome ", &lines, &[], &[0], &[]);
        }
        let hint = "  Ctrl+K for all shortcuts (searchable) ".to_string();
        let tagline = "  The TUI text editor you've always wanted".to_string();
        let version = format!("  Version: {}", env!("CARGO_PKG_VERSION"));
        let lines = vec![
            String::new(),
            tagline.clone(),
            String::new(),
            "  A ridiculously fast, lightweight & sane terminal text editor built in Rust. Batteries included.".to_string(),
            "  Keyboard-first but mouse-supported, zero-configuration, and designed to stay out of your way".to_string(),
            "  A perfect alternative to Vim and Nano".to_string(),
            "  With more than 150 language/syntax support.".to_string(),
            String::new(),
            version.clone(),
            String::new(),
            hint.clone(),
            String::new(),
            "  Press any key to continue ...".to_string(),
        ];
        let hint_idx = lines.iter().position(|l| *l == hint).unwrap_or(0);
        let tag_idx = lines.iter().position(|l| *l == tagline).unwrap_or(0);
        self.popup_box(" Welcome ", &lines, &[hint_idx], &[tag_idx], &welcome_logo())
    }

    fn author_dialog(&self) -> String {
        let lines = vec![
            "  az".to_string(),
            "  Made by Araz Gray".to_string(),
            "  arazgray.com".to_string(),
            "  hi@arazgray.com".to_string(),
            "  Press any key to close".to_string(),
        ];
        self.popup_box(" Author ", &lines, &[], &[0], &[])
    }

    fn show_author_dialog(&mut self) {
        self.read_terminal_size();
        let dialog = self.author_dialog();
        if self.present_overlay(&dialog, true).is_err() {
            return;
        }
        let _ = self.read_key_blocking();
    }

    /// An explicit update action: a real choice, not a command to retype.
    /// Enter/`1` runs the installer and offers restart; Esc/`2`/click-away
    /// keeps editing. Never routes menu keys through global shortcuts.
    fn update_flow(&mut self, remote: &str) {
        let title = format!(" Update available: {remote} (you have {}) ", env!("CARGO_PKG_VERSION"));
        let items = vec!["Update and restart".to_string(), "Later".to_string()];
        match self.centered_menu(&title, &items) {
            Some(0) => self.finish_update(remote),
            _ => {}
        }
    }

    /// Centered single-choice menu reusing the context-menu loop (keyboard,
    /// mouse click, click-away cancel) instead of new hit-testing.
    fn centered_menu(&mut self, title: &str, items: &[String]) -> Option<usize> {
        self.read_terminal_size();
        let max_w = items.iter().map(|s| visual_width(s)).max().unwrap_or(0).max(visual_width(title)) + 4;
        let width = min(max_w + 6, self.cols.saturating_sub(2)).max(12);
        let height = min(items.len() + 4, self.rows.saturating_sub(1)).max(5);
        let (sc, sr) = centered_box(self.cols, self.rows, width, height);
        self.context_menu(title, items, sc, sr)
    }

    fn finish_update(&mut self, remote: &str) {
        match self.run_updater(remote) {
            Ok(()) => {
                let title = format!(" Updated {} → {} ", env!("CARGO_PKG_VERSION"), remote);
                let items = vec!["Restart now".to_string(), "Stay in editor".to_string()];
                match self.centered_menu(&title, &items) {
                    Some(0) => self.restart_now(),
                    _ => {
                        self.message = format!("Updated to {remote} — restart az to use it");
                    }
                }
            }
            Err(msg) => {
                self.message = format!("Update failed: {msg}");
                self.message_is_error = true;
                let _ = self.centered_menu(" Update failed ", &["OK".to_string()]);
            }
        }
    }

    /// Palette command: run the update check on demand. An explicit request
    /// beats the `AZ_NO_UPDATE_CHECK` startup opt-out. Shows the update
    /// dialog when a newer release exists, otherwise a status note.
    fn check_for_update_now(&mut self) {
        if let Some(remote) = self.update_available.clone() {
            self.update_flow(&remote);
        } else {
            self.start_update_check(true);
        }
    }

    fn start_update_check(&mut self, explicit: bool) {
        if !explicit && env::var_os("AZ_NO_UPDATE_CHECK").is_some() { return; }
        if explicit { self.message = "Checking for updates…".into(); }
        if let Some((_, want_feedback)) = self.update_check.as_mut() {
            *want_feedback |= explicit;
            return;
        }
        if !explicit {
            let age_limit = Duration::from_secs(24 * 60 * 60);
            let cache = self.state_dir().join("update-cache");
            if fs::metadata(&cache).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < age_limit) {
                if let Ok(contents) = fs::read_to_string(cache) {
                    if let Some(version) = parse_remote_version(&contents) {
                        self.remember_update(&version);
                        return;
                    }
                }
            }
        }
        match Command::new("curl")
            .args(["-fsSL", "--max-time", "5", "--max-filesize", "4096", UPDATE_CHECK_URL])
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
            Ok(child) => self.update_check = Some((child, explicit)),
            Err(err) if explicit => { self.message = format!("Update check failed: {err}"); self.message_is_error = true; }
            Err(_) => {}
        }
    }

    fn remember_update(&mut self, remote: &str) -> bool {
        if is_newer_version(remote, env!("CARGO_PKG_VERSION")) {
            self.update_available = Some(remote.to_string());
            self.message = format!("az {remote} available — Alt+U to review");
            true
        } else { false }
    }

    fn poll_update_check(&mut self) -> bool {
        let Some((child, _)) = self.update_check.as_mut() else { return false; };
        if matches!(child.try_wait(), Ok(None)) { return false; }
        let (child, explicit) = self.update_check.take().unwrap();
        let version = child.wait_with_output().ok().filter(|o| o.status.success())
            .and_then(|o| parse_remote_version(&String::from_utf8_lossy(&o.stdout)));
        if let Some(remote) = version {
            let _ = atomic_write_file(&self.state_dir().join("update-cache"), format!("[package]\nversion = \"{remote}\"\n").as_bytes());
            if self.remember_update(&remote) {
                if explicit { self.update_flow(&remote); }
                return true;
            }
            if explicit { self.message = format!("az {} is up to date", env!("CARGO_PKG_VERSION")); }
        } else if explicit {
            self.message = "Update check failed (offline?)".to_string();
            self.message_is_error = true;
        }
        explicit
    }
    /// Run the installer outside raw mode so progress and sudo prompts show.
    /// Raw mode is restored before returning; stale typeahead is dropped.
    fn run_updater(&mut self, remote: &str) -> Result<(), String> {
        let curl_ok = Command::new("curl")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !curl_ok {
            return Err("curl not found — run the installer command manually".to_string());
        }
        let _ = self.cleanup();
        println!("Updating az to {remote}...\r");
        let status = Command::new("sh").arg("-c").arg(UPDATE_INSTALL_CMD).status();
        self.pending_input.clear();
        let _ = self.enable_raw_mode();
        match status {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(format!("installer exited ({})", s.code().map(|c| c.to_string()).unwrap_or_else(|| "?".to_string()))),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Binary to exec for `Restart now`: the live file while it still exists,
    /// the reinstalled path once an update has replaced the running inode, else
    /// the first `az` on PATH, else a bare `az` for PATH resolution at spawn.
    /// `current_exe()` reads `/proc/self/exe` on Linux, which becomes
    /// `/path/az (deleted)` after dpkg/`rm -f`+`cp` swaps the file — spawning
    /// that literal path fails with `No such file or directory (os error 2)`.
    fn restart_exe() -> PathBuf {
        if let Ok(exe) = env::current_exe() {
            if exe.exists() {
                return exe;
            }
            let stripped = Self::strip_deleted_suffix(&exe);
            if stripped.exists() {
                return stripped;
            }
        }
        if let Some(found) = env::split_paths(&env::var("PATH").unwrap_or_default())
            .map(|dir| dir.join("az"))
            .find(|p| p.is_file())
        {
            return found;
        }
        PathBuf::from("az")
    }

    /// Drop Linux's ` (deleted)` marker from a `/proc/self/exe` path so the
    /// reinstalled file at the original location can be used.
    fn strip_deleted_suffix(path: &Path) -> PathBuf {
        let s = path.to_string_lossy();
        if let Some(stripped) = s.strip_suffix(" (deleted)") {
            PathBuf::from(stripped)
        } else {
            path.to_path_buf()
        }
}

    /// Replace this process with a fresh one (cleanup saved the session, so
    /// tabs restore). Only returns when the new process cannot start.
    fn restart_now(&mut self) {
        let exe = Self::restart_exe();
        let args: Vec<String> = env::args().skip(1).collect();
        let _ = self.cleanup();
        match Command::new(&exe).args(&args).status() {
            Ok(s) => std::process::exit(s.code().unwrap_or(0)),
            Err(e) => {
                let _ = self.enable_raw_mode();
                self.pending_input.clear();
                self.message = format!("Restart failed ({e}) — continuing");
                self.message_is_error = true;
            }
        }
    }

    fn popup_box(&self, title: &str, lines: &[String], highlight_lines: &[usize], accent_lines: &[usize], logo: &[(String, usize)]) -> String {
        let content_w = lines.iter().map(|l| visual_width(l)).max().unwrap_or(20);
        let logo_w = logo.iter().map(|(_, w)| *w).max().unwrap_or(0);
        let need = max(56, max(content_w, max(logo_w, visual_width(title))) + 4);
        let width = min(self.cols.saturating_sub(2), need).max(20.min(self.cols));
        let max_h = self.rows.saturating_sub(1).max(4);
        let mut height = logo.len() + lines.len() + 4;
        if height > max_h {
            height = max_h;
        }
        let (start_col, start_row) = centered_box(self.cols, self.rows, width, height);
        let inner = width.saturating_sub(2);
        let inner_rows = height.saturating_sub(2);
        let border = dialog_border();
        let title_style = dialog_title();
        let body = dialog_body();
        let selected = dialog_selected();
        let mut out = String::new();
        out.push_str("\x1b[?25l");
        out.push_str(&format!("\x1b[{start_row};{start_col}H{border}╔{}╗\x1b[0m", "═".repeat(inner)));
        out.push_str(&format!(
            "\x1b[{};{start_col}H{border}║\x1b[0m{BIDI_LRI}{title_style}{}\x1b[0m{BIDI_PDI}{border}║\x1b[0m",
            start_row + 1,
            fit_plain(title, inner)
        ));
        if inner_rows > 1 {
            out.push_str(&format!("\x1b[{};{start_col}H{border}╠{}╣\x1b[0m", start_row + 2, "═".repeat(inner)));
        }
        let mut slot = 2usize;
        for (styled, w) in logo {
            if slot >= inner_rows {
                break;
            }
            let row = start_row + 1 + slot;
            slot += 1;
            let left = inner.saturating_sub(*w) / 2;
            let right = inner.saturating_sub(left + *w);
            out.push_str(&format!(
                "\x1b[{row};{start_col}H{border}║\x1b[0m{BIDI_LRI}{body}{}{styled}{body}{}\x1b[0m{BIDI_PDI}{border}║\x1b[0m",
                " ".repeat(left),
                " ".repeat(right)
            ));
        }
        let mut line_i = 0usize;
        while slot < inner_rows {
            let row = start_row + 1 + slot;
            let raw = lines.get(line_i).map(String::as_str).unwrap_or("");
            let style = if line_i < lines.len() && accent_lines.contains(&line_i) {
                &title_style
            } else if line_i < lines.len() && highlight_lines.contains(&line_i) {
                &selected
            } else {
                &body
            };
            out.push_str(&format!("\x1b[{row};{start_col}H{border}║\x1b[0m{BIDI_LRI}{style}{}\x1b[0m{BIDI_PDI}{border}║\x1b[0m", fit_plain(raw, inner)));
            slot += 1;
            line_i += 1;
        }
        out.push_str(&format!("\x1b[{};{start_col}H{border}╚{}╝\x1b[0m", start_row + height - 1, "═".repeat(inner)));
        out
    }

    fn refresh_tree(&mut self) {
        if !self.needs_tree_refresh && !self.tree_rows.is_empty() { return; }
        self.tree_rows.clear();
        self.add_tree_rows(self.root.clone(), 0, &workspace::Ignore::parent_rules(&self.root, &self.root));
        if self.tree_rows.is_empty() {
            let name = self.root.file_name().and_then(OsStr::to_str).unwrap_or("/").to_string();
            self.tree_rows.push(TreeRow { path: self.root.clone(), is_dir: true, depth: 0, name });
        }
        self.tree_index = min(self.tree_index, self.tree_rows.len().saturating_sub(1));
        self.needs_tree_refresh = false;
    }

    fn add_tree_rows(&mut self, dir: PathBuf, depth: usize, parents: &workspace::Ignore) {
        let name = if depth == 0 {
            dir.file_name().and_then(OsStr::to_str).unwrap_or_else(|| dir.to_str().unwrap_or("/")).to_string()
        } else {
            dir.file_name().and_then(OsStr::to_str).unwrap_or("?").to_string()
        };
        self.tree_rows.push(TreeRow { path: dir.clone(), is_dir: true, depth, name });
        if !self.expanded.contains(&dir) { return; }
        let Ok(read) = fs::read_dir(&dir) else { return; };
        let rules = parents.enter(&dir);
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for entry in read.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue; };
            if rules.hides(&path, kind.is_dir(), self.include_ignored) { continue; }
            if kind.is_dir() { dirs.push(path); }
            else if kind.is_file() || (kind.is_symlink() && path.is_file()) { files.push(path); }
        }
        dirs.sort_by_key(|p| p.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default());
        files.sort_by_key(|p| p.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default());
        for p in dirs { self.add_tree_rows(p, depth + 1, &rules); }
        for p in files {
            let name = p.file_name().and_then(OsStr::to_str).unwrap_or("?").to_string();
            self.tree_rows.push(TreeRow { path: p, is_dir: false, depth: depth + 1, name });
        }
    }

    fn update_tree_width(&mut self) {
        if self.sidebar_hidden {
            self.tree_width = 0;
            return;
        }
        let mut width = self.base_tree_width;
        let visible_end = min(self.tree_rows.len(), self.tree_scroll + self.tree_view_rows());
        for row in &self.tree_rows[self.tree_scroll..visible_end] {
            width = max(width, min(44, row.depth * 2 + row.name.len() + 4));
        }
        self.tree_width = min(width, self.cols / 2).max(18);
    }

    fn ensure_tree_visible(&mut self) {
        let height = self.tree_view_rows();
        let max_scroll = self.tree_rows.len().saturating_sub(height);
        if self.follow_tree {
            if self.tree_index < self.tree_scroll {
                self.tree_scroll = self.tree_index;
            } else if self.tree_index >= self.tree_scroll + height {
                self.tree_scroll = self.tree_index.saturating_sub(height.saturating_sub(1));
            }
        }
        self.tree_scroll = min(self.tree_scroll, max_scroll);
    }

    fn ensure_editor_visible(&mut self) {
        let height = max(1, self.editor_view_rows());
        let width = max(1, self.editor_text_width());
        let follow = self.follow_cursor;
        let max_visual = self.editor_max_visual;
        let wrap = self.word_wrap;
        // Clamp cursor first so display math below cannot go out of bounds.
        {
            let tab = self.tab_mut();
            tab.cursor.line = min(tab.cursor.line, tab.lines.len().saturating_sub(1));
            tab.cursor.col = clamp_char_boundary(&tab.lines[tab.cursor.line], min(tab.cursor.col, tab.lines[tab.cursor.line].len()));
        }
        if wrap {
            // `col_offset` stays 0: wrapping never scrolls horizontally.
            self.tab_mut().col_offset = 0;
            if follow {
                // Advance `row_offset` until the cursor's display row fits.
                loop {
                    let start = min(self.tab().row_offset, self.tab().lines.len().saturating_sub(1));
                    let cursor_line = self.tab().cursor.line;
                    if cursor_line < start {
                        self.tab_mut().row_offset = cursor_line;
                        continue;
                    }
                    let mut disp: usize = 0;
                    for ln in start..cursor_line {
                        disp = disp.saturating_add(wrap_segments(&self.tab().lines[ln], width).len());
                    }
                    let cursor_segs = wrap_segments(&self.tab().lines[cursor_line], width).len();
                    let seg_idx = wrap_segment_index(
                        &wrap_segments(&self.tab().lines[cursor_line], width),
                        min(self.tab().cursor.col, self.tab().lines[cursor_line].len()),
                    );
                    if disp + seg_idx < height {
                        // Whole cursor line may still overflow a short viewport;
                        // keep its start visible rather than hiding the caret.
                        if disp + cursor_segs > height && start < cursor_line {
                            self.tab_mut().row_offset = min(cursor_line, start + 1);
                            continue;
                        }
                        break;
                    }
                    if start >= cursor_line {
                        break;
                    }
                    self.tab_mut().row_offset = min(cursor_line, start + 1);
                }
            } else {
                let max_row = self.tab().lines.len().saturating_sub(1);
                let ro = min(self.tab().row_offset, max_row);
                self.tab_mut().row_offset = ro;
            }
            return;
        }
        let max_row = self.tab().lines.len().saturating_sub(height);
        if follow {
            if self.tab().cursor.line < self.tab().row_offset {
                let cl = self.tab().cursor.line;
                self.tab_mut().row_offset = cl;
            } else if self.tab().cursor.line >= self.tab().row_offset + height {
                let cl = self.tab().cursor.line;
                self.tab_mut().row_offset = cl.saturating_sub(height - 1);
            }
        } else {
            let ro = min(self.tab().row_offset, max_row);
            self.tab_mut().row_offset = ro;
        }
        // `col_offset` is a visual column. One subtraction in bytes used to
        // leave the caret off-screen on tab-heavy lines (1 byte = 4 columns).
        let line = self.tab().lines[self.tab().cursor.line].clone();
        if follow {
            let cb = self.tab().cursor.col;
            self.tab_mut().col_offset = fit_visual_offset(&line, cb, width);
        }
        let max_off = max_visual.saturating_sub(width);
        let co = min(self.tab().col_offset, max_off);
        self.tab_mut().col_offset = co;
    }

    fn open_file(&mut self, path: PathBuf, announce: bool) {
        let path = absolute_path(&path, Some(&self.root));
        let canonical = fs::canonicalize(&path).ok();
        if let Some(idx) = self.tabs.iter().position(|t| t.path.as_ref() == Some(&path)
            || t.disk.as_ref().zip(canonical.as_ref()).is_some_and(|(version, target)| version.target() == target)) {
            self.tab_index = idx;
            self.focus = Focus::Editor;
            if self.compact_sidebar_restore.is_some() { self.sidebar_hidden = true; }
            self.clear_selection();
            self.track_recent(path.clone());
            if announce { self.message = format!("Opened {}", relative_path(&self.root, &path)); }
            return;
        }
        match Tab::from_path(path.clone()) {
            Ok(tab) => {
                if self.is_hidden_initial_tab(0, &self.tabs[0]) {
                    self.tabs[0] = tab;
                    self.tab_index = 0;
                    self.hide_initial_untitled = false;
                } else {
                    self.tabs.push(tab);
                    self.tab_index = self.tabs.len() - 1;
                }
                self.focus = Focus::Editor;
                if self.compact_sidebar_restore.is_some() { self.sidebar_hidden = true; }
                self.clear_selection();
                self.reveal_path_in_tree(&path);
                self.track_recent(path.clone());
                if announce { self.message = format!("Opened {}", relative_path(&self.root, &path)); }
            }
            Err(_) => self.message = "Could not open file".to_string(),
        }
    }

    fn new_tab(&mut self, visible: bool) {
        self.tabs.push(Tab::empty());
        self.tab_index = self.tabs.len() - 1;
        self.hide_initial_untitled = !visible && self.tabs.len() == 1;
        self.focus = Focus::Editor;
        self.follow_cursor = true;
        self.clear_selection();
    }

    fn close_current_tab(&mut self) {
        if !self.resolve_unsaved(" Close tab ") {
            self.message = "Close cancelled — unsaved changes kept".to_string();
            return;
        }
        let tab = self.tabs.remove(self.tab_index);
        self.delete_recovery_for_tab(&tab);
        if self.tabs.is_empty() {
            self.tabs.push(Tab::empty());
            self.hide_initial_untitled = true;
        }
        self.tab_index = min(self.tab_index, self.tabs.len().saturating_sub(1));
        self.clear_selection();
        self.message = "Tab closed".to_string();
    }

    fn save_current_tab(&mut self) {
        if !self.can_edit() { return; }
        if self.tab().path.is_none() {
            self.save_current_tab_as();
            return;
        }
        let path = self.tab().path.clone().unwrap();
        if matches!(self.write_tab_file(&path, false, None), Ok(SaveCheck::Conflict)) {
            self.disk_conflict_dialog();
        }
    }

    fn save_current_tab_as(&mut self) {
        if !self.can_edit() { return; }
        let untitled = self.tab().path.is_none();
        let default = self.tab().path.as_ref().map(|p| relative_path(&self.root, p)).unwrap_or_default();
        let label = if untitled { "Filename: " } else { "Save as: " };
        let name = self.prompt(label, &default);
        if name.trim().is_empty() {
            self.message = if untitled { "Save cancelled".to_string() } else { "Save as cancelled".to_string() };
            return;
        }
        let path = absolute_path(Path::new(name.trim()), Some(&self.root));
        if self.tab().path.as_ref() == Some(&path) {
            self.save_current_tab();
            return;
        }
        let expected = match disk::read(&path) {
            Ok((version, _)) => version,
            Err(err) => { self.save_error(err); return; }
        };
        if self.tabs.iter().enumerate().any(|(i, t)| i != self.tab_index
            && (t.path.as_ref() == Some(&path) || t.disk.as_ref().zip(expected.as_ref()).is_some_and(|(a, b)| a.target() == b.target()))) {
            self.save_error("destination is already open");
            return;
        }
        if expected.is_some() && self.centered_menu(" Destination exists ", &["Cancel".into(), "Overwrite destination".into()]) != Some(1) {
            self.message = "Save as cancelled".into();
            return;
        }
        if matches!(self.write_tab_file(&path, true, Some(expected.as_ref())), Ok(SaveCheck::Conflict)) {
            self.save_error("destination changed; try Save as again");
        }
    }

    fn save_error(&mut self, error: impl std::fmt::Display) {
        self.message = format!("Save failed: {error}");
        self.message_is_error = true;
    }

    // A supplied baseline is used only for an explicitly confirmed overwrite or
    // Save As. The normal baseline is the exact disk content last opened/saved.
    fn checked_save(&mut self, path: &Path, save_as: bool, expected: Option<Option<&disk::Version>>, allow_sudo: bool) -> io::Result<SaveCheck> {
        if self.tab().read_only {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported encoding; read-only"));
        }
        let (actual, _) = disk::read(path)?;
        if (expected.is_none() && self.tab().disk_unknown) || !disk::same(expected.unwrap_or(self.tab().disk.as_ref()), actual.as_ref()) {
            if !save_as { self.tab_mut().conflict = true; }
            return Ok(SaveCheck::Conflict);
        }
        if !save_as && !self.tab().modified && actual.is_some() && expected.is_none() {
            return Ok(SaveCheck::Unchanged);
        }
        let target = actual.as_ref().map(disk::Version::target).unwrap_or(path);
        let text = self.tab().text();
        match atomic_write_validated(target, text.as_bytes(), || disk::validate(path, actual.as_ref())) {
            Ok(()) => {}
            Err(err) if allow_sudo && err.kind() == io::ErrorKind::PermissionDenied && !current_user_is_root() => {
                if !self.save_using_root_password(path, target, &text, actual.as_ref())? {
                    return Ok(SaveCheck::Unchanged);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {
                if !save_as { self.tab_mut().conflict = true; }
                return Ok(SaveCheck::Conflict);
            }
            Err(err) => return Err(err),
        }
        let (version, _) = disk::read(path)?;
        if version.as_ref().map(|v| v.hash.as_str()) != Some(simple_hash(text.as_bytes()).as_str()) {
            if !save_as { self.tab_mut().conflict = true; }
            return Ok(SaveCheck::Conflict);
        }
        self.finish_save(path, save_as, version);
        Ok(SaveCheck::Written)
    }

    fn write_tab_file(&mut self, path: &Path, save_as: bool, expected: Option<Option<&disk::Version>>) -> io::Result<SaveCheck> {
        let result = self.checked_save(path, save_as, expected, true);
        match &result {
            Ok(SaveCheck::Written) => {
                self.message = format!("Saved {}", relative_path(&self.root, path));
            }
            Ok(SaveCheck::Unchanged) if !self.tab().modified => self.message = "No changes to save".into(),
            Ok(SaveCheck::Unchanged) => {},
            Ok(SaveCheck::Conflict) => self.save_error("file changed on disk"),
            Err(err) => self.save_error(err),
        }
        result
    }

    fn finish_save(&mut self, path: &Path, save_as: bool, version: Option<disk::Version>) {
        let rev = self.tab().revision;
        {
            let tab = self.tab_mut();
            if save_as {
                tab.set_path(path.to_path_buf());
                tab.name = path.file_name().and_then(OsStr::to_str).unwrap_or("Untitled").to_string();
            }
            tab.saved_revision = rev;
            tab.saved_hash = buffer_hash(&tab.lines);
            tab.modified = false;
            tab.disk = version;
            tab.disk_unknown = false;
            tab.conflict = false;
            tab.last_edit = None;
            tab.last_recovery = None;
            tab.recovery_revision = None;
        }
        self.delete_recovery_for_tab(self.tab());
        if save_as {
            self.reveal_path_in_tree(path);
        }
        self.needs_tree_refresh = true;
    }

    /// Permission denied: blink the status line red, ask for the root
    /// password, and write the buffer with `sudo` once it is accepted.
    fn save_using_root_password(&mut self, path: &Path, target: &Path, text: &str, expected: Option<&disk::Version>) -> io::Result<bool> {
        self.message = "Permission denied".to_string();
        self.message_is_error = true;
        let mut password = self.prompt_secret("Permission denied. Root password: ");
        if password.is_empty() {
            self.message = "Save cancelled".to_string();
            self.message_is_error = true;
            return Ok(false);
        }
        if !disk::same(expected, disk::read(path)?.0.as_ref()) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "destination changed while waiting for sudo"));
        }
        let result = write_file_with_sudo(target, text.as_bytes(), &password);
        password.clear();
        result.map(|()| true).map_err(io::Error::other)
    }

    fn confirm_quit(&mut self) {
        let old = self.tab_index;
        for i in 0..self.tabs.len() {
            if !self.tabs[i].modified { continue; }
            self.tab_index = i;
            self.clear_selection();
            if !self.resolve_unsaved(" Quit ") {
                self.tab_index = old;
                self.message = "Quit cancelled".to_string();
                return;
            }
        }
        self.tab_index = old;
        for tab in &self.tabs {
            if tab.modified { self.delete_recovery_for_tab(tab); }
        }
        self.suppress_exit_recovery = true;
        self.running = false;
    }

    fn resolve_unsaved(&mut self, action: &str) -> bool {
        if !self.tab().modified { return true; }
        let title = format!("{}— {} has unsaved changes ", action, escape_control(&self.tab().name));
        match self.centered_menu(&title, &["Save".into(), "Discard".into(), "Cancel".into()]) {
            Some(0) => { self.save_current_tab(); !self.tab().modified }
            Some(1) => true,
            _ => false,
        }
    }

    fn can_edit(&mut self) -> bool {
        if !self.tab().read_only { return true; }
        self.save_error("unsupported encoding or binary data; read-only");
        false
    }

    fn poll_disk(&mut self) -> bool {
        let Some(path) = self.tab().path.clone() else { return false; };
        if self.tab().disk_unknown { return false; }
        let expected = self.tab().disk.as_ref();
        if let Ok(actual) = disk::stamp(&path) {
            if actual.as_ref() == expected.map(|v| &v.stamp) {
                let had_conflict = self.tab().conflict;
                self.tab_mut().conflict = false;
                return had_conflict;
            }
        }
        match disk::read(&path) {
            Ok((actual, _)) if disk::same(expected, actual.as_ref()) => {
                let had_conflict = self.tab().conflict;
                self.tab_mut().disk = actual;
                self.tab_mut().conflict = false;
                had_conflict
            }
            Ok((Some(actual), bytes)) if !self.tab().modified => {
                self.reload_current_from_disk(Some(actual), &bytes);
                self.message = "Reloaded: file changed on disk".into();
                true
            }
            _ if !self.tab().conflict => {
                self.tab_mut().conflict = true;
                self.message = "Disk changed — Ctrl+S to review".into();
                self.message_is_error = true;
                true
            }
            _ => false,
        }
    }

    fn reload_current_from_disk(&mut self, version: Option<disk::Version>, bytes: &[u8]) {
        self.delete_recovery_for_tab(self.tab());
        self.tab_mut().load_bytes(version, bytes);
        self.clear_selection();
        self.close_autocomplete();
        self.line_width_cache = None;
        self.word_stats = None;
    }

    fn disk_conflict_dialog(&mut self) {
        let Some(path) = self.tab().path.clone() else { return; };
        let (version, bytes) = match disk::read(&path) {
            Ok(actual) => actual,
            Err(err) => {
                self.save_error(err);
                if self.centered_menu(" Cannot read disk version ", &["Cancel".into(), "Save a copy".into()]) == Some(1) {
                    self.save_current_tab_as();
                }
                return;
            }
        };
        let mut actions = vec!["Keep editing".into(), "Compare with disk".into(), "Save a copy".into()];
        if version.is_some() { actions.push("Reload and discard edits".into()); }
        actions.push("Overwrite disk version".into());
        loop {
            match self.centered_menu(" File changed on disk — autosave paused ", &actions) {
                Some(1) => self.compare_with_disk(&bytes),
                Some(2) => { self.save_current_tab_as(); return; }
                Some(3) if version.is_some() => {
                    match disk::read(&path) {
                        Ok((fresh @ Some(_), bytes)) => {
                            self.reload_current_from_disk(fresh, &bytes);
                            self.message = "Reloaded from disk".into();
                        }
                        _ => self.save_error("disk version no longer available"),
                    }
                    return;
                }
                Some(i) if i + 1 == actions.len() => {
                    let confirm = self.centered_menu(" Replace the disk version? ", &["Cancel".into(), "Overwrite".into()]);
                    if confirm == Some(1) { let _ = self.write_tab_file(&path, false, Some(version.as_ref())); }
                    return;
                }
                _ => return,
            }
        }
    }

    fn compare_with_disk(&mut self, bytes: &[u8]) {
        let disk_text = String::from_utf8_lossy(bytes).replace("\r\n", "\n").replace('\r', "\n");
        let mut entries = Vec::new();
        let total = self.tab().lines.len().max(disk_text.split('\n').count());
        let mut theirs = disk_text.split('\n');
        for i in 0..total {
            let mine = self.tab().lines.get(i).map(String::as_str);
            let disk = theirs.next();
            if mine == disk { continue; }
            entries.push(format!("{} disk: {}", i + 1, escape_control(disk.unwrap_or("∅"))));
            entries.push(format!("{} yours: {}", i + 1, escape_control(mine.unwrap_or("∅"))));
            if entries.len() >= 200 { entries.push("More lines differ (preview limit)".into()); break; }
        }
        if entries.is_empty() { entries.push("No visible text differences".into()); }
        let _ = self.centered_menu(" Compare — disk / yours ", &entries);
    }

    fn mark_edited(&mut self) {
        let tab = self.tab_mut();
        tab.revision += 1;
        tab.modified = buffer_hash(&tab.lines) != tab.saved_hash;
        tab.last_edit = Some(Instant::now());
        self.line_width_cache = None;
        self.write_recovery_for_current_tab();
    }

    fn push_history(&mut self, entry: HistoryEntry) {
        if entry.ops.is_empty() { return; }
        let tab = self.tab_mut();
        tab.undo.push(entry);
        if tab.undo.len() > HISTORY_LIMIT { tab.undo.remove(0); }
        tab.redo.clear();
    }

    fn insert_text(&mut self, text: &str) {
        if !self.can_edit() { return; }
        self.follow_cursor = true;
        let before = self.tab().cursor;
        let mut ops = Vec::new();
        if let Some((a, b)) = self.selection_range() {
            let deleted = self.apply_delete_range(a, b);
            ops.push(TextOp::Delete { pos: a, text: deleted });
        }
        let pos = self.tab().cursor;
        let end = self.apply_insert_at(pos, text);
        ops.push(TextOp::Insert { pos, text: text.to_string() });
        self.tab_mut().cursor = end;
        self.clear_selection();
        let after = self.tab().cursor;
        self.push_history(HistoryEntry { ops, before, after });
        self.mark_edited();
    }

    fn insert_newline(&mut self) {
        let cursor = self.tab().cursor;
        let line = self.tab().lines[cursor.line].clone();
        let before = &line[..cursor.col];
        let after = &line[cursor.col..];
        let indent = indent_for_newline(before, after, &self.indent_text());
        self.insert_text(&format!("\n{indent}"));
    }

    fn insert_auto_closed_pair(&mut self, open: &str) -> bool {
        if !self.can_edit() { return true; }
        let close = match open { "(" => ")", "{" => "}", "[" => "]", _ => return false };
        if self.selection_range().is_some() {
            return self.wrap_selection(open, close);
        }
        let before = self.tab().cursor;
        let pos = self.tab().cursor;
        let pair = format!("{open}{close}");
        let _end = self.apply_insert_at(pos, &pair);
        self.tab_mut().cursor = Pos { line: pos.line, col: pos.col + open.len() };
        let after = self.tab().cursor;
        self.push_history(HistoryEntry { ops: vec![TextOp::Insert { pos, text: pair }], before, after });
        self.mark_edited();
        self.message = format!("Closed {open}{close}");
        true
    }

    /// Put `open`/`close` around the selection instead of deleting it.
    fn wrap_selection(&mut self, open: &str, close: &str) -> bool {
        if !self.can_edit() { return true; }
        let Some((a, b)) = self.selection_range() else { return false; };
        self.follow_cursor = true;
        let before = self.tab().cursor;
        let _ = self.apply_insert_at(a, open);
        let close_pos = if a.line == b.line {
            Pos { line: b.line, col: b.col + open.len() }
        } else {
            b
        };
        let after = self.apply_insert_at(close_pos, close);
        self.tab_mut().cursor = after;
        self.push_history(HistoryEntry {
            ops: vec![
                TextOp::Insert { pos: a, text: open.to_string() },
                TextOp::Insert { pos: close_pos, text: close.to_string() },
            ],
            before,
            after,
        });
        self.clear_selection();
        self.mark_edited();
        self.message = format!("Wrapped with {open}{close}");
        true
    }

    fn auto_close_html_tag(&mut self) {
        if self.tab().read_only { return; }
        let syntax = self.tab().syntax();
        if !matches!(syntax, SyntaxMode::Php | SyntaxMode::Blade | SyntaxMode::Html | SyntaxMode::Xml) {
            return;
        }
        let cursor = self.tab().cursor;
        let line = self.tab().lines[cursor.line].clone();
        let before = &line[..cursor.col];
        if before.trim_end().ends_with("/>") { return; }
        let Some(tag) = plugins::html::last_unclosed_tag(before) else { return; };
        if plugins::html::is_void_tag(&tag) { return; }
        let closing = format!("</{tag}>");
        let pos = self.tab().cursor;
        let end = self.apply_insert_at(pos, &closing);
        self.tab_mut().cursor = pos;
        self.push_history(HistoryEntry { ops: vec![TextOp::Insert { pos, text: closing.clone() }], before: pos, after: end });
        self.mark_edited();
        self.message = format!("Closed <{tag}>");
    }

    fn backspace(&mut self) {
        if !self.can_edit() { return; }
        if let Some((a, b)) = self.selection_range() {
            let before = self.tab().cursor;
            let deleted = self.apply_delete_range(a, b);
            self.push_history(HistoryEntry { ops: vec![TextOp::Delete { pos: a, text: deleted }], before, after: a });
            self.clear_selection();
            self.mark_edited();
            return;
        }
        let cursor = self.tab().cursor;
        if cursor.line == 0 && cursor.col == 0 { return; }
        let start = if cursor.col > 0 {
            Pos { line: cursor.line, col: prev_char_boundary(&self.tab().lines[cursor.line], cursor.col) }
        } else {
            let prev_len = self.tab().lines[cursor.line - 1].len();
            Pos { line: cursor.line - 1, col: prev_len }
        };
        let deleted = self.apply_delete_range(start, cursor);
        self.push_history(HistoryEntry { ops: vec![TextOp::Delete { pos: start, text: deleted }], before: cursor, after: start });
        self.clear_selection();
        self.mark_edited();
    }

    fn delete_forward(&mut self) {
        if !self.can_edit() { return; }
        if let Some((a, b)) = self.selection_range() {
            let before = self.tab().cursor;
            let deleted = self.apply_delete_range(a, b);
            self.push_history(HistoryEntry { ops: vec![TextOp::Delete { pos: a, text: deleted }], before, after: a });
            self.clear_selection();
            self.mark_edited();
            return;
        }
        let cursor = self.tab().cursor;
        if cursor.line == self.tab().lines.len() - 1 && cursor.col == self.tab().lines[cursor.line].len() { return; }
        let end = if cursor.col < self.tab().lines[cursor.line].len() {
            Pos { line: cursor.line, col: next_char_boundary(&self.tab().lines[cursor.line], cursor.col) }
        } else {
            Pos { line: cursor.line + 1, col: 0 }
        };
        let deleted = self.apply_delete_range(cursor, end);
        self.push_history(HistoryEntry { ops: vec![TextOp::Delete { pos: cursor, text: deleted }], before: cursor, after: cursor });
        self.clear_selection();
        self.mark_edited();
    }

    fn delete_current_line(&mut self) {
        if !self.can_edit() { return; }
        let before = self.tab().cursor;
        let line = before.line;
        let start = Pos { line, col: 0 };
        let end = if line + 1 < self.tab().lines.len() { Pos { line: line + 1, col: 0 } } else { Pos { line, col: self.tab().lines[line].len() } };
        let deleted = self.apply_delete_range(start, end);
        let after = Pos { line: min(line, self.tab().lines.len().saturating_sub(1)), col: 0 };
        self.tab_mut().cursor = after;
        self.push_history(HistoryEntry { ops: vec![TextOp::Delete { pos: start, text: deleted }], before, after });
        self.clear_selection();
        self.mark_edited();
        self.message = "Line removed".to_string();
    }

    fn apply_insert_at(&mut self, pos: Pos, text: &str) -> Pos {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let parts: Vec<&str> = text.split('\n').collect();
        let tab = self.tab_mut();
        let line = min(pos.line, tab.lines.len().saturating_sub(1));
        let col = clamp_char_boundary(&tab.lines[line], min(pos.col, tab.lines[line].len()));
        if parts.len() == 1 {
            tab.lines[line].insert_str(col, parts[0]);
            return Pos { line, col: col + parts[0].len() };
        }
        // One allocation. Inserting each line with Vec::insert is quadratic
        // and made a multi-thousand-line paste feel stuck.
        let original = tab.lines[line].clone();
        let before = &original[..col];
        let after = &original[col..];
        let mut new_lines = Vec::with_capacity(tab.lines.len() + parts.len());
        new_lines.extend(tab.lines[..line].iter().cloned());
        new_lines.push(format!("{before}{}", parts[0]));
        for mid in &parts[1..parts.len() - 1] {
            new_lines.push((*mid).to_string());
        }
        let last_col = parts.last().unwrap().len();
        new_lines.push(format!("{}{after}", parts.last().unwrap()));
        let end_line = line + parts.len() - 1;
        new_lines.extend(tab.lines[line + 1..].iter().cloned());
        tab.lines = new_lines;
        Pos { line: end_line, col: last_col }
    }

    fn apply_delete_range(&mut self, mut start: Pos, mut end: Pos) -> String {
        if pos_gt(start, end) { std::mem::swap(&mut start, &mut end); }
        let tab = self.tab_mut();
        start.line = min(start.line, tab.lines.len().saturating_sub(1));
        end.line = min(end.line, tab.lines.len().saturating_sub(1));
        start.col = clamp_char_boundary(&tab.lines[start.line], min(start.col, tab.lines[start.line].len()));
        end.col = clamp_char_boundary(&tab.lines[end.line], min(end.col, tab.lines[end.line].len()));
        let deleted = text_between(&tab.lines, start, end);
        if start.line == end.line {
            tab.lines[start.line].replace_range(start.col..end.col, "");
        } else {
            let before = tab.lines[start.line][..start.col].to_string();
            let after = tab.lines[end.line][end.col..].to_string();
            tab.lines[start.line] = before + &after;
            for _ in start.line + 1..=end.line {
                tab.lines.remove(start.line + 1);
            }
        }
        if tab.lines.is_empty() { tab.lines.push(String::new()); }
        tab.cursor = start;
        deleted
    }

    fn undo(&mut self) {
        let Some(entry) = self.tab_mut().undo.pop() else { self.message = "Nothing to undo".to_string(); return; };
        for op in entry.ops.iter().rev() {
            match op {
                TextOp::Insert { pos, text } => {
                    let end = end_pos_for_text(*pos, text);
                    self.apply_delete_range(*pos, end);
                }
                TextOp::Delete { pos, text } => {
                    self.apply_insert_at(*pos, text);
                }
            }
        }
        self.tab_mut().cursor = entry.before;
        self.tab_mut().redo.push(entry);
        self.mark_edited();
        self.message = "Undo".to_string();
    }

    fn redo(&mut self) {
        let Some(entry) = self.tab_mut().redo.pop() else { self.message = "Nothing to redo".to_string(); return; };
        for op in &entry.ops {
            match op {
                TextOp::Insert { pos, text } => { self.apply_insert_at(*pos, text); }
                TextOp::Delete { pos, text } => {
                    let end = end_pos_for_text(*pos, text);
                    self.apply_delete_range(*pos, end);
                }
            }
        }
        self.tab_mut().cursor = entry.after;
        self.tab_mut().undo.push(entry);
        self.mark_edited();
        self.message = "Redo".to_string();
    }

    fn selected_text(&self) -> Option<String> {
        self.selection_range().map(|(a, b)| text_between(&self.tab().lines, a, b))
    }

    fn selection_range(&self) -> Option<(Pos, Pos)> {
        let anchor = self.selection_anchor?;
        let cursor = self.tab().cursor;
        if anchor == cursor { return None; }
        if pos_gt(anchor, cursor) { Some((cursor, anchor)) } else { Some((anchor, cursor)) }
    }

    fn prepare_selection(&mut self, select: bool) {
        if select {
            if self.selection_anchor.is_none() { self.selection_anchor = Some(self.tab().cursor); }
        } else {
            self.selection_anchor = None;
        }
    }

    fn clear_selection(&mut self) {
        self.selection_anchor = None;
    }

    fn copy_selection_or_line(&mut self) {
        let text = self.selected_text().unwrap_or_else(|| {
            line_as_clipboard(&self.tab().lines, self.tab().cursor.line)
        });
        self.clipboard = text.clone();
        self.clipboard_verified = self.copy_to_system_clipboard(&text);
        self.message = if self.clipboard_verified {
            "Copied".to_string()
        } else {
            "Copied (OSC52)".to_string()
        };
    }

    fn cut_selection_or_line(&mut self) {
        if !self.can_edit() { return; }
        let before = self.tab().cursor;
        let verified: bool;
        if let Some((a, b)) = self.selection_range() {
            let deleted = self.apply_delete_range(a, b);
            self.clipboard = deleted.clone();
            verified = self.copy_to_system_clipboard(&deleted);
            self.push_history(HistoryEntry { ops: vec![TextOp::Delete { pos: a, text: deleted }], before, after: a });
        } else {
            let line = before.line;
            let start = Pos { line, col: 0 };
            let end = if line + 1 < self.tab().lines.len() { Pos { line: line + 1, col: 0 } } else { Pos { line, col: self.tab().lines[line].len() } };
            let deleted = self.apply_delete_range(start, end);
            self.clipboard = deleted.clone();
            verified = self.copy_to_system_clipboard(&deleted);
            self.push_history(HistoryEntry { ops: vec![TextOp::Delete { pos: start, text: deleted }], before, after: start });
        }
        self.clipboard_verified = verified;
        self.clear_selection();
        self.mark_edited();
        self.message = if verified { "Cut".to_string() } else { "Cut (OSC52)".to_string() };
    }

    fn paste_clipboard(&mut self) {
        // A confirmed OS copy prefers the system clipboard (another app may
        // have replaced it since). An OSC52-only copy did not change the OS
        // clipboard, so paste the editor text instead of stale system text.
        if self.clipboard_verified {
            if let Some(text) = read_system_clipboard() {
                if !text.is_empty() {
                    self.clipboard = text.clone();
                    self.insert_text(&text);
                    self.message = "Pasted".to_string();
                    return;
                }
            }
        }
        if !self.clipboard.is_empty() {
            let text = self.clipboard.clone();
            self.insert_text(&text);
            self.message = "Pasted".to_string();
            return;
        }
        if let Some(text) = read_system_clipboard() {
            if !text.is_empty() {
                self.clipboard = text.clone();
                self.clipboard_verified = true;
                self.insert_text(&text);
                self.message = "Pasted".to_string();
                return;
            }
        }
        self.message = "Clipboard empty".to_string();
    }

    fn select_all(&mut self) {
        self.selection_anchor = Some(Pos { line: 0, col: 0 });
        let last_line = self.tab().lines.len().saturating_sub(1);
        let last_col = self.tab().lines[last_line].len();
        self.tab_mut().cursor = Pos { line: last_line, col: last_col };
        self.message = "Selected all".to_string();
    }

    /// Sends `text` to the system clipboard. Returns true when an external
    /// tool accepted it (verified); otherwise best-effort OSC52 was emitted.
    fn copy_to_system_clipboard(&self, text: &str) -> bool {
        // Over SSH only OSC52 reaches the local machine; try it first there.
        // A true result means a clipboard tool (or the Wayland protocol)
        // accepted the text. OSC52 alone is a best-effort fallback.
        let ssh = env::var("SSH_CONNECTION").is_ok() || env::var("SSH_TTY").is_ok();
        if ssh {
            print!("{}", osc52_sequence(text));
            let _ = io::stdout().flush();
        }
        if try_clipboard_tool(text) || wayland_clip::copy(text) {
            return true;
        }
        if !ssh {
            print!("{}", osc52_sequence(text));
            let _ = io::stdout().flush();
        }
        false
    }

    fn move_cursor(&mut self, line_delta: isize, col_delta: isize, select: bool) {
        self.follow_cursor = true;
        self.prepare_selection(select);
        let tab = self.tab_mut();
        let line = if line_delta < 0 {
            tab.cursor.line.saturating_sub((-line_delta) as usize)
        } else {
            min(tab.lines.len().saturating_sub(1), tab.cursor.line + line_delta as usize)
        };
        let mut col = if col_delta < 0 {
            tab.cursor.col.saturating_sub((-col_delta) as usize)
        } else {
            tab.cursor.col + col_delta as usize
        };
        col = min(col, tab.lines[line].len());
        col = clamp_char_boundary(&tab.lines[line], col);
        tab.cursor = Pos { line, col };
    }

    fn move_left(&mut self, select: bool) {
        self.follow_cursor = true;
        self.prepare_selection(select);
        let cursor = self.tab().cursor;
        if cursor.col > 0 {
            let col = prev_char_boundary(&self.tab().lines[cursor.line], cursor.col);
            self.tab_mut().cursor.col = col;
        } else if cursor.line > 0 {
            let prev_len = self.tab().lines[cursor.line - 1].len();
            self.tab_mut().cursor = Pos { line: cursor.line - 1, col: prev_len };
        }
    }

    fn move_right(&mut self, select: bool) {
        self.follow_cursor = true;
        self.prepare_selection(select);
        let cursor = self.tab().cursor;
        let len = self.tab().lines[cursor.line].len();
        if cursor.col < len {
            let col = next_char_boundary(&self.tab().lines[cursor.line], cursor.col);
            self.tab_mut().cursor.col = col;
        } else if cursor.line + 1 < self.tab().lines.len() {
            self.tab_mut().cursor = Pos { line: cursor.line + 1, col: 0 };
        }
    }

    fn home(&mut self, select: bool) {
        self.follow_cursor = true;
        self.prepare_selection(select);
        self.tab_mut().cursor.col = 0;
    }

    fn end(&mut self, select: bool) {
        self.follow_cursor = true;
        self.prepare_selection(select);
        let line = self.tab().cursor.line;
        let len = self.tab().lines[line].len();
        self.tab_mut().cursor.col = len;
    }

    fn go_to_line_start(&mut self) {
        self.home(false);
        self.message = "Start of line".to_string();
    }

    fn go_to_line_end(&mut self) {
        self.end(false);
        self.message = "End of line".to_string();
    }

    fn go_to_file_top(&mut self, select: bool) {
        self.prepare_selection(select);
        self.tab_mut().cursor = Pos { line: 0, col: 0 };
        if !select {
            self.message = "Top of file".to_string();
        }
    }

    fn go_to_file_bottom(&mut self, select: bool) {
        self.prepare_selection(select);
        let last = self.tab().lines.len().saturating_sub(1);
        let col = self.tab().lines[last].len();
        self.tab_mut().cursor = Pos { line: last, col };
        if !select {
            self.message = "End of file".to_string();
        }
    }

    fn page(&mut self, direction: isize, select: bool) {
        let delta = direction * self.content_height as isize;
        self.move_cursor(delta, 0, select);
    }

    fn move_word_left(&mut self, select: bool) {
        self.prepare_selection(select);
        let mut pos = self.tab().cursor;
        if pos.line == 0 && pos.col == 0 { return; }
        if pos.col == 0 {
            pos.line -= 1;
            pos.col = self.tab().lines[pos.line].len();
        }
        let line = &self.tab().lines[pos.line];
        let mut col = prev_char_boundary(line, pos.col);
        while col > 0 && is_space_char(prev_char(line, col)) {
            col = prev_char_boundary(line, col);
        }
        while col > 0 && is_word_char(prev_char(line, col)) {
            col = prev_char_boundary(line, col);
        }
        self.tab_mut().cursor = Pos { line: pos.line, col };
    }

    fn move_word_right(&mut self, select: bool) {
        self.prepare_selection(select);
        let mut pos = self.tab().cursor;
        let lines_len = self.tab().lines.len();
        loop {
            let line = &self.tab().lines[pos.line];
            if pos.col >= line.len() {
                if pos.line + 1 >= lines_len { break; }
                pos.line += 1;
                pos.col = 0;
                break;
            }
            while pos.col < line.len() && is_word_char(next_char(line, pos.col)) {
                pos.col = next_char_boundary(line, pos.col);
            }
            while pos.col < line.len() && is_space_char(next_char(line, pos.col)) {
                pos.col = next_char_boundary(line, pos.col);
            }
            break;
        }
        self.tab_mut().cursor = pos;
    }

    fn go_to_line_prompt(&mut self) {
        let value = self.prompt("Go to line: ", "");
        if let Ok(n) = value.trim().parse::<usize>() {
            self.go_to_line(n);
        } else {
            self.message = "Go to line cancelled".to_string();
        }
    }

    fn go_to_line(&mut self, line: usize) {
        self.follow_cursor = true;
        let line = line.saturating_sub(1);
        let max_line = self.tab().lines.len().saturating_sub(1);
        self.tab_mut().cursor.line = min(line, max_line);
        let l = self.tab().cursor.line;
        let c = min(self.tab().cursor.col, self.tab().lines[l].len());
        self.tab_mut().cursor.col = clamp_char_boundary(&self.tab().lines[l], c);
        self.clear_selection();
        self.message = format!("Line {}", self.tab().cursor.line + 1);
    }

    fn parse_find_query(&self, query: &str) -> (String, bool) {
        parse_search_query(query)
    }

    fn search_replace_dialog(&mut self, initial: PathBuf, focus: usize) {
        let mut path = if initial == self.root { ".".into() } else { relative_path(&self.root, &initial) };
        let mut find = self.last_find.clone();
        let mut replace = String::new();
        let mut field = focus.min(2);
        let mut cursors = [path.chars().count(), find.chars().count(), 0usize];
        let mut job = ReplaceCount::idle();
        let mut base_dirty = true;
        let mut dialog_dirty = true;
        let mut geom = ReplaceGeom { col: 1, row: 1, width: 1, height: 1, replace_btn: (1, 1, 1), cancel_btn: (1, 1, 1), field_rows: [1, 1, 1] };
        loop {
            let before = (job.count, job.done, job.capped);
            self.advance_replace_count(&mut job, &path, &find);
            if (job.count, job.done, job.capped) != before {
                dialog_dirty = true;
            }
            if self.terminal_resized() || current_minute() != self.cached_clock_minute {
                base_dirty = true;
                dialog_dirty = true;
            }
            if dialog_dirty {
                let (dialog, g) = self.search_replace_text(&path, &find, &replace, field, &cursors, &job);
                geom = g;
                let _ = self.present_overlay(&dialog, base_dirty);
                base_dirty = false;
                dialog_dirty = false;
            }
            let key = match self.read_key() {
                Ok(Some(k)) => k,
                Ok(None) => continue,
                Err(_) => return,
            };
            dialog_dirty = true;
            if key.starts_with("\x1b[<") || key.starts_with("\x1b[M") {
                let mut closed = false;
                let mut do_replace = false;
                for ev in parse_mouse_events(&key) {
                    if ev.is_release || ev.button & 32 != 0 || ev.is_scroll() || ev.button & 3 != 0 {
                        continue;
                    }
                    if !geom.contains(ev.x, ev.y) || geom.hits(ev.x, ev.y, geom.cancel_btn) {
                        closed = true;
                        break;
                    }
                    if geom.hits(ev.x, ev.y, geom.replace_btn) {
                        do_replace = true;
                        break;
                    }
                    if let Some(f) = geom.field_at(ev.y) {
                        field = f;
                    }
                }
                if closed {
                    self.message = "Replace cancelled".to_string();
                    return;
                }
                if do_replace {
                    self.commit_replace(&path, &find, &replace);
                    job.invalidate();
                    base_dirty = true;
                }
                continue;
            }
            match key.as_str() {
                "\x1b" => {
                    self.message = "Replace cancelled".to_string();
                    return;
                }
                "\t" => field = (field + 1) % 5,
                "\x1b[Z" => field = (field + 4) % 5,
                "\r" | "\n" => {
                    if field == 4 {
                        self.message = "Replace cancelled".to_string();
                        return;
                    }
                    self.commit_replace(&path, &find, &replace);
                    job.invalidate();
                    base_dirty = true;
                }
                "\x0c" => {
                    self.last_find = find.clone();
                    let q = find.clone();
                    self.find_next(&q);
                    base_dirty = true;
                }
                _ => {
                    if field <= 2 {
                        let cursor = &mut cursors[field];
                        let edited = match field {
                            0 => apply_line_edit(&mut path, cursor, &key),
                            1 => apply_line_edit(&mut find, cursor, &key),
                            _ => apply_line_edit(&mut replace, cursor, &key),
                        };
                        if edited {
                            if field == 1 {
                                self.last_find = find.clone();
                            }
                            if field != 2 {
                                job.invalidate();
                            }
                        }
                    }
                }
            }
        }
    }

    fn commit_replace(&mut self, path: &str, find: &str, replacement: &str) {
        if parse_search_query(find).0.is_empty() {
            self.message = "Empty search".to_string();
            return;
        }
        self.last_find = find.to_string();
        match self.replace_target(path) {
            ReplaceTarget::Buffer => self.replace_all(find, replacement),
            ReplaceTarget::File(p) | ReplaceTarget::Dir(p) => {
                self.message = self.apply_project_replace(&p, find, replacement);
            }
        }
    }

    fn replace_target(&self, path_text: &str) -> ReplaceTarget {
        let trimmed = path_text.trim();
        if trimmed.is_empty() {
            return ReplaceTarget::Buffer;
        }
        let abs = absolute_path(Path::new(trimmed), Some(&self.root));
        if self.tab().path.as_ref() == Some(&abs) {
            return ReplaceTarget::Buffer;
        }
        if abs.is_dir() {
            ReplaceTarget::Dir(abs)
        } else {
            ReplaceTarget::File(abs)
        }
    }

    fn advance_replace_count(&self, job: &mut ReplaceCount, path: &str, find: &str) {
        let (needle, ignore_case) = parse_search_query(find);
        let key = format!("{path}\0{find}");
        if job.key != key {
            *job = ReplaceCount::idle();
            job.key = key;
            if needle.is_empty() {
                job.done = true;
                return;
            }
            match self.replace_target(path) {
                ReplaceTarget::Buffer => {
                    job.count = count_in_lines(&self.tab().lines, &needle, ignore_case).min(REPLACE_MATCH_LIMIT);
                    job.capped = job.count >= REPLACE_MATCH_LIMIT;
                    job.done = true;
                    return;
                }
                ReplaceTarget::File(p) => job.files.push(p),
                ReplaceTarget::Dir(p) => {
                    job.files = self.collect_files_under(&p, 3000).into_iter().filter_map(|item| item.path).collect();
                }
            }
        }
        if job.done || needle.is_empty() {
            return;
        }
        let end = min(job.files.len(), job.index + 20);
        for file in &job.files[job.index..end] {
            if job.count >= REPLACE_MATCH_LIMIT {
                job.capped = true;
                job.done = true;
                break;
            }
            let Ok(text) = fs::read_to_string(file) else { continue; };
            if text.len() > 5 * 1024 * 1024 { continue; }
            for line in text.replace("\r\n", "\n").replace('\r', "\n").lines() {
                job.count += count_matches_in_line(line, &needle, ignore_case);
                if job.count >= REPLACE_MATCH_LIMIT {
                    job.count = REPLACE_MATCH_LIMIT;
                    job.capped = true;
                    break;
                }
            }
        }
        job.index = end;
        if job.index >= job.files.len() {
            job.done = true;
        }
    }

    fn search_replace_text(&self, path: &str, find: &str, replace: &str, field: usize, cursors: &[usize; 3], job: &ReplaceCount) -> (String, ReplaceGeom) {
        let frame = picker_frame(self.cols, self.rows);
        let width = frame.width.max(28).min(self.cols.saturating_sub(2).max(20));
        let height = 9usize;
        let (col, row) = centered_box(self.cols, self.rows, width, height);
        let inner = width.saturating_sub(2);
        let border = dialog_border();
        let title_style = dialog_title();
        let muted = dialog_muted();
        let active = dialog_selected();
        let idle = dialog_input();
        let fields = [path, find, replace];
        let names = ["Path", "Find", "Replace"];
        let field0 = row + 3;
        let mut out = String::new();
        out.push_str("\x1b[?25l");
        out.push_str(&format!("\x1b[{row};{col}H{border}╔{}╗\x1b[0m", "═".repeat(inner)));
        out.push_str(&format!(
            "\x1b[{};{col}H{border}║\x1b[0m{BIDI_LRI}{title_style}{}\x1b[0m{BIDI_PDI}{border}║\x1b[0m",
            row + 1,
            fit_plain(match self.replace_target(path) {
                ReplaceTarget::Buffer => " Replace in Buffer ",
                ReplaceTarget::File(_) => " Replace in File ",
                ReplaceTarget::Dir(_) => " Replace in Folder ",
            }, inner)
        ));
        out.push_str(&format!("\x1b[{};{col}H{border}╠{}╣\x1b[0m", row + 2, "═".repeat(inner)));
        for i in 0..3 {
            let y = field0 + i;
            let style = if field == i { &active } else { &idle };
            let room = inner.saturating_sub(10);
            let (shown, _) = field_window(fields[i], cursors[i], room);
            let text = format!(" {:<7} {}", names[i], shown);
            out.push_str(&format!("\x1b[{y};{col}H{border}║\x1b[0m{BIDI_LRI}{style}{}\x1b[0m{BIDI_PDI}{border}║\x1b[0m", fit_plain(&text, inner)));
        }
        let count = if find.is_empty() {
            " 0 matches".to_string()
        } else if !job.done {
            format!(" {} matches, counting…", job.count)
        } else if job.capped {
            format!(" {}+ matches", job.count)
        } else {
            format!(" {} match{}", job.count, if job.count == 1 { "" } else { "es" })
        };
        out.push_str(&format!(
            "\x1b[{};{col}H{border}║\x1b[0m{BIDI_LRI}{muted}{}\x1b[0m{BIDI_PDI}{border}║\x1b[0m",
            field0 + 3,
            fit_plain(&count, inner)
        ));
        let replace_label = if matches!(self.replace_target(path), ReplaceTarget::Buffer) { " Replace all " } else { " Preview " };
        let cancel_label = " Cancel ";
        let replace_style = if field == 3 { &active } else { &idle };
        let cancel_style = if field == 4 { &active } else { &idle };
        let gap = "  ";
        let buttons_w = visual_width(replace_label) + visual_width(gap) + visual_width(cancel_label);
        let pad = " ".repeat(inner.saturating_sub(buttons_w));
        let button_row = format!("{replace_style}{replace_label}\x1b[0m{muted}{gap}\x1b[0m{cancel_style}{cancel_label}\x1b[0m{muted}{pad}\x1b[0m");
        let button_y = field0 + 4;
        out.push_str(&format!("\x1b[{button_y};{col}H{border}║\x1b[0m{BIDI_LRI}{button_row}{BIDI_PDI}{border}║\x1b[0m"));
        out.push_str(&format!("\x1b[{};{col}H{border}╚{}╝\x1b[0m", row + height - 1, "═".repeat(inner)));
        if field <= 2 {
            let (_, caret) = field_window(fields[field], cursors[field], inner.saturating_sub(10));
            let cursor_col = col + 10 + caret;
            out.push_str(&format!("\x1b[{};{}H\x1b[?25h", field0 + field, min(self.cols, cursor_col.max(1))));
        }
        let replace_x = col + 1;
        let cancel_x = replace_x + replace_label.len() + 2;
        let geom = ReplaceGeom {
            col,
            row,
            width,
            height,
            replace_btn: (replace_x, button_y, replace_label.len()),
            cancel_btn: (cancel_x, button_y, cancel_label.len()),
            field_rows: [field0, field0 + 1, field0 + 2],
        };
        (out, geom)
    }

    fn refresh_hscroll(&mut self) {
        // A vertical bar steals one column, which can turn the horizontal bar
        // on, which steals one row, which can turn the vertical bar on.
        // Two passes settle. Exact fit (`==`) draws no bar.
        self.show_editor_vscroll = false;
        self.show_tree_vscroll = false;
        self.recompute_hscroll();
        self.recompute_vscroll();
        self.recompute_hscroll();
        self.recompute_vscroll();
        self.recompute_hscroll();
    }

    fn recompute_vscroll(&mut self) {
        let view = self.editor_view_rows();
        self.show_editor_vscroll = self.editor_display_rows() > view;
        self.show_tree_vscroll = !self.sidebar_hidden && self.tree_rows.len() > self.tree_view_rows();
    }

    /// Display rows occupied by the current tab (wrapped rows when on).
    fn editor_display_rows(&self) -> usize {
        if self.word_wrap {
            wrapped_row_count(&self.tab().lines, self.editor_text_width().max(1))
        } else {
            self.tab().lines.len()
        }
    }

    fn recompute_hscroll(&mut self) {
        let rev = self.tab().revision;
        let max_v = match self.line_width_cache {
            Some((idx, cached_rev, w)) if idx == self.tab_index && cached_rev == rev => w,
            _ => {
                let w = self.tab().lines.iter().map(|l| visual_width(l)).max().unwrap_or(0);
                self.line_width_cache = Some((self.tab_index, rev, w));
                w
            }
        };
        self.editor_max_visual = max_v;
        let tree_max = if self.sidebar_hidden {
            0
        } else {
            self.tree_rows.iter().map(|row| row.depth * 2 + 2 + visual_width(&row.name)).max().unwrap_or(0)
        };
        self.tree_max_visual = tree_max;
        let tree_view = self.tree_text_width().max(1);
        // Wrapped lines never need horizontal scrolling.
        let editor_need = !self.word_wrap && max_v > self.editor_text_width();
        let tree_need = !self.sidebar_hidden && tree_max > tree_view;
        self.show_hscroll = editor_need || tree_need;
        if !tree_need {
            self.tree_h_offset = 0;
        }
        self.tree_h_offset = min(self.tree_h_offset, tree_max.saturating_sub(tree_view));
    }

    fn render_hscroll_bar(&self, x: usize, y: usize, track: usize, view: usize, content: usize, offset: usize) -> String {
        let (start, thumb) = scrollbar_thumb(track, view, content, offset);
        let mut cells = String::new();
        for i in 0..track {
            if content > view && i >= start && i < start + thumb {
                cells.push('━');
            } else {
                cells.push('─');
            }
        }
        let style = ansi_style(Some(ACCENT), Some(BG_DARK), false, false, false);
        format!("\x1b[{y};{x}H{style}{cells}\x1b[0m")
    }

    /// Text rows only. The horizontal bar keeps the corner cell.
    fn vscroll_track(&self) -> usize {
        let track = self.editor_view_rows();
        if self.show_hscroll && self.content_height <= track {
            self.content_height.saturating_sub(1)
        } else {
            track
        }
    }

    fn vscroll_hit(&self, x: usize, y: usize) -> bool {
        let track = self.vscroll_track();
        if track == 0 || y < 4 || y >= 4 + track {
            return false;
        }
        if self.show_tree_vscroll && !self.sidebar_hidden && x == self.tree_width.max(1) {
            return true;
        }
        self.show_editor_vscroll && x == self.cols.max(1)
    }

    fn render_vscroll_bars(&self) -> String {
        let track = self.vscroll_track();
        if track == 0 {
            return String::new();
        }
        let mut out = String::new();
        if self.show_tree_vscroll {
            out.push_str(&self.render_vscroll_bar(
                self.tree_width.max(1),
                4,
                track,
                self.tree_view_rows(),
                self.tree_rows.len(),
                self.tree_scroll,
            ));
        }
        if self.show_editor_vscroll {
            let content = self.editor_display_rows();
            let offset = if self.word_wrap {
                // Approximate file-line offset in display-row space.
                let width = self.editor_text_width().max(1);
                let start = min(self.tab().row_offset, self.tab().lines.len().saturating_sub(1));
                self.tab().lines[..start].iter().map(|l| wrap_segments(l, width).len()).sum()
            } else {
                self.tab().row_offset
            };
            out.push_str(&self.render_vscroll_bar(self.cols.max(1), 4, track, track, content, offset));
        }
        out
    }

    fn render_vscroll_bar(&self, x: usize, y0: usize, track: usize, view: usize, content: usize, offset: usize) -> String {
        let (start, thumb) = scrollbar_thumb(track, view, content, offset);
        let style = ansi_style(Some(ACCENT), Some(BG_DARK), false, false, false);
        let mut out = String::new();
        for i in 0..track {
            let glyph = if i >= start && i < start + thumb { '┃' } else { '│' };
            out.push_str(&format!("\x1b[{};{x}H{style}{glyph}\x1b[0m", y0 + i));
        }
        out
    }

    fn handle_vscroll_click(&mut self, x: usize, y: usize) {
        let track = self.vscroll_track().max(1);
        let local = y.saturating_sub(4).min(track.saturating_sub(1));
        let editor = if let Some(which) = self.vscroll_drag {
            which
        } else {
            let on_tree = self.show_tree_vscroll && !self.sidebar_hidden && x == self.tree_width.max(1);
            !on_tree
        };
        self.vscroll_drag = Some(editor);
        if editor {
            self.follow_cursor = false;
            let content = self.editor_display_rows();
            let file_rows = self.tab().lines.len().max(1);
            // Scrollbar works in display-row space; map back to file lines.
            let disp_off = scrollbar_offset(track, track, content, local);
            if self.word_wrap {
                let width = self.editor_text_width().max(1);
                let mut acc = 0usize;
                let mut file_off = 0usize;
                for (i, l) in self.tab().lines.iter().enumerate() {
                    let n = wrap_segments(l, width).len();
                    if acc + n > disp_off {
                        file_off = i;
                        break;
                    }
                    acc += n;
                    file_off = min(i + 1, file_rows.saturating_sub(1));
                }
                self.tab_mut().row_offset = file_off;
            } else {
                self.tab_mut().row_offset = min(disp_off, file_rows.saturating_sub(1));
            }
        } else {
            self.follow_tree = false;
            self.tree_scroll = scrollbar_offset(track, self.tree_view_rows(), self.tree_rows.len(), local);
        }
    }

    fn handle_hscroll_click(&mut self, x: usize, _y: usize) {
        self.follow_cursor = false;
        let editor = self.sidebar_hidden || x > self.tree_width.max(1);
        self.hscroll_drag = Some(editor);
        if editor {
            let origin = self.editor_start_col();
            let track = self.cols.saturating_sub(origin.saturating_sub(1)).max(1);
            let local = x.saturating_sub(origin);
            let view = self.editor_text_width().max(1);
            self.tab_mut().col_offset = scrollbar_offset(track, view, self.editor_max_visual, local);
        } else {
            let track = self.tree_width.max(1);
            let view = self.tree_text_width().max(1);
            let local = x.saturating_sub(1);
            self.tree_h_offset = scrollbar_offset(track, view, self.tree_max_visual, local);
        }
    }

    fn scroll_hscroll_by(&mut self, x: usize, delta: isize) {
        self.follow_cursor = false;
        let editor = self.sidebar_hidden || x > self.tree_width.max(1);
        if editor {
            let view = self.editor_text_width().max(1);
            let max_off = self.editor_max_visual.saturating_sub(view);
            let tab = self.tab_mut();
            if delta < 0 {
                tab.col_offset = tab.col_offset.saturating_sub((-delta) as usize);
            } else {
                tab.col_offset = min(max_off, tab.col_offset + delta as usize);
            }
        } else if delta < 0 {
            self.tree_h_offset = self.tree_h_offset.saturating_sub((-delta) as usize);
        } else {
            let max_off = self.tree_max_visual.saturating_sub(self.tree_text_width().max(1));
            self.tree_h_offset = min(max_off, self.tree_h_offset + delta as usize);
        }
    }

    /// `true` when the click landed on the autocomplete list and was consumed.
    fn autocomplete_click(&mut self, x: usize, y: usize) -> bool {
        if !self.autocomplete_visible {
            return false;
        }
        let Some((row, col)) = self.cursor_screen_position() else {
            self.close_autocomplete();
            return false;
        };
        let Some((start_col, start_row, inner, count, first)) = self.autocomplete_geometry(row, col) else {
            return false;
        };
        let outer_w = inner + 2;
        let outer_h = count + 2;
        let inside = x >= start_col && x < start_col + outer_w && y >= start_row && y < start_row + outer_h;
        if !inside {
            self.close_autocomplete();
            return false;
        }
        if y == start_row || y + 1 == start_row + outer_h || x == start_col || x + 1 == start_col + outer_w {
            return true;
        }
        let index = first + (y - start_row - 1);
        if index < self.autocomplete_items.len() {
            self.autocomplete_index = index;
            self.accept_autocomplete();
        }
        true
    }

    fn autocomplete_geometry(&self, cursor_row: usize, cursor_col: usize) -> Option<(usize, usize, usize, usize, usize)> {
        if !self.autocomplete_visible || self.autocomplete_items.is_empty() {
            return None;
        }
        let max_items = min(8, self.autocomplete_items.len());
        let inner = min(52, max(28, self.editor_text_width() / 2)).min(self.cols.saturating_sub(2).max(1));
        let outer = inner + 2;
        let mut start_col = min(cursor_col, self.cols.saturating_sub(outer).max(1));
        if start_col < self.editor_start_col() {
            start_col = self.editor_start_col();
        }
        let first = self.autocomplete_index.saturating_sub(4);
        let count = self.autocomplete_items.len().saturating_sub(first).min(max_items);
        let outer_h = count + 2;
        let mut start_row = cursor_row + 1;
        if start_row + outer_h >= self.status_line {
            start_row = max(2, cursor_row.saturating_sub(outer_h));
        }
        Some((start_col, start_row, inner, count, first))
    }

    fn picker_mouse(&self, key: &str, selected: usize, len: usize) -> PickerMouse {
        if !(key.starts_with("\x1b[<") || key.starts_with("\x1b[M")) {
            return PickerMouse::NotMouse;
        }
        let frame = picker_frame(self.cols, self.rows);
        let mut selected = selected;
        let mut activate = None;
        let mut cancel = false;
        for ev in parse_mouse_events(key) {
            if ev.is_release || ev.button & 32 != 0 {
                continue;
            }
            if ev.is_scroll() {
                if ev.scroll_up() {
                    selected = selected.saturating_sub(1);
                } else {
                    selected = min(len.saturating_sub(1), selected + 1);
                }
                continue;
            }
            if ev.button & 3 != 0 {
                continue;
            }
            let inside = ev.x >= frame.start_col
                && ev.x < frame.start_col + frame.width
                && ev.y >= frame.start_row
                && ev.y < frame.start_row + frame.height;
            if !inside {
                cancel = true;
                break;
            }
            let top = frame.start_row + 4;
            if ev.y >= top && ev.y < top + frame.list_rows {
                let i = ev.y - top;
                if i < len {
                    activate = Some(i);
                }
            }
        }
        if cancel {
            return PickerMouse::Cancel;
        }
        if let Some(i) = activate {
            return PickerMouse::Activate(i);
        }
        PickerMouse::Handled(selected)
    }

    fn find_prompt(&mut self) {
        self.find_dialog();
    }

    /// A two-row find bar keeps the whole document visible above it.
    fn find_dialog(&mut self) {
        let (mut query, ignore_case) = parse_search_query(&self.last_find);
        let mut case_sensitive = !ignore_case;
        let mut cursor = query.chars().count();
        let mut field = 0usize;
        let origin = self.tab().cursor;
        let original_selection = self.selection_anchor;
        let mut scan = true;
        let mut paint = true;
        let mut active = None;
        let mut capped = false;
        self.close_autocomplete();
        loop {
            paint |= self.terminal_resized();
            if scan {
                let (matches, more) = find_ranges(&self.tab().lines, &query, !case_sensitive);
                capped = more;
                self.find_highlights = matches;
                active = if self.find_highlights.is_empty() { None } else {
                    let at = self.find_highlights.partition_point(|(a, _)| (a.line, a.col) < (origin.line, origin.col));
                    Some(at % self.find_highlights.len())
                };
                if active.is_none() {
                    self.tab_mut().cursor = origin;
                    self.selection_anchor = original_selection;
                }
                scan = false;
                paint = true;
            }
            let (bar, buttons) = self.find_bar_text(&query, cursor, field, case_sensitive, active, capped);
            if paint {
                if let Some((start, end)) = active.map(|i| self.find_highlights[i]) {
                    self.focus = Focus::Editor;
                    self.follow_cursor = true;
                    self.tab_mut().cursor = start;
                    self.selection_anchor = Some(end);
                }
                let _ = self.present_overlay(&bar, true);
                paint = false;
            }
            let key = match self.read_key() {
                Ok(Some(k)) => k,
                Ok(None) => continue,
                Err(_) => break,
            };
            paint = true;
            let mut action = None;
            if key.starts_with("\x1b[<") || key.starts_with("\x1b[M") {
                if let Some(ev) = parse_mouse_events(&key).into_iter().find(|e| !e.is_release && e.button & 32 == 0 && !e.is_scroll() && e.button & 3 == 0) {
                    if ev.y < self.rows - 1 { break; }
                    if ev.y == self.rows - 1 { field = 0; }
                    else if let Some(i) = buttons.iter().position(|(x, end)| (*x..=*end).contains(&ev.x)) {
                        field = i + 1;
                        action = Some(field);
                    }
                }
            } else {
                match key.as_str() {
                    "\x1b" => break,
                    "\t" => field = (field + 1) % 4,
                    "\x1b[Z" => field = (field + 3) % 4,
                    "\x1b[A" => {
                        if let Some(i) = active { active = Some((i + self.find_highlights.len() - 1) % self.find_highlights.len()); }
                    }
                    "\x0c" | "\x1b[B" => action = Some(2),
                    "\r" | "\n" => action = Some(if field == 0 { 2 } else { field }),
                    " " if field != 0 => action = Some(field),
                    _ if field == 0 && apply_line_edit(&mut query, &mut cursor, &key) => {
                        if let Some(rest) = query.strip_prefix('%') {
                            query = rest.to_string();
                            cursor = cursor.saturating_sub(1);
                            case_sensitive = true;
                        }
                        scan = true;
                    }
                    _ => {}
                }
            }
            match action {
                Some(1) => { case_sensitive = !case_sensitive; scan = true; }
                Some(2) => {
                    if let Some(i) = active { active = Some((i + 1) % self.find_highlights.len()); }
                }
                Some(3) => break,
                _ => {}
            }
        }
        self.last_find = if case_sensitive { format!("%{query}") } else { query };
        self.find_highlights.clear();
    }

    fn find_bar_text(&self, query: &str, cursor: usize, field: usize, case_sensitive: bool, active: Option<usize>, capped: bool) -> (String, [(usize, usize); 3]) {
        let idle = dialog_input();
        let focus = dialog_selected();
        let label = " Find ";
        let room = self.cols.saturating_sub(label.len() + 1);
        let (shown, caret) = field_window(query, cursor, room);
        let style = if field == 0 { &focus } else { &idle };
        let row = self.rows - 1;
        let mut out = format!("\x1b[?25l\x1b[{row};1H{BIDI_LRI}{style}{}\x1b[0m{BIDI_PDI}", fit_plain(&format!("{label}{shown}"), self.cols));
        let case = if self.cols >= 56 {
            if case_sensitive { " [x] Case sensitive " } else { " [ ] Case sensitive " }
        } else if case_sensitive { " Aa:on " } else { " Aa:off " };
        let labels = [case, " Next ", if self.cols >= 40 { " Close " } else { " × " }];
        let button_w: usize = labels.iter().map(|l| visual_width(l)).sum();
        let count = active.map_or_else(|| " No matches".to_string(), |i| {
            format!(" {} of {}{}", i + 1, self.find_highlights.len(), if capped { "+" } else { "" })
        });
        let available = self.cols.saturating_sub(button_w);
        out.push_str(&format!("\x1b[{};1H{BIDI_LRI}{idle}{}", self.rows, fit_plain(&count, available)));
        let mut x = available + 1;
        let mut buttons = [(0, 0); 3];
        for (i, label) in labels.into_iter().enumerate() {
            let width = visual_width(label);
            let style = if field == i + 1 { &focus } else { &idle };
            out.push_str(&format!("{style}{label}"));
            buttons[i] = (x, x + width - 1);
            x += width;
        }
        out.push_str(&format!("\x1b[0m{BIDI_PDI}"));
        if field == 0 { out.push_str(&format!("\x1b[{row};{}H\x1b[?25h", label.len() + caret + 1)); }
        (out, buttons)
    }

    fn find_next(&mut self, query: &str) -> bool {
        self.follow_cursor = true;
        let (needle, ignore_case) = self.parse_find_query(query);
        if needle.is_empty() { self.message = "Empty search".to_string(); return false; }
        // If selection is exactly the previous match, start from its end so we
        // never re-find the same match.
        let mut start = self.tab().cursor;
        if let Some((a, b)) = self.selection_range() {
            let sel = text_between(&self.tab().lines, a, b);
            let is_match = if ignore_case {
                sel.to_ascii_lowercase() == needle.to_ascii_lowercase()
            } else {
                sel == needle
            };
            if is_match {
                start = b;
            } else {
                // Fresh cursor: nudge past cursor so a match exactly at cursor
                // is still found (use cursor pos, not +1, to handle multi-byte).
                // Keep start as cursor.
            }
        }
        let total = self.tab().lines.len();
        // Pass 0: start.line..end from start.col. Pass 1 (wrap): 0..start.line
        // plus start.line[0..start.col] for true wrap matches.
        for line_no in start.line..total {
            let offset = if line_no == start.line { min(start.col, self.tab().lines[line_no].len()) } else { 0 };
            if let Some(pos) = find_in_line(&self.tab().lines[line_no], &needle, offset, ignore_case) {
                self.tab_mut().cursor = Pos { line: line_no, col: pos };
                self.selection_anchor = Some(Pos { line: line_no, col: pos + needle.len() });
                self.message = format!("Found {}", needle);
                return true;
            }
        }
        for line_no in 0..=start.line.min(total.saturating_sub(1)) {
            let limit = if line_no == start.line { start.col } else { usize::MAX };
            if let Some(pos) = find_in_line(&self.tab().lines[line_no], &needle, 0, ignore_case) {
                if line_no == start.line && pos >= limit {
                    // Match is at/after start; already covered in pass 0.
                    // Look for earlier wrap match only; check if another match
                    // exists before limit.
                    let mut off = 0usize;
                    let mut best: Option<usize> = None;
                    while let Some(p) = find_in_line(&self.tab().lines[line_no], &needle, off, ignore_case) {
                        if p < limit {
                            best = Some(p);
                            off = p + needle.len().max(1);
                            if off >= self.tab().lines[line_no].len() {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                    if let Some(p) = best {
                        self.tab_mut().cursor = Pos { line: line_no, col: p };
                        self.selection_anchor = Some(Pos { line: line_no, col: p + needle.len() });
                        self.message = format!("Found {} (wrapped)", needle);
                        return true;
                    }
                    continue;
                }
                self.tab_mut().cursor = Pos { line: line_no, col: pos };
                self.selection_anchor = Some(Pos { line: line_no, col: pos + needle.len() });
                self.message = format!("Found {} (wrapped)", needle);
                return true;
            }
        }
        self.message = "Not found".to_string();
        false
    }

    fn replace_prompt(&mut self) {
        self.search_replace_dialog(PathBuf::new(), 2);
    }

    fn replace_all(&mut self, query: &str, replacement: &str) {
        if !self.can_edit() { return; }
        let (needle, ignore_case) = self.parse_find_query(query);
        if needle.is_empty() { self.message = "Empty search".to_string(); return; }
        let before = self.tab().cursor;
        let mut ops = Vec::new();
        let mut count = 0usize;
        let mut line_no = 0usize;
        while line_no < self.tab().lines.len() {
            let mut offset = 0usize;
            while let Some(pos) = find_in_line(&self.tab().lines[line_no], &needle, offset, ignore_case) {
                let start = Pos { line: line_no, col: pos };
                let end = Pos { line: line_no, col: pos + needle.len() };
                let deleted = self.apply_delete_range(start, end);
                let end_pos = self.apply_insert_at(start, replacement);
                ops.push(TextOp::Delete { pos: start, text: deleted });
                ops.push(TextOp::Insert { pos: start, text: replacement.to_string() });
                count += 1;
                offset = end_pos.col;
                if replacement.is_empty() && offset >= self.tab().lines[line_no].len() { break; }
                if count >= REPLACE_MATCH_LIMIT { break; }
            }
            if count >= REPLACE_MATCH_LIMIT { break; }
            line_no += 1;
        }
        if count > 0 {
            let after = self.tab().cursor;
            self.push_history(HistoryEntry { ops, before, after });
            self.mark_edited();
            self.message = format!("Replaced {count}");
        } else {
            self.message = "No matches".to_string();
        }
    }

    fn prompt(&mut self, label: &str, default: &str) -> String {
        self.prompt_line(label, default, false, CYAN)
    }

    fn prompt_secret(&mut self, label: &str) -> String {
        self.prompt_line(label, "", true, RED)
    }

    fn prompt_line(&mut self, label: &str, default: &str, secret: bool, alert_color: &str) -> String {
        let mut value = default.to_string();
        let mut cursor = value.chars().count();
        let mut history_at: Option<usize> = None;
        // The prompt line blinks until answered. The editor behind it is painted
        // once; later phases only rewrite the status row so the screen stays still.
        let normal = ansi_style(Some(FG), Some(BG_HIGHLIGHT), true, false, false);
        let alert = ansi_style(Some(BG_DARK), Some(alert_color), true, false, false);
        let mut phase = false;
        let mut last_toggle = Instant::now();
        let mut drawn_phase = true;
        let mut redraw = true;
        let mut base_drawn = false;
        loop {
            let now = Instant::now();
            if now.duration_since(last_toggle) > Duration::from_millis(350) {
                phase = !phase;
                last_toggle = now;
            }
            if self.terminal_resized() {
                base_drawn = false;
                redraw = true;
            }
            if redraw || phase != drawn_phase {
                redraw = false;
                drawn_phase = phase;
                let style = if phase { &alert } else { &normal };
                let shown = if secret { "*".repeat(value.chars().count()) } else { value.clone() };
                let prefix: String = shown.chars().take(cursor.min(shown.chars().count())).collect();
                let text = format!(" az> {label}{shown}");
                let mut out = if !base_drawn {
                    base_drawn = true;
                    self.frame(false)
                } else {
                    String::new()
                };
                out.push_str(&format!("\x1b[{};1H{}{}\x1b[0m", self.status_line, style, fit_plain(&text, self.cols)));
                let cursor_col = min(self.cols, 6 + label.len() + visual_width(&prefix)).max(1);
                out.push_str(&format!("\x1b[{};{}H\x1b[?25h", self.status_line, cursor_col));
                print!("{out}");
                let _ = io::stdout().flush();
            }
            let key = match self.read_key() {
                Ok(Some(k)) => k,
                _ => continue,
            };
            match key.as_str() {
                "\r" | "\n" => {
                    if !secret {
                        let trimmed = value.trim();
                        if !trimmed.is_empty() && self.prompt_history.last().map(String::as_str) != Some(trimmed) {
                            self.prompt_history.push(trimmed.to_string());
                            if self.prompt_history.len() > 50 {
                                self.prompt_history.remove(0);
                            }
                        }
                    }
                    return value;
                }
                "\x1b" => return String::new(),
                "\x1b[A" if !secret && !self.prompt_history.is_empty() => {
                    let i = history_at.unwrap_or(self.prompt_history.len()).saturating_sub(1);
                    history_at = Some(i);
                    value = self.prompt_history[i].clone();
                    cursor = value.chars().count();
                }
                "\x1b[B" if !secret => {
                    if let Some(i) = history_at {
                        if i + 1 >= self.prompt_history.len() {
                            history_at = None;
                            value.clear();
                            cursor = 0;
                        } else {
                            history_at = Some(i + 1);
                            value = self.prompt_history[i + 1].clone();
                            cursor = value.chars().count();
                        }
                    }
                }
                _ => {
                    if apply_line_edit(&mut value, &mut cursor, &key) {
                        history_at = None;
                    }
                }
            }
            redraw = true;
        }
    }

    fn quick_open(&mut self) {
        let files = self.collect_quick_open_files(QUICK_OPEN_LIMIT);
        let mut symbols = Vec::new();
        let mut symbol_at = 0usize;
        let mut query = String::new();
        let mut selected = 0usize;
        let mut base_dirty = true;
        let mut dialog_dirty = true;
        let mut seen = String::new();
        self.message = "Quick open".to_string();
        loop {
            if symbol_at < files.len() && symbols.len() < QUICK_OPEN_LIMIT {
                let next = min(files.len(), symbol_at + 20);
                symbols.extend(self.collect_quick_open_symbols(&files[symbol_at..next], QUICK_OPEN_LIMIT - symbols.len()));
                symbol_at = next;
            }
            let (bare_line, q, line) = parse_quick_open_query(&query);
            let matches = if bare_line { Vec::new() } else { self.filter_quick_open_items(&files, &symbols, &q) };
            selected = min(selected, matches.len().saturating_sub(1));
            let fingerprint = format!(
                "{query}|{selected}|{}",
                matches.iter().map(|m| format!("{} {}", m.label, m.detail)).collect::<Vec<_>>().join("\n")
            );
            if fingerprint != seen {
                seen = fingerprint;
                dialog_dirty = true;
            }
            if self.terminal_resized() || current_minute() != self.cached_clock_minute {
                base_dirty = true;
                dialog_dirty = true;
            }
            if dialog_dirty {
                let dialog = self.quick_open_dialog(&query, &matches, selected);
                let _ = self.present_overlay(&dialog, base_dirty);
                base_dirty = false;
                dialog_dirty = false;
            }
            // Non-blocking so symbol chunks keep scanning between keystrokes.
            // A wake with no key and no new rows does not repaint.
            let key = match self.read_key() {
                Ok(Some(k)) => k,
                Ok(None) => continue,
                Err(_) => return,
            };
            let key = match self.picker_mouse(&key, selected, matches.len()) {
                PickerMouse::NotMouse => key,
                PickerMouse::Handled(s) => { selected = s; continue; }
                PickerMouse::Cancel => { self.message = "Quick open cancelled".to_string(); return; }
                PickerMouse::Activate(i) => { selected = i; "\n".to_string() }
            };
            match key.as_str() {
                "\r" | "\n" => {
                    if bare_line {
                        if let Some(n) = line { self.go_to_line(n); }
                    } else if let Some(item) = matches.get(selected) {
                        if let Some(path) = &item.path {
                            self.open_file(path.clone(), false);
                            if let Some(n) = item.line { self.go_to_line(n); }
                        }
                    } else {
                        self.message = "No match".to_string();
                    }
                    return;
                }
                "\x1b" => { self.message = "Quick open cancelled".to_string(); return; }
                "\x1b[A" | "\x10" => selected = selected.saturating_sub(1),
                "\x1b[B" | "\x0e" => selected = min(matches.len().saturating_sub(1), selected + 1),
                "\x7f" | "\x08" => { remove_last_char(&mut query); selected = 0; }
                "\x15" => { query.clear(); selected = 0; }
                _ => {
                    if let Some(pasted) = key.strip_prefix("\0AZPASTE:") {
                        query.push_str(&pasted.replace('\r', " ").replace('\n', " "));
                        selected = 0;
                    } else if is_printable(&key) {
                        query.push_str(&key);
                        selected = 0;
                    }
                }
            }
        }
    }

    fn collect_quick_open_files(&self, limit: usize) -> Vec<PickerItem> {
        let root = self.root.clone();
        self.collect_files_under(&root, limit)
    }

    fn collect_files_under(&self, dir: &Path, limit: usize) -> Vec<PickerItem> {
        let mut out = Vec::new();
        let mut stack = vec![(dir.to_path_buf(), workspace::Ignore::parent_rules(&self.root, dir))];
        let boundary = fs::canonicalize(dir).ok();
        while let Some((dir, parents)) = stack.pop() {
            if out.len() >= limit { break; }
            let Ok(read) = fs::read_dir(&dir) else { continue; };
            let rules = parents.enter(&dir);
            let mut dirs = Vec::new();
            let mut files = Vec::new();
            for entry in read.flatten() {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else { continue; };
                if rules.hides(&path, kind.is_dir(), self.include_ignored) { continue; }
                if kind.is_dir() { dirs.push(path); }
                else if kind.is_file() || (kind.is_symlink() && path.is_file() && fs::canonicalize(&path).ok()
                    .zip(boundary.as_ref()).is_some_and(|(target, base)| target.starts_with(base))) {
                    files.push(path);
                }
            }
            dirs.sort_by_key(|p| p.to_string_lossy().to_ascii_lowercase());
            dirs.reverse();
            for d in dirs { stack.push((d, rules.clone())); }
            files.sort_by_key(|p| p.to_string_lossy().to_ascii_lowercase());
            for p in files {
                let label = relative_path(&self.root, &p);
                out.push(PickerItem { label, detail: "file".to_string(), path: Some(p), line: None, action: None });
                if out.len() >= limit { break; }
            }
        }
        out.sort_by_key(|i| i.label.to_ascii_lowercase());
        out
    }

    fn collect_quick_open_symbols(&self, files: &[PickerItem], limit: usize) -> Vec<PickerItem> {
        let mut out = Vec::new();
        for file in files.iter().take(600) {
            if out.len() >= limit { break; }
            let Some(path) = &file.path else { continue; };
            let syntax = SyntaxMode::from_path(Some(path));
            if !plugins::is_programming_mode(syntax) { continue; }
            let Ok(meta) = fs::metadata(path) else { continue; };
            if meta.len() > 1024 * 1024 { continue; }
            let Ok(text) = fs::read_to_string(path) else { continue; };
            for (name, line) in extract_symbols(&text, syntax) {
                out.push(PickerItem {
                    label: format!("{}  #{}", file.label, name),
                    detail: format!("symbol line {line}"),
                    path: Some(path.clone()),
                    line: Some(line),
                    action: None,
                });
                if out.len() >= limit { break; }
            }
        }
        out
    }

    fn filter_quick_open_items(&self, files: &[PickerItem], symbols: &[PickerItem], query: &str) -> Vec<PickerItem> {
        let items: Vec<&PickerItem> = files.iter().chain(symbols.iter()).collect();
        if query.trim().is_empty() { return files.iter().take(14).cloned().collect(); }
        let mut ranked: Vec<(i32, PickerItem)> = Vec::new();
        for item in items {
            if let Some(score) = quick_score(&format!("{} {}", item.label, item.detail), query) {
                ranked.push((score, item.clone()));
            }
        }
        ranked.sort_by_key(|x| x.0);
        ranked.into_iter().map(|x| x.1).take(14).collect()
    }

    fn quick_open_dialog(&self, query: &str, matches: &[PickerItem], selected: usize) -> String {
        let (_, highlight, _) = parse_quick_open_query(query);
        self.simple_picker_string(
            " Quick Open ",
            query,
            "type file, symbol, file:line, or :line",
            matches,
            selected,
            "No matching files",
            &highlight,
        )
    }

    fn command_palette(&mut self) {
        self.command_palette_query("");
    }

    /// Palette with an initial filter (e.g. `Alt+L` opens it prefilled with
    /// `set ` so every language is one keypress away).
    fn command_palette_query(&mut self, initial: &str) {
        let commands = self.command_items();
        let mut query = initial.to_string();
        let mut selected = 0usize;
        self.message = "Command palette".to_string();
        loop {
            let matches = self.filter_command_items(&commands, &query);
            selected = min(selected, matches.len().saturating_sub(1));
            let dialog = self.simple_picker_string(" Command Palette ", &query, "type a command", &matches, selected, "No matching commands", &query);
            let _ = self.present_overlay(&dialog, true);
            let key = self.read_key_blocking().unwrap_or_default();
            let key = match self.picker_mouse(&key, selected, matches.len()) {
                PickerMouse::NotMouse => key,
                PickerMouse::Handled(s) => { selected = s; continue; }
                PickerMouse::Cancel => { self.message = "Command cancelled".to_string(); return; }
                PickerMouse::Activate(i) => { selected = i; "\n".to_string() }
            };
            match key.as_str() {
                "\r" | "\n" => {
                    if let Some(item) = matches.get(selected) {
                        if let Some(action) = &item.action { self.run_command(action); }
                    }
                    return;
                }
                "\x1b" => { self.message = "Command cancelled".to_string(); return; }
                "\x1b[A" | "\x10" => selected = selected.saturating_sub(1),
                "\x1b[B" | "\x0e" => selected = min(matches.len().saturating_sub(1), selected + 1),
                "\x7f" | "\x08" => { remove_last_char(&mut query); selected = 0; }
                "\x15" => { query.clear(); selected = 0; }
                _ => {
                    if let Some(pasted) = key.strip_prefix("\0AZPASTE:") {
                        query.push_str(&pasted.replace('\r', " ").replace('\n', " "));
                        selected = 0;
                    } else if is_printable(&key) {
                        query.push_str(&key);
                        selected = 0;
                    }
                }
            }
        }
    }

    fn shortcut_items(&self) -> Vec<PickerItem> {
        shortcut_defs().iter().map(|(l, d)| PickerItem { label: (*l).to_string(), detail: (*d).to_string(), path: None, line: None, action: None }).collect()
    }

    fn shortcuts_dialog(&mut self) {
        let shortcuts = self.shortcut_items();
        let mut query = String::new();
        let mut selected = 0usize;
        self.message = "Keyboard shortcuts".to_string();
        loop {
            let matches = self.filter_command_items(&shortcuts, &query);
            selected = min(selected, matches.len().saturating_sub(1));
            let dialog = self.simple_picker_string(" Keyboard Shortcuts ", &query, "type to filter (Enter/Esc closes)", &matches, selected, "No matching shortcuts", &query);
            let _ = self.present_overlay(&dialog, true);
            let key = self.read_key_blocking().unwrap_or_default();
            let key = match self.picker_mouse(&key, selected, matches.len()) {
                PickerMouse::NotMouse => key,
                PickerMouse::Handled(s) => { selected = s; continue; }
                PickerMouse::Cancel => { self.message = "Shortcuts closed".to_string(); return; }
                PickerMouse::Activate(i) => { selected = i; "\n".to_string() }
            };
            match key.as_str() {
                "\r" | "\n" | "\x1b" => { self.message = "Shortcuts closed".to_string(); return; }
                "\x1b[A" | "\x10" => selected = selected.saturating_sub(1),
                "\x1b[B" | "\x0e" => selected = min(matches.len().saturating_sub(1), selected + 1),
                "\x7f" | "\x08" => { remove_last_char(&mut query); selected = 0; }
                "\x15" => { query.clear(); selected = 0; }
                _ => {
                    if let Some(pasted) = key.strip_prefix("\0AZPASTE:") {
                        query.push_str(&pasted.replace('\r', " ").replace('\n', " "));
                        selected = 0;
                    } else if is_printable(&key) {
                        query.push_str(&key);
                        selected = 0;
                    }
                }
            }
        }
    }

    fn command_items(&self) -> Vec<PickerItem> {
        // Every label carries its shortcut in parantes: direct keys for all
        // action commands, and the `set <name>` palette query for the 150+
        // language leaves (one command each would need 150 keys). `Alt+L`
        // opens this palette prefilled with `set `.
        let defs = [
            ("Save (Ctrl+S)", "save current tab", "save"),
            ("Save as (Alt+S)", "save current tab to a new path", "save-as"),
            ("New file (Alt+N)", "create file in project", "new-file"),
            ("New folder (Alt+M)", "create folder in project", "new-folder"),
            ("Rename (F2)", "rename selected file or folder", "rename-path"),
            ("Delete (Alt+D)", "delete selected file or folder, asks first", "delete-path"),
            ("Go to line (Ctrl+G)", "jump to a line number", "go-line"),
            ("Go to Start of Line (Home)", "caret to first character", "go-line-start"),
            ("Go to End of Line (End)", "caret past last character", "go-line-end"),
            ("Go to Start of File (Ctrl+Home)", "first line, Alt+Up also works", "go-file-top"),
            ("Go to End of File (Ctrl+End)", "last line, Alt+Down also works", "go-file-bottom"),
            ("Welcome (Alt+W)", "show the welcome dialog", "welcome"),
            ("Author (palette)", "az creator and contact details", "author"),
            ("Contact (palette)", "author contact details", "contact"),
            ("Support (palette)", "support contact details", "support"),
            ("Check for update (Alt+U)", "check GitHub for a newer release", "check-update"),
            ("Undo (Ctrl+Z)", "undo last edit", "undo"),
            ("Redo (Ctrl+Y)", "redo, Ctrl+Shift+Z also works", "redo"),
            ("Select all (Ctrl+A)", "select whole file", "select-all"),
            ("Find in files (Ctrl+Shift+O)", "search project files, %term = case-sensitive", "project-search"),
            ("Replace in files (Ctrl+Shift+H)", "search and replace across project", "replace-in-files"),
            ("Set syntax … (Alt+L)", "menu: filter to a language, then Enter", "set-syntax-menu"),
            ("Set syntax PHP", "force current tab to PHP", "set-syntax-php"),
            ("Set syntax Blade", "force current tab to Blade", "set-syntax-blade"),
            ("Set syntax HTML", "force current tab to HTML", "set-syntax-html"),
            ("Set syntax CSS", "force current tab to CSS", "set-syntax-css"),
            ("Set syntax JavaScript", "force current tab to JavaScript", "set-syntax-javascript"),
            ("Set syntax TypeScript", "force current tab to TypeScript", "set-syntax-typescript"),
            ("Set syntax XML", "force current tab to XML", "set-syntax-xml"),
            ("Set syntax Markdown", "force current tab to Markdown", "set-syntax-markdown"),
            ("Set syntax JSON", "force current tab to JSON", "set-syntax-json"),
            ("Set syntax TOML", "force current tab to TOML", "set-syntax-toml"),
            ("Set syntax YAML", "force current tab to YAML", "set-syntax-yaml"),
            ("Set syntax Bash", "force current tab to Shell", "set-syntax-bash"),
            ("Set syntax Dotenv", "force current tab to .env", "set-syntax-dotenv"),
            ("Set syntax INI", "force current tab to INI/conf", "set-syntax-ini"),
            ("Set syntax Log", "force current tab to log view", "set-syntax-log"),
            ("Set syntax Rust", "force current tab to Rust", "set-syntax-rust"),
            ("Set syntax Nginx", "force current tab to Nginx", "set-syntax-nginx"),
            ("Set syntax Apache", "force current tab to Apache", "set-syntax-apache"),
            ("Set syntax Dockerfile", "force current tab to Dockerfile", "set-syntax-dockerfile"),
            ("Set syntax Systemd", "force current tab to systemd", "set-syntax-systemd"),
            ("Set syntax SQL", "force current tab to SQL", "set-syntax-sql"),
            ("Set syntax Python", "force current tab to Python", "set-syntax-python"),
            ("Set syntax Java", "force current tab to Java", "set-syntax-java"),
            ("Set syntax C#", "force current tab to C#", "set-syntax-csharp"),
            ("Set syntax C++", "force current tab to C++", "set-syntax-cpp"),
            ("Set syntax C", "force current tab to C", "set-syntax-c"),
            ("Set syntax Go", "force current tab to Go", "set-syntax-go"),
            ("Set syntax Kotlin", "force current tab to Kotlin", "set-syntax-kotlin"),
            ("Set syntax Swift", "force current tab to Swift", "set-syntax-swift"),
            ("Set syntax Ruby", "force current tab to Ruby", "set-syntax-ruby"),
            ("Set syntax Dart", "force current tab to Dart", "set-syntax-dart"),
            ("Set syntax Scala", "force current tab to Scala", "set-syntax-scala"),
            ("Set syntax R", "force current tab to R", "set-syntax-r"),
            ("Set syntax Lua", "force current tab to Lua", "set-syntax-lua"),
            ("Set syntax Perl", "force current tab to Perl", "set-syntax-perl"),
            ("Set syntax Haskell", "force current tab to Haskell", "set-syntax-haskell"),
            ("Set syntax Elixir", "force current tab to Elixir", "set-syntax-elixir"),
            ("Set syntax Clojure", "force current tab to Clojure", "set-syntax-clojure"),
            ("Set syntax Zig", "force current tab to Zig", "set-syntax-zig"),
            ("Set syntax Julia", "force current tab to Julia", "set-syntax-julia"),
            ("Set syntax Objective-C", "force current tab to Objective-C", "set-syntax-objc"),
            ("Set syntax Makefile", "force current tab to Makefile", "set-syntax-makefile"),
            ("Set syntax CMake", "force current tab to CMake", "set-syntax-cmake"),
            ("Set syntax PowerShell", "force current tab to PowerShell", "set-syntax-powershell"),
            ("Set syntax Proto", "force current tab to Protobuf", "set-syntax-proto"),
            ("Set syntax GraphQL", "force current tab to GraphQL", "set-syntax-graphql"),
            ("Set syntax Terraform", "force current tab to Terraform", "set-syntax-terraform"),
            ("Set syntax Vue", "force current tab to Vue", "set-syntax-vue"),
            ("Set syntax Svelte", "force current tab to Svelte", "set-syntax-svelte"),
            ("Set syntax Asm", "force current tab to Assembly", "set-syntax-asm"),
            ("Set syntax TeX", "force current tab to LaTeX", "set-syntax-tex"),
            ("Set syntax Erlang", "force current tab to Erlang", "set-syntax-erlang"),
            ("Set syntax Solidity", "force current tab to Solidity", "set-syntax-solidity"),
            ("Set syntax Ada", "force current tab to Ada", "set-syntax-ada"),
            ("Set syntax Arduino", "force current tab to Arduino", "set-syntax-arduino"),
            ("Set syntax AsciiDoc", "force current tab to AsciiDoc", "set-syntax-asciidoc"),
            ("Set syntax ATS", "force current tab to ATS", "set-syntax-ats"),
            ("Set syntax Awk", "force current tab to Awk", "set-syntax-awk"),
            ("Set syntax Batch", "force current tab to Batch", "set-syntax-batch"),
            ("Set syntax B", "force current tab to B", "set-syntax-b"),
            ("Set syntax Caddyfile", "force current tab to Caddyfile", "set-syntax-caddyfile"),
            ("Set syntax Cake", "force current tab to Cake", "set-syntax-cake"),
            ("Set syntax CoffeeScript", "force current tab to CoffeeScript", "set-syntax-coffeescript"),
            ("Set syntax Conky", "force current tab to Conky", "set-syntax-conky"),
            ("Set syntax Crontab", "force current tab to Crontab", "set-syntax-crontab"),
            ("Set syntax Crystal", "force current tab to Crystal", "set-syntax-crystal"),
            ("Set syntax CUDA", "force current tab to CUDA", "set-syntax-cuda"),
            ("Set syntax Cython", "force current tab to Cython", "set-syntax-cython"),
            ("Set syntax D", "force current tab to D", "set-syntax-d"),
            ("Set syntax Graphviz", "force current tab to Graphviz", "set-syntax-dot"),
            ("Set syntax Ebuild", "force current tab to Ebuild", "set-syntax-ebuild"),
            ("Set syntax Elm", "force current tab to Elm", "set-syntax-elm"),
            ("Set syntax ERB", "force current tab to ERB", "set-syntax-erb"),
            ("Set syntax Portage", "force current tab to Portage", "set-syntax-portage"),
            ("Set syntax Fish", "force current tab to Fish", "set-syntax-fish"),
            ("Set syntax Forth", "force current tab to Forth", "set-syntax-forth"),
            ("Set syntax Fortran", "force current tab to Fortran", "set-syntax-fortran"),
            ("Set syntax FreeBSD kernel", "force current tab to FreeBSD kernel", "set-syntax-freebsd"),
            ("Set syntax F#", "force current tab to F#", "set-syntax-fsharp"),
            ("Set syntax GDScript", "force current tab to GDScript", "set-syntax-gdscript"),
            ("Set syntax Gemini", "force current tab to Gemini", "set-syntax-gemini"),
            ("Set syntax Git commit", "force current tab to Git commit", "set-syntax-git-commit"),
            ("Set syntax Git config", "force current tab to Git config", "set-syntax-git-config"),
            ("Set syntax Git rebase", "force current tab to Git rebase", "set-syntax-git-rebase"),
            ("Set syntax Gleam", "force current tab to Gleam", "set-syntax-gleam"),
            ("Set syntax GLSL", "force current tab to GLSL", "set-syntax-glsl"),
            ("Set syntax Gnuplot", "force current tab to Gnuplot", "set-syntax-gnuplot"),
            ("Set syntax Go doc", "force current tab to Go doc", "set-syntax-godoc"),
            ("Set syntax Golo", "force current tab to Golo", "set-syntax-golo"),
            ("Set syntax Go mod", "force current tab to Go mod", "set-syntax-gomod"),
            ("Set syntax Groff", "force current tab to Groff", "set-syntax-groff"),
            ("Set syntax Groovy", "force current tab to Groovy", "set-syntax-groovy"),
            ("Set syntax Haml", "force current tab to Haml", "set-syntax-haml"),
            ("Set syntax Hare", "force current tab to Hare", "set-syntax-hare"),
            ("Set syntax HolyC", "force current tab to HolyC", "set-syntax-hc"),
            ("Set syntax Inputrc", "force current tab to Inputrc", "set-syntax-inputrc"),
            ("Set syntax Jinja2", "force current tab to Jinja2", "set-syntax-jinja2"),
            ("Set syntax Jsonnet", "force current tab to Jsonnet", "set-syntax-jsonnet"),
            ("Set syntax Just", "force current tab to Just", "set-syntax-just"),
            ("Set syntax Keymap", "force current tab to Keymap", "set-syntax-keymap"),
            ("Set syntax Kickstart", "force current tab to Kickstart", "set-syntax-kickstart"),
            ("Set syntax Kvlang", "force current tab to Kvlang", "set-syntax-kvlang"),
            ("Set syntax Ledger", "force current tab to Ledger", "set-syntax-ledger"),
            ("Set syntax LFE", "force current tab to LFE", "set-syntax-lfe"),
            ("Set syntax LilyPond", "force current tab to LilyPond", "set-syntax-lilypond"),
            ("Set syntax Lisp", "force current tab to Lisp", "set-syntax-lisp"),
            ("Set syntax Mail", "force current tab to Mail", "set-syntax-mail"),
            ("Set syntax Man page", "force current tab to Man page", "set-syntax-man"),
            ("Set syntax MC (sendmail)", "force current tab to MC (sendmail)", "set-syntax-mc"),
            ("Set syntax Meson", "force current tab to Meson", "set-syntax-meson"),
            ("Set syntax Micro config", "force current tab to Micro config", "set-syntax-micro"),
            ("Set syntax MPD config", "force current tab to MPD config", "set-syntax-mpd"),
            ("Set syntax MSBuild", "force current tab to MSBuild", "set-syntax-msbuild"),
            ("Set syntax Nanorc", "force current tab to Nanorc", "set-syntax-nanorc"),
            ("Set syntax nftables", "force current tab to nftables", "set-syntax-nftables"),
            ("Set syntax Nim", "force current tab to Nim", "set-syntax-nim"),
            ("Set syntax Nix", "force current tab to Nix", "set-syntax-nix"),
            ("Set syntax Nushell", "force current tab to Nushell", "set-syntax-nu"),
            ("Set syntax OCaml", "force current tab to OCaml", "set-syntax-ocaml"),
            ("Set syntax Octave", "force current tab to Octave", "set-syntax-octave"),
            ("Set syntax Odin", "force current tab to Odin", "set-syntax-odin"),
            ("Set syntax Pascal", "force current tab to Pascal", "set-syntax-pascal"),
            ("Set syntax Patch", "force current tab to Patch", "set-syntax-patch"),
            ("Set syntax pkg-config", "force current tab to pkg-config", "set-syntax-pkg-config"),
            ("Set syntax PEG", "force current tab to PEG", "set-syntax-peg"),
            ("Set syntax PO file", "force current tab to PO file", "set-syntax-po"),
            ("Set syntax Pony", "force current tab to Pony", "set-syntax-pony"),
            ("Set syntax POV-Ray", "force current tab to POV-Ray", "set-syntax-pov"),
            ("Set syntax Privoxy", "force current tab to Privoxy", "set-syntax-privoxy"),
            ("Set syntax PRQL", "force current tab to PRQL", "set-syntax-prql"),
            ("Set syntax Puppet", "force current tab to Puppet", "set-syntax-puppet"),
            ("Set syntax Raku", "force current tab to Raku", "set-syntax-raku"),
            ("Set syntax Ren'Py", "force current tab to Ren'Py", "set-syntax-renpy"),
            ("Set syntax RPM spec", "force current tab to RPM spec", "set-syntax-rpmspec"),
            ("Set syntax reST", "force current tab to reST", "set-syntax-rst"),
            ("Set syntax Sage", "force current tab to Sage", "set-syntax-sage"),
            ("Set syntax SaltStack", "force current tab to SaltStack", "set-syntax-salt"),
            ("Set syntax Sed", "force current tab to Sed", "set-syntax-sed"),
            ("Set syntax Smalltalk", "force current tab to Smalltalk", "set-syntax-smalltalk"),
            ("Set syntax Stata", "force current tab to Stata", "set-syntax-stata"),
            ("Set syntax Tcl", "force current tab to Tcl", "set-syntax-tcl"),
            ("Set syntax Twig", "force current tab to Twig", "set-syntax-twig"),
            ("Set syntax V", "force current tab to V", "set-syntax-v"),
            ("Set syntax Vala", "force current tab to Vala", "set-syntax-vala"),
            ("Set syntax Verilog", "force current tab to Verilog", "set-syntax-verilog"),
            ("Set syntax VHDL", "force current tab to VHDL", "set-syntax-vhdl"),
            ("Set syntax Vimscript", "force current tab to Vimscript", "set-syntax-vi"),
            ("Set syntax Xresources", "force current tab to Xresources", "set-syntax-xresources"),
            ("Set syntax Yum repo", "force current tab to Yum repo", "set-syntax-yum"),
            ("Set syntax ZScript", "force current tab to ZScript", "set-syntax-zscript"),
            ("Set syntax OpenSCAD", "force current tab to OpenSCAD", "set-syntax-openscad"),
            ("Set syntax Auto", "use file extension again", "set-syntax-auto"),
            ("Set syntax Plain", "punctuation highlight and striped rows", "set-syntax-plain"),
            ("Find in current file (Ctrl+F)", "find dialog, %term = case-sensitive", "find"),
            ("Replace in current file (Ctrl+R)", "search and replace dialog", "replace"),
            ("Toggle sidebar (Ctrl+H)", "hide/show tree, tree focus", "toggle-tree"),
            ("Toggle include ignored files (palette)", "tree, quick open and project search", "toggle-ignored"),
            ("Recent files (palette)", "reopen recently viewed project files", "recent-files"),
            ("Focus tree/editor (Ctrl+T)", "switch focus", "focus-tree"),
            ("Toggle word wrap (Alt+Z)", "soft-fold long lines", "toggle-wrap"),
            ("RTL Mode", "right-align editor text, Alt+R", "toggle-rtl"),
            ("Autosave", "save open files automatically, Alt+A", "toggle-autosave"),
            ("Indent with Tabs (Alt+T)", "Tab + auto-indent insert tab, all languages", "indent-tabs"),
            ("Indent with Spaces, 4 (Alt+I)", "Tab + auto-indent insert 4 spaces, all languages", "indent-spaces"),
            ("Format selection or file (Alt+F)", "re-indent with Tabs/Spaces setting", "format-indent"),
            ("Close tab (Ctrl+D)", "close, asks if modified", "close-tab"),
            ("Keyboard shortcuts (Ctrl+K)", "searchable list", "help"),
            ("Quit (Ctrl+Q)", "quit, asks if any tab modified", "quit"),
        ];
        defs.iter().map(|(l, d, a)| {
            // Dynamic on/off labels plus the `set <name>` filter hint for the
            // language leaves, so every row shows its keyboard path.
            let label = if *a == "toggle-rtl" {
                (if self.rtl { "Disable RTL Mode (Alt+R)" } else { "Enable RTL Mode (Alt+R)" }).to_string()
            } else if *a == "toggle-autosave" {
                (if self.autosave { "Disable autosave (Alt+A)" } else { "Enable autosave (Alt+A)" }).to_string()
            } else if *a != "set-syntax-menu" {
                if let Some(rest) = a.strip_prefix("set-syntax-") {
                    format!("{l} (set {rest})")
                } else {
                    l.to_string()
                }
            } else {
                l.to_string()
            };
            PickerItem { label, detail: (*d).to_string(), path: None, line: None, action: Some((*a).to_string()) }
        }).collect()
    }

    fn filter_command_items(&self, commands: &[PickerItem], query: &str) -> Vec<PickerItem> {
        if query.trim().is_empty() { return commands.iter().take(18).cloned().collect(); }
        let mut ranked = Vec::new();
        for cmd in commands {
            if let Some(score) = quick_score(&format!("{} {}", cmd.label, cmd.detail), query) {
                ranked.push((score, cmd.clone()));
            }
        }
        ranked.sort_by_key(|x| x.0);
        ranked.into_iter().map(|x| x.1).take(12).collect()
    }

    fn run_command(&mut self, action: &str) {
        match action {
            "save" => self.save_current_tab(),
            "save-as" => self.save_current_tab_as(),
            "new-file" => self.create_file_prompt(None),
            "new-folder" => self.create_folder_prompt(None),
            "rename-path" => self.rename_tree_path_prompt(true),
            "delete-path" => self.delete_tree_path_prompt(true),
            "go-line" => self.go_to_line_prompt(),
            "go-line-start" => self.go_to_line_start(),
            "go-line-end" => self.go_to_line_end(),
            "go-file-top" => self.go_to_file_top(false),
            "go-file-bottom" => self.go_to_file_bottom(false),
            "project-search" => self.project_search_prompt(),
            "set-syntax-menu" => self.command_palette_query("set "),
            "replace-in-files" => self.replace_in_files_prompt(),
            "set-syntax-php" => self.set_current_syntax(Some(SyntaxMode::Php)),
            "set-syntax-blade" => self.set_current_syntax(Some(SyntaxMode::Blade)),
            "set-syntax-html" => self.set_current_syntax(Some(SyntaxMode::Html)),
            "set-syntax-css" => self.set_current_syntax(Some(SyntaxMode::Css)),
            "set-syntax-javascript" => self.set_current_syntax(Some(SyntaxMode::JavaScript)),
            "set-syntax-typescript" => self.set_current_syntax(Some(SyntaxMode::TypeScript)),
            "set-syntax-xml" => self.set_current_syntax(Some(SyntaxMode::Xml)),
            "set-syntax-markdown" => self.set_current_syntax(Some(SyntaxMode::Markdown)),
            "set-syntax-json" => self.set_current_syntax(Some(SyntaxMode::Json)),
            "set-syntax-toml" => self.set_current_syntax(Some(SyntaxMode::Toml)),
            "set-syntax-yaml" => self.set_current_syntax(Some(SyntaxMode::Yaml)),
            "set-syntax-bash" => self.set_current_syntax(Some(SyntaxMode::Bash)),
            "set-syntax-dotenv" => self.set_current_syntax(Some(SyntaxMode::Dotenv)),
            "set-syntax-ini" => self.set_current_syntax(Some(SyntaxMode::Ini)),
            "set-syntax-log" => self.set_current_syntax(Some(SyntaxMode::Log)),
            "set-syntax-rust" => self.set_current_syntax(Some(SyntaxMode::Rust)),
            "set-syntax-nginx" => self.set_current_syntax(Some(SyntaxMode::Nginx)),
            "set-syntax-apache" => self.set_current_syntax(Some(SyntaxMode::Apache)),
            "set-syntax-dockerfile" => self.set_current_syntax(Some(SyntaxMode::Dockerfile)),
            "set-syntax-systemd" => self.set_current_syntax(Some(SyntaxMode::Systemd)),
            "set-syntax-sql" => self.set_current_syntax(Some(SyntaxMode::Sql)),
            "set-syntax-python" => self.set_current_syntax(Some(SyntaxMode::Python)),
            "set-syntax-java" => self.set_current_syntax(Some(SyntaxMode::Java)),
            "set-syntax-csharp" => self.set_current_syntax(Some(SyntaxMode::Csharp)),
            "set-syntax-cpp" => self.set_current_syntax(Some(SyntaxMode::Cpp)),
            "set-syntax-c" => self.set_current_syntax(Some(SyntaxMode::C)),
            "set-syntax-go" => self.set_current_syntax(Some(SyntaxMode::Go)),
            "set-syntax-kotlin" => self.set_current_syntax(Some(SyntaxMode::Kotlin)),
            "set-syntax-swift" => self.set_current_syntax(Some(SyntaxMode::Swift)),
            "set-syntax-ruby" => self.set_current_syntax(Some(SyntaxMode::Ruby)),
            "set-syntax-dart" => self.set_current_syntax(Some(SyntaxMode::Dart)),
            "set-syntax-scala" => self.set_current_syntax(Some(SyntaxMode::Scala)),
            "set-syntax-r" => self.set_current_syntax(Some(SyntaxMode::R)),
            "set-syntax-lua" => self.set_current_syntax(Some(SyntaxMode::Lua)),
            "set-syntax-perl" => self.set_current_syntax(Some(SyntaxMode::Perl)),
            "set-syntax-haskell" => self.set_current_syntax(Some(SyntaxMode::Haskell)),
            "set-syntax-elixir" => self.set_current_syntax(Some(SyntaxMode::Elixir)),
            "set-syntax-clojure" => self.set_current_syntax(Some(SyntaxMode::Clojure)),
            "set-syntax-zig" => self.set_current_syntax(Some(SyntaxMode::Zig)),
            "set-syntax-julia" => self.set_current_syntax(Some(SyntaxMode::Julia)),
            "set-syntax-objc" => self.set_current_syntax(Some(SyntaxMode::Objc)),
            "set-syntax-makefile" => self.set_current_syntax(Some(SyntaxMode::Makefile)),
            "set-syntax-cmake" => self.set_current_syntax(Some(SyntaxMode::Cmake)),
            "set-syntax-powershell" => self.set_current_syntax(Some(SyntaxMode::Powershell)),
            "set-syntax-proto" => self.set_current_syntax(Some(SyntaxMode::Proto)),
            "set-syntax-graphql" => self.set_current_syntax(Some(SyntaxMode::Graphql)),
            "set-syntax-terraform" => self.set_current_syntax(Some(SyntaxMode::Terraform)),
            "set-syntax-vue" => self.set_current_syntax(Some(SyntaxMode::Vue)),
            "set-syntax-svelte" => self.set_current_syntax(Some(SyntaxMode::Svelte)),
            "set-syntax-asm" => self.set_current_syntax(Some(SyntaxMode::Asm)),
            "set-syntax-tex" => self.set_current_syntax(Some(SyntaxMode::Tex)),
            "set-syntax-erlang" => self.set_current_syntax(Some(SyntaxMode::Erlang)),
            "set-syntax-solidity" => self.set_current_syntax(Some(SyntaxMode::Solidity)),
            "set-syntax-ada" => self.set_current_syntax(Some(SyntaxMode::Ada)),
            "set-syntax-arduino" => self.set_current_syntax(Some(SyntaxMode::Arduino)),
            "set-syntax-asciidoc" => self.set_current_syntax(Some(SyntaxMode::Asciidoc)),
            "set-syntax-ats" => self.set_current_syntax(Some(SyntaxMode::Ats)),
            "set-syntax-awk" => self.set_current_syntax(Some(SyntaxMode::Awk)),
            "set-syntax-batch" => self.set_current_syntax(Some(SyntaxMode::Bat)),
            "set-syntax-b" => self.set_current_syntax(Some(SyntaxMode::B)),
            "set-syntax-caddyfile" => self.set_current_syntax(Some(SyntaxMode::Caddyfile)),
            "set-syntax-cake" => self.set_current_syntax(Some(SyntaxMode::Cake)),
            "set-syntax-coffeescript" => self.set_current_syntax(Some(SyntaxMode::Coffeescript)),
            "set-syntax-conky" => self.set_current_syntax(Some(SyntaxMode::Conky)),
            "set-syntax-crontab" => self.set_current_syntax(Some(SyntaxMode::Crontab)),
            "set-syntax-crystal" => self.set_current_syntax(Some(SyntaxMode::Crystal)),
            "set-syntax-cuda" => self.set_current_syntax(Some(SyntaxMode::Cuda)),
            "set-syntax-cython" => self.set_current_syntax(Some(SyntaxMode::Cython)),
            "set-syntax-d" => self.set_current_syntax(Some(SyntaxMode::D)),
            "set-syntax-dot" => self.set_current_syntax(Some(SyntaxMode::Dot)),
            "set-syntax-ebuild" => self.set_current_syntax(Some(SyntaxMode::Ebuild)),
            "set-syntax-elm" => self.set_current_syntax(Some(SyntaxMode::Elm)),
            "set-syntax-erb" => self.set_current_syntax(Some(SyntaxMode::Erb)),
            "set-syntax-portage" => self.set_current_syntax(Some(SyntaxMode::Etcportage)),
            "set-syntax-fish" => self.set_current_syntax(Some(SyntaxMode::Fish)),
            "set-syntax-forth" => self.set_current_syntax(Some(SyntaxMode::Forth)),
            "set-syntax-fortran" => self.set_current_syntax(Some(SyntaxMode::Fortran)),
            "set-syntax-freebsd" => self.set_current_syntax(Some(SyntaxMode::Freebsd)),
            "set-syntax-fsharp" => self.set_current_syntax(Some(SyntaxMode::Fsharp)),
            "set-syntax-gdscript" => self.set_current_syntax(Some(SyntaxMode::Gdscript)),
            "set-syntax-gemini" => self.set_current_syntax(Some(SyntaxMode::Gemini)),
            "set-syntax-git-commit" => self.set_current_syntax(Some(SyntaxMode::Gitcommit)),
            "set-syntax-git-config" => self.set_current_syntax(Some(SyntaxMode::Gitconfig)),
            "set-syntax-git-rebase" => self.set_current_syntax(Some(SyntaxMode::Gitrebase)),
            "set-syntax-gleam" => self.set_current_syntax(Some(SyntaxMode::Gleam)),
            "set-syntax-glsl" => self.set_current_syntax(Some(SyntaxMode::Glsl)),
            "set-syntax-gnuplot" => self.set_current_syntax(Some(SyntaxMode::Gnuplot)),
            "set-syntax-godoc" => self.set_current_syntax(Some(SyntaxMode::Godoc)),
            "set-syntax-golo" => self.set_current_syntax(Some(SyntaxMode::Golo)),
            "set-syntax-gomod" => self.set_current_syntax(Some(SyntaxMode::Gomod)),
            "set-syntax-groff" => self.set_current_syntax(Some(SyntaxMode::Groff)),
            "set-syntax-groovy" => self.set_current_syntax(Some(SyntaxMode::Groovy)),
            "set-syntax-haml" => self.set_current_syntax(Some(SyntaxMode::Haml)),
            "set-syntax-hare" => self.set_current_syntax(Some(SyntaxMode::Hare)),
            "set-syntax-hc" => self.set_current_syntax(Some(SyntaxMode::Hc)),
            "set-syntax-inputrc" => self.set_current_syntax(Some(SyntaxMode::Inputrc)),
            "set-syntax-jinja2" => self.set_current_syntax(Some(SyntaxMode::Jinja2)),
            "set-syntax-jsonnet" => self.set_current_syntax(Some(SyntaxMode::Jsonnet)),
            "set-syntax-just" => self.set_current_syntax(Some(SyntaxMode::Justfile)),
            "set-syntax-keymap" => self.set_current_syntax(Some(SyntaxMode::Keymap)),
            "set-syntax-kickstart" => self.set_current_syntax(Some(SyntaxMode::Kickstart)),
            "set-syntax-kvlang" => self.set_current_syntax(Some(SyntaxMode::Kvlang)),
            "set-syntax-ledger" => self.set_current_syntax(Some(SyntaxMode::Ledger)),
            "set-syntax-lfe" => self.set_current_syntax(Some(SyntaxMode::Lfe)),
            "set-syntax-lilypond" => self.set_current_syntax(Some(SyntaxMode::Lilypond)),
            "set-syntax-lisp" => self.set_current_syntax(Some(SyntaxMode::Lisp)),
            "set-syntax-mail" => self.set_current_syntax(Some(SyntaxMode::Mail)),
            "set-syntax-man" => self.set_current_syntax(Some(SyntaxMode::Man)),
            "set-syntax-mc" => self.set_current_syntax(Some(SyntaxMode::Mc)),
            "set-syntax-meson" => self.set_current_syntax(Some(SyntaxMode::Meson)),
            "set-syntax-micro" => self.set_current_syntax(Some(SyntaxMode::Micro)),
            "set-syntax-mpd" => self.set_current_syntax(Some(SyntaxMode::Mpd)),
            "set-syntax-msbuild" => self.set_current_syntax(Some(SyntaxMode::Msbuild)),
            "set-syntax-nanorc" => self.set_current_syntax(Some(SyntaxMode::Nanorc)),
            "set-syntax-nftables" => self.set_current_syntax(Some(SyntaxMode::Nftables)),
            "set-syntax-nim" => self.set_current_syntax(Some(SyntaxMode::Nim)),
            "set-syntax-nix" => self.set_current_syntax(Some(SyntaxMode::Nix)),
            "set-syntax-nu" => self.set_current_syntax(Some(SyntaxMode::Nu)),
            "set-syntax-ocaml" => self.set_current_syntax(Some(SyntaxMode::Ocaml)),
            "set-syntax-octave" => self.set_current_syntax(Some(SyntaxMode::Octave)),
            "set-syntax-odin" => self.set_current_syntax(Some(SyntaxMode::Odin)),
            "set-syntax-pascal" => self.set_current_syntax(Some(SyntaxMode::Pascal)),
            "set-syntax-patch" => self.set_current_syntax(Some(SyntaxMode::Patch)),
            "set-syntax-pkg-config" => self.set_current_syntax(Some(SyntaxMode::Pkgconfig)),
            "set-syntax-peg" => self.set_current_syntax(Some(SyntaxMode::Peg)),
            "set-syntax-po" => self.set_current_syntax(Some(SyntaxMode::Po)),
            "set-syntax-pony" => self.set_current_syntax(Some(SyntaxMode::Pony)),
            "set-syntax-pov" => self.set_current_syntax(Some(SyntaxMode::Pov)),
            "set-syntax-privoxy" => self.set_current_syntax(Some(SyntaxMode::Privoxy)),
            "set-syntax-prql" => self.set_current_syntax(Some(SyntaxMode::Prql)),
            "set-syntax-puppet" => self.set_current_syntax(Some(SyntaxMode::Puppet)),
            "set-syntax-raku" => self.set_current_syntax(Some(SyntaxMode::Raku)),
            "set-syntax-renpy" => self.set_current_syntax(Some(SyntaxMode::Renpy)),
            "set-syntax-rpmspec" => self.set_current_syntax(Some(SyntaxMode::Rpmspec)),
            "set-syntax-rst" => self.set_current_syntax(Some(SyntaxMode::Rest)),
            "set-syntax-sage" => self.set_current_syntax(Some(SyntaxMode::Sage)),
            "set-syntax-salt" => self.set_current_syntax(Some(SyntaxMode::Salt)),
            "set-syntax-sed" => self.set_current_syntax(Some(SyntaxMode::Sed)),
            "set-syntax-smalltalk" => self.set_current_syntax(Some(SyntaxMode::Smalltalk)),
            "set-syntax-stata" => self.set_current_syntax(Some(SyntaxMode::Stata)),
            "set-syntax-tcl" => self.set_current_syntax(Some(SyntaxMode::Tcl)),
            "set-syntax-twig" => self.set_current_syntax(Some(SyntaxMode::Twig)),
            "set-syntax-v" => self.set_current_syntax(Some(SyntaxMode::V)),
            "set-syntax-vala" => self.set_current_syntax(Some(SyntaxMode::Vala)),
            "set-syntax-verilog" => self.set_current_syntax(Some(SyntaxMode::Verilog)),
            "set-syntax-vhdl" => self.set_current_syntax(Some(SyntaxMode::Vhdl)),
            "set-syntax-vi" => self.set_current_syntax(Some(SyntaxMode::Vi)),
            "set-syntax-xresources" => self.set_current_syntax(Some(SyntaxMode::Xresources)),
            "set-syntax-yum" => self.set_current_syntax(Some(SyntaxMode::Yum)),
            "set-syntax-zscript" => self.set_current_syntax(Some(SyntaxMode::Zscript)),
            "set-syntax-openscad" => self.set_current_syntax(Some(SyntaxMode::Scad)),
            "set-syntax-plain" => self.set_current_syntax(Some(SyntaxMode::Plain)),
            "set-syntax-auto" => self.set_current_syntax(None),
            "find" => self.find_prompt(),
            "replace" => self.replace_prompt(),
            "toggle-tree" => self.toggle_sidebar(),
            "focus-tree" => self.toggle_tree_focus(),
            "toggle-ignored" => self.toggle_include_ignored(),
            "recent-files" => self.recent_files_prompt(),
            "toggle-wrap" => self.toggle_word_wrap(),
            "toggle-rtl" => self.toggle_rtl(),
            "toggle-autosave" => self.toggle_autosave(),
            "indent-tabs" => self.set_indent_tabs(),
            "indent-spaces" => self.set_indent_spaces(),
            "format-indent" => self.format_indent(),
            "close-tab" => self.close_current_tab(),
            "welcome" => self.show_welcome_command(),
            "author" | "contact" | "support" => self.show_author_dialog(),
            "check-update" => self.check_for_update_now(),
            "undo" => self.undo(),
            "redo" => self.redo(),
            "select-all" => self.select_all(),
            "help" => self.shortcuts_dialog(),
            "quit" => self.confirm_quit(),
            _ => self.message = "Unknown command".to_string(),
        }
    }

    fn simple_picker_string(&self, title: &str, query: &str, placeholder: &str, matches: &[PickerItem], selected: usize, empty: &str, highlight_query: &str) -> String {
        let frame = picker_frame(self.cols, self.rows);
        let rows = frame.list_rows;
        let panel_width = frame.width;
        let panel_height = frame.height;
        let start_col = frame.start_col;
        let start_row = frame.start_row;
        let inner = panel_width.saturating_sub(2);
        let border = dialog_border();
        let title_style = dialog_title();
        let query_style = dialog_input();
        let body = dialog_body();
        let active = dialog_selected();
        let (shown, caret) = if query.is_empty() {
            (placeholder.to_string(), 0)
        } else {
            field_window(query, query.chars().count(), inner)
        };
        let mut out = String::new();
        out.push_str("\x1b[?25l");
        out.push_str(&format!("\x1b[{start_row};{start_col}H{border}╔{}╗\x1b[0m", "═".repeat(inner)));
        out.push_str(&format!("\x1b[{};{start_col}H{border}║\x1b[0m{BIDI_LRI}{title_style}{}\x1b[0m{BIDI_PDI}{border}║\x1b[0m", start_row + 1, fit_plain(title, inner)));
        out.push_str(&format!("\x1b[{};{start_col}H{border}║\x1b[0m{BIDI_LRI}{query_style}{}\x1b[0m{BIDI_PDI}{border}║\x1b[0m", start_row + 2, fit_plain(&shown, inner)));
        out.push_str(&format!("\x1b[{};{start_col}H{border}╠{}╣\x1b[0m", start_row + 3, "═".repeat(inner)));
        for i in 0..rows {
            let row = start_row + 4 + i;
            let cell = if let Some(item) = matches.get(i) {
                let prefix = if i == selected { " › " } else { "   " };
                let left_plain = format!("{prefix}{}", item.label);
                let right_plain = if item.detail.is_empty() { String::new() } else { format!("  {}", item.detail) };
                let spaces = inner.saturating_sub(visual_width(&left_plain) + visual_width(&right_plain)).max(1);
                let label_ranges = match_bold_ranges(&item.label, highlight_query);
                let (bold_label, bold_detail) = if !label_ranges.is_empty() {
                    (apply_bold_ansi(&item.label, &label_ranges), item.detail.clone())
                } else {
                    let detail_ranges = match_bold_ranges(&item.detail, highlight_query);
                    (item.label.clone(), apply_bold_ansi(&item.detail, &detail_ranges))
                };
                let ansi = format!("{prefix}{bold_label}{}{}", " ".repeat(spaces), if bold_detail.is_empty() { String::new() } else { format!("  {bold_detail}") });
                fit_ansi(&ansi, inner)
            } else if matches.is_empty() && i == 0 {
                fit_plain(&format!("   {empty}"), inner)
            } else {
                fit_plain("", inner)
            };
            let style = if i == selected && matches.get(i).is_some() { &active } else { &body };
            out.push_str(&format!("\x1b[{row};{start_col}H{border}║\x1b[0m{BIDI_LRI}{style}{cell}\x1b[0m{BIDI_PDI}{border}║\x1b[0m"));
        }
        out.push_str(&format!("\x1b[{};{start_col}H{border}╚{}╝\x1b[0m", start_row + panel_height - 1, "═".repeat(inner)));
        let cursor_col = min(self.cols, start_col + 1 + caret).max(1);
        out.push_str(&format!("\x1b[{};{}H\x1b[?25h", start_row + 2, cursor_col));
        out
    }

    fn project_search_prompt(&mut self) {
        let root = self.root.clone();
        self.project_search_prompt_in(root);
    }

    fn project_search_prompt_in(&mut self, scope: PathBuf) {
        let files = self.collect_files_under(&scope, 3000);
        let mut query = String::new();
        let mut active = String::new();
        let mut matches = Vec::new();
        let mut scanned = 0usize;
        let mut selected = 0usize;
        let mut base_dirty = true;
        let mut dialog_dirty = true;
        let mut seen = String::new();
        self.message = "Find in files".to_string();
        loop {
            if query != active {
                active = query.clone();
                matches.clear();
                scanned = 0;
            }
            if !query.is_empty() && scanned < files.len() && matches.len() < PROJECT_SEARCH_LIMIT {
                let next = min(files.len(), scanned + 25);
                self.search_file_slice(&files[scanned..next], &query, &mut matches, PROJECT_SEARCH_LIMIT);
                scanned = next;
            }
            selected = min(selected, matches.len().saturating_sub(1));
            let (needle, _) = parse_search_query(&query);
            let highlight = if needle.is_empty() { query.clone() } else { needle };
            let empty = if !query.is_empty() && scanned < files.len() { "searching…" } else { "No matches" };
            let fingerprint = format!(
                "{query}|{selected}|{empty}|{}",
                matches.iter().map(|m| format!("{} {}", m.label, m.detail)).collect::<Vec<_>>().join("\n")
            );
            if fingerprint != seen {
                seen = fingerprint;
                dialog_dirty = true;
            }
            if self.terminal_resized() || current_minute() != self.cached_clock_minute {
                base_dirty = true;
                dialog_dirty = true;
            }
            if dialog_dirty {
                let dialog = self.simple_picker_string(
                    " Find in Files ",
                    &query,
                    "type text to search files (%Foo = case-sensitive)",
                    &matches,
                    selected,
                    empty,
                    &highlight,
                );
                let _ = self.present_overlay(&dialog, base_dirty);
                base_dirty = false;
                dialog_dirty = false;
            }
            let key = match self.read_key() {
                Ok(Some(k)) => k,
                _ => continue,
            };
            let key = match self.picker_mouse(&key, selected, matches.len()) {
                PickerMouse::NotMouse => key,
                PickerMouse::Handled(s) => { selected = s; continue; }
                PickerMouse::Cancel => { self.message = "Search cancelled".to_string(); return; }
                PickerMouse::Activate(i) => { selected = i; "\n".to_string() }
            };
            match key.as_str() {
                "\r" | "\n" => {
                    if let Some(item) = matches.get(selected) {
                        if let Some(path) = &item.path {
                            self.open_file(path.clone(), false);
                            if let Some(line) = item.line { self.go_to_line(line); }
                        }
                    } else { self.message = if query.is_empty() { "Search cancelled" } else { "No match" }.to_string(); }
                    return;
                }
                "\x1b" => { self.message = "Search cancelled".to_string(); return; }
                "\x1b[A" | "\x10" => selected = selected.saturating_sub(1),
                "\x1b[B" | "\x0e" => selected = min(matches.len().saturating_sub(1), selected + 1),
                "\x7f" | "\x08" => { remove_last_char(&mut query); selected = 0; }
                "\x15" => { query.clear(); selected = 0; }
                _ => {
                    if let Some(pasted) = key.strip_prefix("\0AZPASTE:") {
                        query.push_str(&pasted.replace('\r', " ").replace('\n', " "));
                        selected = 0;
                    } else if is_printable(&key) {
                        query.push_str(&key);
                        selected = 0;
                    }
                }
            }
        }
    }

    fn search_file_slice(&self, files: &[PickerItem], query: &str, matches: &mut Vec<PickerItem>, limit: usize) {
        let (needle, ignore_case) = parse_search_query(query);
        if needle.is_empty() {
            return;
        }
        for file in files {
            if matches.len() >= limit {
                break;
            }
            let Some(path) = &file.path else { continue; };
            let Ok(meta) = fs::metadata(path) else { continue; };
            if meta.len() > 5 * 1024 * 1024 {
                continue;
            }
            let Ok(text) = fs::read_to_string(path) else { continue; };
            for (i, line) in text.replace("\r\n", "\n").replace('\r', "\n").lines().enumerate() {
                if project_line_matches(line, &needle, ignore_case) {
                    matches.push(PickerItem {
                        label: format!("{}:{}", relative_path(&self.root, path), i + 1),
                        detail: truncate_plain(line.trim(), 42),
                        path: Some(path.clone()),
                        line: Some(i + 1),
                        action: None,
                    });
                    if matches.len() >= limit {
                        break;
                    }
                }
            }
        }
    }

    fn replace_in_files_prompt(&mut self) {
        self.search_replace_dialog(self.root.clone(), 1);
    }

    fn replace_in_files_prompt_scoped(&mut self, scope: PathBuf) {
        self.search_replace_dialog(scope, 1);
    }

    fn apply_project_replace(&mut self, scope: &Path, query: &str, replacement: &str) -> String {
        let (needle, ignore_case) = parse_search_query(query);
        if needle.is_empty() { return "Empty search".to_string(); }
        let mut plan = self.build_replace_plan(scope, &needle, replacement, ignore_case);
        if plan.files.is_empty() {
            return format!("No eligible matches{}", plan.skip_summary());
        }
        if !self.review_replace_plan(scope, &mut plan) { return "Replace cancelled — no files changed".into(); }
        self.write_replace_plan(plan, replacement)
    }

    fn build_replace_plan(&self, scope: &Path, needle: &str, replacement: &str, ignore_case: bool) -> ReplacePlan {
        let single_file = scope.is_file();
        let boundary = (!single_file).then(|| fs::canonicalize(scope).ok()).flatten();
        let files = if single_file {
            vec![scope.to_path_buf()]
        } else {
            self.collect_files_under(scope, 3000).into_iter().filter_map(|item| item.path).collect()
        };
        let mut plan = ReplacePlan { capped: files.len() >= 3000, ..ReplacePlan::default() };
        let mut seen = HashSet::new();
        let mut left = REPLACE_MATCH_LIMIT;
        for path in files {
            if left == 0 { plan.capped = true; break; }
            let Ok(meta) = fs::metadata(&path) else { plan.errors += 1; continue; };
            if meta.len() > 5 * 1024 * 1024 { plan.unsupported += 1; continue; }
            let Ok((Some(version), bytes)) = disk::read(&path) else { plan.errors += 1; continue; };
            if boundary.as_ref().is_some_and(|dir| !version.target().starts_with(dir)) { plan.errors += 1; continue; }
            if !seen.insert(version.target().to_path_buf()) { continue; }
            if self.has_dirty_target(&path, &version) { plan.dirty += 1; continue; }
            if !disk::is_text(&bytes) { plan.unsupported += 1; continue; }
            let text = std::str::from_utf8(&bytes).unwrap();
            let (ranges, snippets, capped) = replacement_ranges(text, needle, replacement, ignore_case, left);
            if bytes.len().saturating_add(ranges.len().saturating_mul(replacement.len().saturating_sub(needle.len()))) > 16 * 1024 * 1024 {
                plan.unsupported += 1;
                continue;
            }
            if !ranges.is_empty() {
                left -= ranges.len();
                plan.files.push(ReplaceFile { path, version, ranges, snippets, selected: true });
            }
            plan.capped |= capped;
        }
        plan
    }

    fn has_dirty_target(&self, path: &Path, version: &disk::Version) -> bool {
        self.tabs.iter().any(|t| t.modified && (t.path.as_deref() == Some(path)
            || t.disk.as_ref().is_some_and(|open| open.target() == version.target())))
    }

    fn review_replace_plan(&mut self, scope: &Path, plan: &mut ReplacePlan) -> bool {
        let mut selected = 1usize;
        let mut base_dirty = true;
        loop {
            let chosen = plan.files.iter().filter(|f| f.selected).count();
            let edits: usize = plan.files.iter().filter(|f| f.selected).map(|f| f.ranges.len()).sum();
            let mut rows = vec![PickerItem { label: format!("Apply {edits} edits in {chosen} files"), detail: "Enter to confirm".into(), path: None, line: None, action: None }];
            rows.extend(plan.files.iter().map(|f| PickerItem {
                label: format!("[{}] {}", if f.selected { "x" } else { " " }, escape_control(&relative_path(&self.root, &f.path))),
                detail: format!("{} edits", f.ranges.len()), path: None, line: None, action: None,
            }));
            let title = format!(" Preview replace — {} ", escape_control(&if scope == self.root { ".".into() } else { relative_path(&self.root, scope) }));
            let hint = format!("Space: toggle · Enter: preview{}", plan.skip_summary());
            let visible = picker_frame(self.cols, self.rows).list_rows.max(1);
            let offset = (selected + 1).saturating_sub(visible);
            let dialog = self.simple_picker_string(&title, "", &hint, &rows[offset..], selected - offset, "", "");
            let _ = self.present_overlay(&dialog, base_dirty);
            base_dirty = false;
            let key = loop {
                match self.read_key() {
                    Ok(Some(key)) => break key,
                    Ok(None) if self.terminal_resized() => { base_dirty = true; break String::new(); }
                    Ok(None) => {}
                    Err(_) => return false,
                }
            };
            let key = match self.picker_mouse(&key, selected, rows.len()) {
                PickerMouse::NotMouse => key,
                PickerMouse::Handled(i) => { selected = i; continue; }
                PickerMouse::Cancel => return false,
                PickerMouse::Activate(i) if offset + i < rows.len() => { selected = offset + i; "\r".into() }
                PickerMouse::Activate(_) => continue,
            };
            match key.as_str() {
                "\x1b" => return false,
                "\x1b[A" | "\x10" => selected = selected.saturating_sub(1),
                "\x1b[B" | "\x0e" => selected = (selected + 1).min(rows.len() - 1),
                "\x1b[H" | "\x1bOH" => selected = 0,
                " " if selected > 0 => plan.files[selected - 1].selected ^= true,
                " " => { let select = chosen != plan.files.len(); for file in &mut plan.files { file.selected = select; } }
                "\r" | "\n" if selected == 0 && chosen > 0 => return true,
                "\r" | "\n" if selected > 0 => {
                    let file = &plan.files[selected - 1];
                    let mut details = vec![if file.selected { "Exclude this file".into() } else { "Include this file".into() }];
                    details.extend(file.snippets.iter().cloned());
                    let filename = escape_control(&relative_path(&self.root, &file.path));
                    if self.centered_menu(&format!(" {filename} — before / after "), &details) == Some(0) {
                        plan.files[selected - 1].selected ^= true;
                    }
                    base_dirty = true;
                }
                _ => {}
            }
        }
    }

    fn write_replace_plan(&mut self, plan: ReplacePlan, replacement: &str) -> String {
        let mut files_ok = 0usize;
        let mut applied = 0usize;
        let mut changed = 0usize;
        let mut errors = 0;
        for file in plan.files.iter().filter(|f| f.selected) {
            let (actual, bytes) = match disk::read(&file.path) {
                Ok(actual) => actual,
                Err(_) => { errors += 1; continue; }
            };
            if !disk::same(Some(&file.version), actual.as_ref()) || self.has_dirty_target(&file.path, &file.version) {
                changed += 1;
                continue;
            }
            let mut output = Vec::with_capacity(bytes.len());
            let mut pos = 0;
            for edit in &file.ranges {
                output.extend_from_slice(&bytes[pos..edit.start]);
                output.extend_from_slice(replacement.as_bytes());
                pos = edit.end;
            }
            output.extend_from_slice(&bytes[pos..]);
            match atomic_write_validated(file.version.target(), &output, || disk::validate(&file.path, actual.as_ref())) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::Interrupted => { changed += 1; continue; }
                Err(_) => { errors += 1; continue; }
            }
            files_ok += 1;
            applied += file.ranges.len();
            if let Ok((fresh @ Some(_), bytes)) = disk::read(&file.path) {
                for tab in self.tabs.iter_mut().filter(|t| !t.modified && (t.path.as_ref() == Some(&file.path)
                    || t.disk.as_ref().is_some_and(|v| v.target() == file.version.target()))) {
                    tab.load_bytes(fresh.clone(), &bytes);
                }
            }
        }
        self.clear_selection();
        self.line_width_cache = None;
        self.word_stats = None;
        let mut msg = format!("Replaced {applied} in {files_ok} file{}{}", if files_ok == 1 { "" } else { "s" }, plan.skip_summary());
        if changed > 0 { msg.push_str(&format!(" ({changed} changed since preview)")); }
        if errors > 0 { msg.push_str(&format!(" ({errors} write failures)")); }
        msg
    }

    fn selected_tree_path(&mut self, prefer_current_file: bool) -> PathBuf {
        self.refresh_tree();
        if !prefer_current_file {
            if let Some(row) = self.tree_rows.get(self.tree_index) { return row.path.clone(); }
        }
        if let Some(path) = &self.tab().path { return path.clone(); }
        self.tree_rows.get(self.tree_index).map(|r| r.path.clone()).unwrap_or_else(|| self.root.clone())
    }

    fn base_dir_for_tree_action(&mut self) -> PathBuf {
        let path = self.selected_tree_path(false);
        if path.is_dir() { path } else { path.parent().unwrap_or(&self.root).to_path_buf() }
    }

    fn new_tree_file_prompt(&mut self) { let base = self.base_dir_for_tree_action(); self.create_file_prompt(Some(base)); }
    fn new_tree_folder_prompt(&mut self) { let base = self.base_dir_for_tree_action(); self.create_folder_prompt(Some(base)); }

    fn create_file_prompt(&mut self, base_dir: Option<PathBuf>) {
        let name = self.prompt("New file: ", "");
        if name.trim().is_empty() { self.message = "New file cancelled".to_string(); return; }
        let base = base_dir.unwrap_or_else(|| self.root.clone());
        let path = absolute_path(Path::new(name.trim()), Some(&base));
        if path.is_dir() { self.message = "That is a folder".to_string(); return; }
        if let Some(parent) = path.parent() { let _ = fs::create_dir_all(parent); }
        if !path.exists() && fs::write(&path, b"").is_err() { self.message = "Could not create file".to_string(); return; }
        self.needs_tree_refresh = true;
        self.open_file(path.clone(), false);
        self.message = format!("Created {}", relative_path(&self.root, &path));
    }

    fn create_folder_prompt(&mut self, base_dir: Option<PathBuf>) {
        let name = self.prompt("New folder: ", "");
        if name.trim().is_empty() { self.message = "New folder cancelled".to_string(); return; }
        let base = base_dir.unwrap_or_else(|| self.root.clone());
        let path = absolute_path(Path::new(name.trim()), Some(&base));
        if fs::create_dir_all(&path).is_err() { self.message = "Could not create folder".to_string(); return; }
        if let Some(parent) = path.parent() { self.expanded.insert(parent.to_path_buf()); }
        self.needs_tree_refresh = true;
        self.reveal_path_in_tree(&path);
        self.message = format!("Created folder {}", relative_path(&self.root, &path));
    }

    fn rename_tree_path_prompt(&mut self, prefer_current_file: bool) {
        let path = self.selected_tree_path(prefer_current_file);
        if path == self.root { self.message = "Cannot rename project root".to_string(); return; }
        let default = path.file_name().and_then(OsStr::to_str).unwrap_or("");
        let name = self.prompt("Rename to: ", default);
        if name.trim().is_empty() || name.trim() == default { self.message = "Rename cancelled".to_string(); return; }
        let new_path = absolute_path(Path::new(name.trim()), path.parent());
        if new_path.exists() { self.message = "Target already exists".to_string(); return; }
        if fs::rename(&path, &new_path).is_err() { self.message = "Rename failed".to_string(); return; }
        let was_dir = new_path.is_dir();
        for tab in &mut self.tabs {
            if tab.path.as_ref() == Some(&path) {
                tab.set_path(new_path.clone());
                tab.name = new_path.file_name().and_then(OsStr::to_str).unwrap_or("Untitled").to_string();
            } else if was_dir {
                if let Some(tp) = tab.path.clone() {
                    if let Ok(rest) = tp.strip_prefix(&path) {
                        tab.set_path(new_path.join(rest));
                    }
                }
            }
            if let (Some(p), Some(base)) = (&tab.path, &tab.disk) {
                if let Ok((Some(fresh), _)) = disk::read(p) {
                    if fresh.hash == base.hash { tab.disk = Some(fresh); }
                }
            }
            if tab.modified { tab.recovery_revision = None; }
        }
        self.needs_tree_refresh = true;
        self.reveal_path_in_tree(&new_path);
        self.message = "Renamed".to_string();
    }

    fn delete_tree_path_prompt(&mut self, prefer_current_file: bool) {
        let path = self.selected_tree_path(prefer_current_file);
        if path == self.root { self.message = "Cannot delete project root".to_string(); return; }
        let answer = self.prompt(&format!("Delete {}? y/N: ", path.file_name().and_then(OsStr::to_str).unwrap_or("path")), "");
        if answer.to_ascii_lowercase() != "y" { self.message = "Delete cancelled".to_string(); return; }
        let was_dir = path.is_dir();
        let ok = if was_dir { fs::remove_dir_all(&path).is_ok() } else { fs::remove_file(&path).is_ok() };
        if !ok { self.message = "Delete failed".to_string(); return; }
        let mut i = self.tabs.len();
        while i > 0 {
            i -= 1;
            let remove = self.tabs[i].path.as_ref().map(|p| p == &path || (was_dir && p.starts_with(&path))).unwrap_or(false);
            if remove {
                let tab = self.tabs.remove(i);
                self.delete_recovery_for_tab(&tab);
            }
        }
        if self.tabs.is_empty() { self.tabs.push(Tab::empty()); }
        self.tab_index = min(self.tab_index, self.tabs.len() - 1);
        self.needs_tree_refresh = true;
        self.message = "Deleted".to_string();
    }

    fn reveal_path_in_tree(&mut self, path: &Path) {
        let mut cur = path.parent();
        while let Some(p) = cur {
            self.expanded.insert(p.to_path_buf());
            if p == self.root { break; }
            cur = p.parent();
        }
        self.needs_tree_refresh = true;
        self.refresh_tree();
        if let Some(idx) = self.tree_rows.iter().position(|r| r.path == path) {
            self.follow_tree = true;
            self.tree_index = idx;
            self.ensure_tree_visible();
        }
    }

    fn toggle_sidebar(&mut self) {
        self.sidebar_hidden = !self.sidebar_hidden;
        if self.sidebar_hidden && self.focus == Focus::Tree { self.focus = Focus::Editor; }
        if !self.sidebar_hidden && self.compact_sidebar_restore.is_some() { self.focus = Focus::Tree; }
        self.message = if self.sidebar_hidden { "Tree hidden" } else { "Tree shown" }.to_string();
    }

    fn toggle_include_ignored(&mut self) {
        self.include_ignored = !self.include_ignored;
        self.needs_tree_refresh = true;
        self.message = if self.include_ignored { "Including ignored files" } else { "Hiding ignored files" }.into();
    }

    fn toggle_word_wrap(&mut self) {
        self.word_wrap = !self.word_wrap;
        self.follow_cursor = true;
        if self.word_wrap {
            self.tab_mut().col_offset = 0;
        }
        self.line_width_cache = None;
        self.refresh_hscroll();
        self.ensure_editor_visible();
        self.message = if self.word_wrap { "Word wrap on (Alt+Z)".to_string() } else { "Word wrap off (Alt+Z)".to_string() };
    }

    fn toggle_rtl(&mut self) {
        self.rtl = !self.rtl;
        self.follow_cursor = true;
        self.ensure_editor_visible();
        self.message = if self.rtl { "RTL mode enabled (Alt+R)".to_string() } else { "RTL mode disabled (Alt+R)".to_string() };
    }

    fn toggle_autosave(&mut self) {
        self.autosave = !self.autosave;
        self.save_settings();
        if self.autosave {
            self.last_autosave_write.clear();
            self.message = "Autosave on — open files save automatically".to_string();
        } else {
            self.message = "Autosave off".to_string();
        }
    }

    fn set_indent_tabs(&mut self) {
        self.use_spaces = false;
        self.tab_mut().indent_override = Some(false);
        self.save_settings();
        self.message = "Indent: Tabs".to_string();
    }

    fn set_indent_spaces(&mut self) {
        self.use_spaces = true;
        self.tab_mut().indent_override = Some(true);
        self.save_settings();
        self.message = format!("Indent: {} spaces", self.indent_text().len());
    }

    /// Re-indent with the configured Tabs/Spaces unit. Formats the selected
    /// lines when there is a selection (levels still count from the top of
    /// the file so nesting stays right), otherwise the whole file. One undo
    /// entry; the cursor is clamped back onto its line afterwards.
    fn format_indent(&mut self) {
        if !self.can_edit() { return; }
        let unit = self.indent_text();
        let (start_line, end_line) = match self.selection_range() {
            Some((a, b)) => (min(a.line, b.line), max(a.line, b.line)),
            None => (0, self.tab().lines.len().saturating_sub(1)),
        };
        let new_lines = reindent_lines(&self.tab().lines, &unit);
        let before = self.tab().cursor;
        let mut ops = Vec::new();
        let mut count = 0usize;
        for ln in start_line..=end_line {
            if self.tab().lines[ln] != new_lines[ln] {
                let old = self.tab().lines[ln].clone();
                let start = Pos { line: ln, col: 0 };
                let end = Pos { line: ln, col: old.len() };
                self.apply_delete_range(start, end);
                self.apply_insert_at(start, &new_lines[ln]);
                ops.push(TextOp::Delete { pos: start, text: old });
                ops.push(TextOp::Insert { pos: start, text: new_lines[ln].clone() });
                count += 1;
            }
        }
        if count > 0 {
            let cur = self.tab().cursor;
            let clamped = clamp_char_boundary(&self.tab().lines[cur.line], min(cur.col, self.tab().lines[cur.line].len()));
            self.tab_mut().cursor = Pos { line: cur.line, col: clamped };
            let after = self.tab().cursor;
            self.push_history(HistoryEntry { ops, before, after });
            self.mark_edited();
            self.message = format!("Formatted {count} line(s)");
        } else {
            self.message = "Already formatted".to_string();
        }
        self.clear_selection();
    }

    fn settings_file(&self) -> PathBuf { self.state_dir().join("settings.txt") }

    /// Load global toggles (`settings.txt`). Missing/corrupt file keeps the
    /// defaults (autosave off, tabs). Called from `run()`, not `new()`, so
    /// tests stay free of filesystem side-effects.
    fn load_settings(&mut self) {
        let Ok(data) = fs::read_to_string(self.settings_file()) else { return; };
        let (autosave, use_spaces) = parse_settings_text(&data);
        self.autosave = autosave;
        self.use_spaces = use_spaces;
    }

    fn save_settings(&self) {
        let _ = atomic_write_file(&self.settings_file(), format_settings_text(self.autosave, self.use_spaces).as_bytes());
    }

    fn maintain_buffers(&mut self) -> bool {
        let mut redraw = self.words_due();
        if self.last_disk_poll.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            self.last_disk_poll = Some(Instant::now());
            redraw |= self.poll_disk();
        }
        self.flush_due_recovery();
        if !self.autosave { return redraw; }
        let active = self.tab_index;
        for i in 0..self.tabs.len() {
            let tab = &self.tabs[i];
            if !tab.modified || tab.conflict || tab.read_only { continue; }
            let Some(path) = tab.path.clone() else { continue; };
            if tab.last_edit.is_some_and(|t| t.elapsed() < Duration::from_millis(650))
                || self.last_autosave_write.get(&tab.id).is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
                continue;
            }
            self.last_autosave_write.insert(tab.id.clone(), Instant::now());
            self.tab_index = i;
            match self.checked_save(&path, false, None, false) {
                Ok(SaveCheck::Written) => redraw = true,
                Ok(SaveCheck::Conflict) => {
                    self.message = "Disk changed — autosave paused".into();
                    self.message_is_error = true;
                    redraw = true;
                }
                _ => {}
            }
        }
        self.tab_index = active;
        redraw
    }

    fn words_due(&self) -> bool {
        let tab = self.tab();
        let cached = self.word_stats.as_ref().is_some_and(|(id, rev, _)| *id == tab.id && *rev == tab.revision);
        let large = tab.large_file || tab.lines.len() > HUGE_SCAN_LIMIT;
        !cached && (!large || tab.last_edit.is_none_or(|t| t.elapsed() >= Duration::from_millis(300)))
    }

    fn toggle_tree_focus(&mut self) {
        if self.sidebar_hidden {
            self.sidebar_hidden = false;
            self.focus = Focus::Tree;
            self.message = "Tree shown and focused".to_string();
        } else {
            self.focus = if self.focus == Focus::Tree { Focus::Editor } else { Focus::Tree };
            if self.focus == Focus::Editor && self.compact_sidebar_restore.is_some() { self.sidebar_hidden = true; }
            self.message = if self.focus == Focus::Tree { "Tree focused" } else { "Editor focused" }.to_string();
        }
    }

    fn switch_to_tab_number(&mut self, number: usize) {
        let visible = self.visible_tab_indexes();
        if let Some(idx) = visible.get(number.saturating_sub(1)) {
            self.tab_index = *idx;
            self.clear_selection();
            self.message = format!("Tab {number}");
        } else {
            self.message = format!("No tab {number}");
        }
    }

    fn set_current_syntax(&mut self, syntax: Option<SyntaxMode>) {
        self.tab_mut().syntax_mode = syntax;
        self.message = match syntax { Some(s) => format!("Syntax set to {}", s.label()), None => "Syntax set to AUTO".to_string() };
        self.close_autocomplete();
    }

    fn show_welcome_command(&mut self) {
        if self.render_welcome_screen().is_err() {
            return;
        }
        if let Ok(key) = self.read_key_blocking() {
            self.dismiss_welcome_key(key);
        }
    }

    /// Feed the welcome screen's dismissing key back into the editor, except
    /// for Enter/Return: that keypress dismissed the dialog, and routing it
    /// on would toggle the folder under the tree cursor (or insert a blank
    /// line in the editor). Everything else passes through untouched.
    fn dismiss_welcome_key(&mut self, key: String) {
        if key == "\r" || key == "\n" {
            return;
        }
        self.handle_key(key);
    }

    fn handle_autocomplete_key(&mut self, key: &str) -> bool {
        if key == "\t" {
            if self.autocomplete_visible {
                self.accept_autocomplete();
                return true;
            }
            if self.refresh_autocomplete(true) { return true; }
            self.insert_text(&self.indent_text());
            return true;
        }
        if !self.autocomplete_visible { return false; }
        match key {
            "\r" | "\n" => { self.accept_autocomplete(); true }
            "\x1b" => { self.close_autocomplete(); self.message = "Autocomplete closed".to_string(); true }
            "\x1b[A" => { self.autocomplete_index = self.autocomplete_index.saturating_sub(1); true }
            "\x1b[B" => { self.autocomplete_index = min(self.autocomplete_items.len().saturating_sub(1), self.autocomplete_index + 1); true }
            _ => false,
        }
    }

    fn refresh_autocomplete(&mut self, explicit: bool) -> bool {
        if self.tab().read_only { return false; }
        let Some((mode, prefix, start)) = self.autocomplete_context(explicit) else {
            self.close_autocomplete(); return false;
        };
        let items = self.autocomplete_suggestions(&mode, &prefix);
        if items.is_empty() { self.close_autocomplete(); return false; }
        self.autocomplete_visible = true;
        self.autocomplete_items = items;
        self.autocomplete_index = 0;
        self.autocomplete_line = self.tab().cursor.line;
        self.autocomplete_start_col = start;
        self.autocomplete_prefix = prefix;
        true
    }

    fn close_autocomplete(&mut self) {
        self.autocomplete_visible = false;
        self.autocomplete_items.clear();
        self.autocomplete_index = 0;
        self.autocomplete_prefix.clear();
    }

    fn accept_autocomplete(&mut self) {
        if self.tab().read_only { self.close_autocomplete(); return; }
        if !self.autocomplete_visible { return; }
        let Some(item) = self.autocomplete_items.get(self.autocomplete_index).cloned() else { self.close_autocomplete(); return; };
        if self.tab().cursor.line != self.autocomplete_line { self.close_autocomplete(); return; }
        let start = Pos { line: self.autocomplete_line, col: self.autocomplete_start_col };
        let end = self.tab().cursor;
        let before = self.tab().cursor;
        let deleted = self.apply_delete_range(start, end);
        let end_pos = self.apply_insert_at(start, &item.insert);
        self.tab_mut().cursor = end_pos;
        self.push_history(HistoryEntry { ops: vec![TextOp::Delete { pos: start, text: deleted }, TextOp::Insert { pos: start, text: item.insert.clone() }], before, after: end_pos });
        self.mark_edited();
        self.clear_selection();
        self.message = format!("Completed {}", item.label);
        self.close_autocomplete();
    }

    fn autocomplete_context(&self, explicit: bool) -> Option<(String, String, usize)> {
        let tab = self.tab();
        let line = &tab.lines[tab.cursor.line];
        let before = &line[..tab.cursor.col];
        plugins::completion_context(tab.syntax(), before, explicit)
    }

    fn autocomplete_suggestions(&self, mode: &str, prefix: &str) -> Vec<CompletionItem> {
        plugins::completion_items(mode, prefix, plugins::CompletionContext { lines: &self.tab().lines, scan_limit: HUGE_SCAN_LIMIT })
    }


    fn render_autocomplete_dropdown(&self, cursor_row: usize, cursor_col: usize) -> String {
        let Some((start_col, start_row, inner, count, first)) = self.autocomplete_geometry(cursor_row, cursor_col) else {
            return String::new();
        };
        let border = dialog_border();
        let body = dialog_body();
        let active = dialog_selected();
        let mut out = String::new();
        out.push_str(&format!("\x1b[{start_row};{start_col}H{border}╔{}╗\x1b[0m", "═".repeat(inner)));
        for (screen_i, item) in self.autocomplete_items.iter().enumerate().skip(first).take(count) {
            let row = start_row + 1 + screen_i - first;
            if row >= self.status_line { break; }
            let detail_width = min(20, max(10, inner * 28 / 100));
            let label_width = inner.saturating_sub(detail_width + 4).max(8);
            let label = truncate_plain(&item.label, label_width);
            let detail = truncate_plain(&item.detail, detail_width);
            let spaces = inner.saturating_sub(visual_width(&label) + visual_width(&detail) + 2).max(1);
            let text = format!(" {label}{}{detail} ", " ".repeat(spaces));
            let style = if screen_i == self.autocomplete_index { &active } else { &body };
            out.push_str(&format!("\x1b[{row};{start_col}H{border}║\x1b[0m{BIDI_LRI}{style}{}\x1b[0m{BIDI_PDI}{border}║\x1b[0m", fit_plain(&text, inner)));
        }
        let bottom = start_row + 1 + count;
        if bottom < self.status_line {
            out.push_str(&format!("\x1b[{bottom};{start_col}H{border}╚{}╝\x1b[0m", "═".repeat(inner)));
        }
        out
    }

    fn state_dir(&self) -> PathBuf {
        let base = env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| {
            env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| env::temp_dir()).join(".local/state")
        });
        let dir = base.join("az-rust");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn session_file(&self) -> PathBuf { self.state_dir().join(format!("session-{}.txt", simple_hash(self.root.to_string_lossy().as_bytes()))) }
    fn recovery_dir(&self) -> PathBuf { let d = self.state_dir().join("recovery"); let _ = fs::create_dir_all(&d); d }
    fn recovery_file_for(&self, tab: &Tab) -> PathBuf {
        self.recovery_dir().join(format!("{}.rec", tab.id))
    }

    fn write_recovery_for_current_tab(&mut self) {
        if !self.tab().modified {
            self.delete_recovery_for_tab(self.tab());
            return;
        }
        self.write_recovery(self.tab_index, false);
    }

    fn flush_due_recovery(&mut self) {
        for i in 0..self.tabs.len() { self.write_recovery(i, false); }
    }

    fn flush_recovery(&mut self) {
        for i in 0..self.tabs.len() { self.write_recovery(i, true); }
    }

    fn write_recovery(&mut self, index: usize, force: bool) {
        let tab = &self.tabs[index];
        if !tab.modified || tab.recovery_revision == Some(tab.revision) { return; }
        if !force && tab.last_recovery.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) { return; }
        let file = self.recovery_file_for(tab);
        let root_s = self.root.to_string_lossy().to_string();
        let path_s = tab.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let cursor = tab.cursor;
        let revision = tab.revision;
        let text = tab.text();
        let mut data = String::new();
        data.push_str(&format!("root={}\n", escape_state(&root_s)));
        data.push_str(&format!("path={}\n", escape_state(&path_s)));
        data.push_str(&format!("name={}\n", escape_state(&tab.name)));
        data.push_str(&format!("disk={}\n", if tab.disk_unknown { "unknown" } else { tab.disk.as_ref().map(|v| v.hash.as_str()).unwrap_or("missing") }));
        if let Some(version) = &tab.disk {
            data.push_str(&format!("target={}\n", escape_state(&version.target().to_string_lossy())));
        }
        data.push_str(&format!("cursor_line={}\n", cursor.line));
        data.push_str(&format!("cursor_col={}\n", cursor.col));
        data.push_str(&format!("revision={}\n", revision));
        data.push_str("---TEXT---\n");
        data.push_str(&text);
        self.tabs[index].last_recovery = Some(Instant::now());
        if atomic_write_file(&file, data.as_bytes()).is_ok() {
            self.tabs[index].recovery_revision = Some(revision);
        }
    }

    fn delete_recovery_for_tab(&self, tab: &Tab) { let _ = fs::remove_file(self.recovery_file_for(tab)); }

    fn offer_recovery(&mut self) {
        let Ok(entries) = fs::read_dir(self.recovery_dir()) else { return; };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(OsStr::to_str) != Some("rec") { continue; }
            let Ok(data) = fs::read_to_string(&path) else { continue; };
            let Some((headers, text)) = data.split_once("---TEXT---\n") else { continue; };
            let map = parse_state_headers(headers);
            if map.get("root").map(String::as_str) != Some(self.root.to_string_lossy().as_ref()) { continue; }
            let name = map.get("name").cloned().unwrap_or_else(|| "Untitled".to_string());
            match self.centered_menu(&format!(" Recover {}? ", escape_control(&name)), &["Recover".into(), "Later (keep snapshot)".into(), "Discard snapshot".into()]) {
                Some(0) => {}
                Some(2) => { let _ = fs::remove_file(&path); continue; }
                _ => continue,
            }
            let path_value = map.get("path").cloned().unwrap_or_default();
            let file_path = if path_value.is_empty() { None } else { Some(PathBuf::from(path_value)) };
            let crlf = text.contains("\r\n");
            let norm = text.replace("\r\n", "\n").replace('\r', "\n");
            let mut lines: Vec<String> = norm.split('\n').map(str::to_string).collect();
            if lines.is_empty() { lines.push(String::new()); }
            let mut tab = Tab::empty();
            if let Some(file_path) = file_path { tab.set_path(file_path); }
            tab.name = name.clone();
            if let Some(id) = path.file_stem().and_then(OsStr::to_str).filter(|s| s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')) {
                tab.id = id.to_string();
            }
            if let Some(filename) = &tab.path {
                match disk::read(filename) {
                    Ok((Some(version), _)) if map.get("disk") == Some(&version.hash)
                        && map.get("target").is_some_and(|p| Path::new(p) == version.target()) => tab.disk = Some(version),
                    Ok((None, _)) if map.get("disk").is_some_and(|v| v == "missing") => {}
                    _ => { tab.conflict = true; tab.disk_unknown = true; }
                }
            }
            tab.lines = lines;
            tab.crlf = crlf;
            tab.cursor.line = map.get("cursor_line").and_then(|v| v.parse().ok()).unwrap_or(0);
            tab.cursor.line = min(tab.cursor.line, tab.lines.len().saturating_sub(1));
            tab.cursor.col = map.get("cursor_col").and_then(|v| v.parse().ok()).unwrap_or(0);
            tab.cursor.col = clamp_char_boundary(&tab.lines[tab.cursor.line], min(tab.cursor.col, tab.lines[tab.cursor.line].len()));
            // Differ from the recovered text so the tab stays dirty until saved.
            tab.saved_hash = buffer_hash(&tab.lines).wrapping_add(1);
            tab.modified = true;
            tab.revision = map.get("revision").and_then(|v| v.parse().ok()).unwrap_or(1);
            tab.recovery_revision = Some(tab.revision);
            if let Some(i) = self.tabs.iter().position(|t| !t.modified && tab.path.is_some() && t.path == tab.path) {
                self.tabs[i] = tab; self.tab_index = i;
            } else if self.is_hidden_initial_tab(0, &self.tabs[0]) {
                self.tabs[0] = tab; self.tab_index = 0; self.hide_initial_untitled = false;
            } else { self.tabs.push(tab); self.tab_index = self.tabs.len() - 1; }
            self.focus = Focus::Editor;
            self.message = format!("Recovered {name}");
        }
    }

    fn try_restore_session(&mut self) {
        let Ok(data) = fs::read_to_string(self.session_file()) else { return; };
        for line in data.lines() {
            if line == "include_ignored=1" { self.include_ignored = true; }
            if let Some(path) = line.strip_prefix("recent=") {
                if self.recent_files.len() < 30 { self.recent_files.push(PathBuf::from(unescape_state(path))); }
            }
        }
        if self.tabs.len() != 1 || self.tabs[0].path.is_some() { return; }
        let mut tabs = Vec::new();
        let mut saved_tab_index: usize = 0;
        for line in data.lines() {
            if let Some(rest) = line.strip_prefix("tab=") {
                let parts: Vec<String> = rest.split('\t').map(unescape_state).collect();
                if parts.is_empty() { continue; }
                let path = PathBuf::from(&parts[0]);
                if !path.is_file() { continue; }
                if let Ok(mut tab) = Tab::from_path(path) {
                    tab.cursor.line = parts.get(1).and_then(|v| v.parse().ok()).unwrap_or(0);
                    tab.cursor.line = min(tab.cursor.line, tab.lines.len().saturating_sub(1));
                    tab.cursor.col = parts.get(2).and_then(|v| v.parse().ok()).unwrap_or(0);
                    tab.cursor.col = clamp_char_boundary(&tab.lines[tab.cursor.line], min(tab.cursor.col, tab.lines[tab.cursor.line].len()));
                    tab.row_offset = parts.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
                    tab.syntax_mode = parts.get(4).and_then(|v| SyntaxMode::from_word(v));
                    tabs.push(tab);
                }
            } else if let Some(rest) = line.strip_prefix("expanded=") {
                self.expanded.insert(PathBuf::from(unescape_state(rest)));
            } else if line == "sidebar_hidden=1" {
                self.sidebar_hidden = true;
            } else if let Some(rest) = line.strip_prefix("tab_index=") {
                saved_tab_index = rest.parse().unwrap_or(0);
            }
        }
        if !tabs.is_empty() {
            self.tabs = tabs;
            self.tab_index = min(saved_tab_index, self.tabs.len().saturating_sub(1));
            self.hide_initial_untitled = false;
            self.focus = if self.sidebar_hidden { Focus::Editor } else { Focus::Tree };
            self.message = "Session restored".to_string();
            self.needs_tree_refresh = true;
        }
    }

    fn save_session(&self) {
        let mut out = String::new();
        out.push_str(&format!("root={}\n", escape_state(self.root.to_string_lossy().as_ref())));
        out.push_str(&format!("tab_index={}\n", self.tab_index));
        out.push_str(&format!("sidebar_hidden={}\n", u8::from(self.compact_sidebar_restore.unwrap_or(self.sidebar_hidden))));
        out.push_str(&format!("include_ignored={}\n", u8::from(self.include_ignored)));
        for path in &self.recent_files {
            out.push_str(&format!("recent={}\n", escape_state(&path.to_string_lossy())));
        }
        for e in &self.expanded { out.push_str(&format!("expanded={}\n", escape_state(e.to_string_lossy().as_ref()))); }
        for tab in &self.tabs {
            if let Some(path) = &tab.path {
                out.push_str("tab=");
                out.push_str(&escape_state(path.to_string_lossy().as_ref()));
                out.push('\t'); out.push_str(&tab.cursor.line.to_string());
                out.push('\t'); out.push_str(&tab.cursor.col.to_string());
                out.push('\t'); out.push_str(&tab.row_offset.to_string());
                out.push('\t'); out.push_str(tab.syntax_mode.map(|s| s.label()).unwrap_or(""));
                out.push('\n');
            }
        }
        let _ = atomic_write_file(&self.session_file(), out.as_bytes());
    }

    fn track_recent(&mut self, path: PathBuf) {
        self.recent_files.retain(|p| *p != path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(30);
    }

    fn recent_files_prompt(&mut self) {
        let paths: Vec<_> = self.recent_files.iter().filter(|p| p.is_file()).cloned().collect();
        if paths.is_empty() {
            self.message = "No recent files in this workspace".into();
            return;
        }
        let labels: Vec<_> = paths.iter().map(|p| escape_control(&relative_path(&self.root, p))).collect();
        if let Some(i) = self.centered_menu(" Recent files ", &labels) {
            self.open_file(paths[i].clone(), true);
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Segment { pub(crate) start: usize, pub(crate) end: usize, pub(crate) color: &'static str }

fn highlight_segments(line: &str, syntax: SyntaxMode) -> Vec<Segment> {
    plugins::highlight_segments(line, syntax)
}

fn color_at<'a>(segments: &'a [Segment], pos: usize) -> Option<&'static str> {
    for seg in segments.iter().rev() { if pos >= seg.start && pos < seg.end { return Some(seg.color); } }
    None
}

/// Plain text (`.txt` and the fallback) alternates two dark blues, close to
/// the editor background. Other modes stay on `BG`. Even file lines keep `BG`.
fn editor_row_bg(syntax: SyntaxMode, line_no: usize) -> &'static str {
    if syntax == SyntaxMode::Plain && line_no % 2 == 1 { BG_FLOAT } else { BG }
}

fn current_minute() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / 60 }

fn time_date_text() -> String {
    if let Ok(out) = Command::new("date").arg("+%I:%M %p  %d/%m/%Y").output() {
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    } else { String::new() }
}

fn absolute_path(path: &Path, base: Option<&Path>) -> PathBuf {
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        // Resolve relative paths against explicit base, or CWD if base is
        // relative/missing. This ensures session/recovery keys and tree roots
        // are stable regardless of how az was invoked.
        let b = base.unwrap_or(&cwd);
        let abs_base = if b.is_absolute() {
            b.to_path_buf()
        } else {
            cwd.join(b)
        };
        abs_base.join(path)
    };
    // Lexically normalise `.` and `..` without touching the filesystem
    // (so non-existent new files still resolve).
    let mut out = PathBuf::new();
    for comp in joined.components() {
        use std::path::Component;
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn parse_cli_path(raw: &str) -> (String, Option<usize>) {    // Returns (path, line). Supports `file:line`, `:line`, and plain paths.
    // Windows drive `C:\...` is not specially handled (Linux-first editor).
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix(':') {
        if let Ok(n) = rest.trim().parse::<usize>() {
            return (".".to_string(), Some(n));
        }
        return (t.to_string(), None);
    }
    if let Some((left, right)) = t.rsplit_once(':') {
        if !left.is_empty() {
            if let Ok(n) = right.trim().parse::<usize>() {
                // Avoid splitting `dir:` with empty line part handled above.
                return (left.to_string(), Some(n));
            }
        }
    }
    (t.to_string(), None)
}

/// Launch-time option overrides (`az --autosave=1 --indent=spaces file`).
/// Every field is `None` unless the flag was passed; CLI beats `settings.txt`
/// and is persisted back to it by `run()`.
#[derive(Default, Clone, Copy)]
struct CliFlags {
    autosave: Option<bool>,
    spaces: Option<bool>,
    wrap: Option<bool>,
    rtl: Option<bool>,
}

impl CliFlags {
    fn any(&self) -> bool {
        self.autosave.is_some() || self.spaces.is_some() || self.wrap.is_some() || self.rtl.is_some()
    }
}

/// Split launch args into known `--flags` and positional paths. Unknown
/// `--flags` are ignored (never mistaken for filenames); `--` ends flag
/// parsing so `az -- --weird-name` still opens that file.
fn parse_cli_args(args: &[String]) -> (CliFlags, Vec<String>) {
    let mut flags = CliFlags::default();
    let mut positional = Vec::new();
    let mut rest_is_path = false;
    for a in args.iter().skip(1) {
        if rest_is_path {
            positional.push(a.clone());
            continue;
        }
        match a.as_str() {
            "--" => rest_is_path = true,
            "--autosave" | "--autosave=1" | "--autosave=true" | "--autosave=on" | "--as" | "--as=1" => flags.autosave = Some(true),
            "--no-autosave" | "--autosave=0" | "--autosave=false" | "--autosave=off" | "--as=0" => flags.autosave = Some(false),
            "--indent=tabs" | "--indent=tab" | "--tabs" => flags.spaces = Some(false),
            "--indent=spaces" | "--indent=space" | "--indent=4" | "--indent=spaces:4" | "--spaces" => flags.spaces = Some(true),
            "--wrap" => flags.wrap = Some(true),
            "--no-wrap" => flags.wrap = Some(false),
            "--rtl" => flags.rtl = Some(true),
            "--no-rtl" | "--ltr" => flags.rtl = Some(false),
            s if s.starts_with("--") => {}
            _ => positional.push(a.clone()),
        }
    }
    (flags, positional)
}

fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().to_string()
}

fn atomic_write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    atomic_write_impl(path, bytes, true, || Ok(()))
}

fn atomic_write_validated(path: &Path, bytes: &[u8], validate: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    atomic_write_impl(path, bytes, false, validate)
}

fn atomic_write_impl(path: &Path, bytes: &[u8], private: bool, validate: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    static WRITE_ID: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
    let permissions = fs::metadata(path).ok().map(|m| m.permissions());
    if permissions.as_ref().is_some_and(|p| p.readonly()) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let (tmp, mut file) = loop {
        let id = WRITE_ID.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_file_name(format!(".aztmp-{}-{id}", std::process::id()));
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)] {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            if private { options.mode(0o600); }
            else if let Some(permissions) = &permissions { options.mode(permissions.mode() & 0o777); }
        }
        match options.open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    };
    let result = (|| {
        file.write_all(bytes)?;
        if !private {
            if let Some(permissions) = permissions { file.set_permissions(permissions)?; }
        }
        drop(file);
        validate()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result
}

fn current_user_is_root() -> bool {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        unsafe { geteuid() == 0 }
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Write `bytes` to `path` as root. The password is sent on sudo's stdin
/// (`-S`) and is never placed in argv. Content is staged in a temp file so
/// a wrong password cannot swallow the document as a second password attempt.
fn write_file_with_sudo(path: &Path, bytes: &[u8], password: &str) -> Result<(), String> {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let tmp = env::temp_dir().join(format!("az-save-{}-{nonce}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut staged = options.open(&tmp).map_err(|err| format!("could not stage save ({err})"))?;
    if let Err(err) = staged.write_all(bytes) {
        drop(staged);
        let _ = fs::remove_file(&tmp);
        return Err(format!("could not stage save ({err})"));
    }
    drop(staged);
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let spawn = Command::new("sudo")
        .args([
            "-k",
            "-S",
            "-p",
            "",
            "--",
            "sh",
            "-c",
            "mkdir -p -- \"$1\" && cp -f -- \"$2\" \"$3\"",
            "az-save",
        ])
        .arg(parent)
        .arg(&tmp)
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawn {
        Ok(child) => child,
        Err(err) => {
            let _ = fs::remove_file(&tmp);
            return Err(format!("sudo: {err}"));
        }
    };
    let wrote = child.stdin.as_mut().map(|stdin| {
        stdin.write_all(password.as_bytes()).is_ok() && stdin.write_all(b"\n").is_ok()
    }).unwrap_or(false);
    drop(child.stdin.take());
    let output = child.wait_with_output();
    let _ = fs::remove_file(&tmp);
    if !wrote {
        return Err("could not send password to sudo".to_string());
    }
    match output {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(sudo_failure_message(&out.stderr)),
        Err(err) => Err(err.to_string()),
    }
}

fn sudo_failure_message(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().map(str::trim).find(|line| {
        let low = line.to_ascii_lowercase();
        !line.is_empty() && !low.contains("password")
    });
    match line {
        Some(line) => line.chars().take(80).collect(),
        None => "wrong password".to_string(),
    }
}

fn ansi_fg(hex: &str) -> String { let (r, g, b) = rgb(hex); format!("\x1b[38;2;{r};{g};{b}m") }
fn ansi_bg(hex: &str) -> String { let (r, g, b) = rgb(hex); format!("\x1b[48;2;{r};{g};{b}m") }

fn dialog_border() -> String { ansi_style(Some(BLUE), Some(BG_FLOAT), true, false, false) }
fn dialog_title() -> String { ansi_style(Some(ACCENT), Some(BG_FLOAT), true, false, false) }
fn dialog_body() -> String { ansi_style(Some(FG), Some(BG_FLOAT), false, false, false) }
fn dialog_selected() -> String { ansi_style(Some(BG_DARK), Some(ACCENT), true, false, false) }
fn dialog_input() -> String { ansi_style(Some(FG), Some(BG_HIGHLIGHT), false, false, false) }
fn dialog_muted() -> String { ansi_style(Some(FG_DARK), Some(BG_FLOAT), false, false, false) }

/// Welcome mark from `logo.txt`, embedded so the installed binary keeps it.
/// The file's black/white SGR is remapped: dark ink `#578bfb`, light ink and
/// the solid fills `#7aa2f7`. Empty background stays the dialog color.
const WELCOME_LOGO_SRC: &str = include_str!("../logo.txt");
const LOGO_DARK: &str = "#578bfb";
const LOGO_LIGHT: &str = "#7aa2f7";

fn welcome_logo() -> Vec<(String, usize)> {
    welcome_logo_rows(WELCOME_LOGO_SRC)
}

fn welcome_logo_rows(src: &str) -> Vec<(String, usize)> {
    let mut rows = Vec::new();
    for line in src.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        rows.push(logo_line_recolored(line));
    }
    rows
}

/// `true` when this 16-color SGR number is one of the logo's dark inks.
fn logo_sgr_is_dark(n: u16) -> bool {
    matches!(n, 30 | 90)
}

fn logo_line_recolored(line: &str) -> (String, usize) {
    let mut out = String::new();
    let mut width = 0usize;
    let mut fg_light = true;
    let mut bg_light = false;
    let mut dirty = true;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            i += 1;
            if i < bytes.len() && bytes[i] == b'[' {
                i += 1;
            }
            let param_start = i;
            while i < bytes.len() && bytes[i] != b'm' {
                i += 1;
            }
            let params = &line[param_start..i];
            if i < bytes.len() {
                i += 1;
            }
            for part in params.split(';') {
                if part.is_empty() {
                    continue;
                }
                let Ok(n) = part.parse::<u16>() else { continue };
                match n {
                    0 => {
                        fg_light = true;
                        bg_light = false;
                    }
                    n if logo_sgr_is_dark(n) => fg_light = false,
                    37 | 97 | 39 => fg_light = true,
                    47 | 107 => bg_light = true,
                    40 | 49 => bg_light = false,
                    _ => {}
                }
            }
            dirty = true;
            continue;
        }
        if dirty {
            let fg = if fg_light { LOGO_LIGHT } else { LOGO_DARK };
            let bg = if bg_light { LOGO_LIGHT } else { BG_FLOAT };
            out.push_str(&ansi_style(Some(fg), Some(bg), false, false, false));
            dirty = false;
        }
        let ch = next_char(line, i);
        width += visual_width(ch);
        out.push_str(ch);
        i += ch.len();
    }
    (out, width)
}
fn ansi_style(fg: Option<&str>, bg: Option<&str>, bold: bool, dim: bool, underline: bool) -> String {
    let mut s = String::new();
    if let Some(f) = fg { s.push_str(&ansi_fg(f)); }
    if let Some(b) = bg { s.push_str(&ansi_bg(b)); }
    if bold { s.push_str("\x1b[1m"); }
    if dim { s.push_str("\x1b[2m"); }
    if underline { s.push_str("\x1b[4m"); }
    s
}
fn reset_fg_bg() -> &'static str { "\x1b[0m" }
fn rgb(hex: &str) -> (u8, u8, u8) {
    let h = hex.trim_start_matches('#');
    if h.len() >= 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(255);
        (r, g, b)
    } else { (255, 255, 255) }
}

fn visual_width(text: &str) -> usize {
    text.chars().map(|c| if c == '\t' { 4 } else if is_wide(c) { 2 } else if c.is_control() { 2 } else { 1 }).sum()
}

fn fit_plain(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = if c == '\t' { 4 } else if is_wide(c) { 2 } else if c.is_control() { 2 } else { 1 };
        if used + w > width { break; }
        if c.is_control() && c != '\t' { out.push('^'); out.push(((c as u8) + 64) as char); }
        else if c == '\t' { out.push_str("    "); }
        else { out.push(c); }
        used += w;
    }
    if used < width { out.push_str(&" ".repeat(width - used)); }
    out
}

fn fit_ansi(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b'm' { i += 1; }
            if i < bytes.len() { i += 1; }
            out.push_str(&text[start..i]);
            continue;
        }
        let ch = next_char(text, i);
        let w = visual_width(ch);
        if used + w > width { break; }
        out.push_str(ch);
        used += w;
        i += ch.len();
    }
    if used < width { out.push_str(&" ".repeat(width - used)); }
    out
}

fn truncate_plain(text: &str, width: usize) -> String {
    let mut s = fit_plain(text, width);
    while s.ends_with(' ') { s.pop(); }
    s
}

/// Like `fit_plain` but pads on the left (right-aligned text).
fn fit_plain_right(text: &str, width: usize) -> String {
    let t = truncate_plain(text, width);
    let pad = width.saturating_sub(visual_width(&t));
    format!("{}{t}", " ".repeat(pad))
}

fn escape_control(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

fn word_count(lines: &[String]) -> usize { lines.iter().flat_map(|l| l.split_whitespace()).count() }

fn utf8_sequence_len(b: u8) -> usize {
    if b & 0b1111_1000 == 0b1111_0000 { 4 } else if b & 0b1111_0000 == 0b1110_0000 { 3 } else if b & 0b1110_0000 == 0b1100_0000 { 2 } else { 1 }
}

fn clamp_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = min(idx, s.len());
    while idx > 0 && !s.is_char_boundary(idx) { idx -= 1; }
    idx
}
fn next_char_boundary(s: &str, idx: usize) -> usize { let i = clamp_char_boundary(s, idx); if i >= s.len() { i } else { i + next_char(s, i).len() } }
fn prev_char_boundary(s: &str, idx: usize) -> usize { let mut i = clamp_char_boundary(s, idx); if i == 0 { return 0; } i -= 1; while i > 0 && !s.is_char_boundary(i) { i -= 1; } i }
fn next_char(s: &str, idx: usize) -> &str { let i = clamp_char_boundary(s, idx); let end = next_char_boundary_raw(s, i); &s[i..end] }
fn next_char_boundary_raw(s: &str, idx: usize) -> usize { s[idx..].chars().next().map(|c| idx + c.len_utf8()).unwrap_or(idx) }
fn prev_char(s: &str, idx: usize) -> &str { let start = prev_char_boundary(s, idx); &s[start..idx] }

fn is_wide(c: char) -> bool {
    let cp = c as u32;
    matches!(cp, 0x1100..=0x115F | 0x2329..=0x232A | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE10..=0xFE19 | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6)
}

fn is_printable(key: &str) -> bool {
    if key == "\t" { return true; }
    if key.is_empty() || key.starts_with('\x1b') { return false; }
    !key.chars().any(|c| c.is_control())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MouseEvent {
    button: u32,
    x: usize,
    y: usize,
    is_release: bool,
}

impl MouseEvent {
    fn is_scroll(&self) -> bool {
        self.button & 64 != 0
    }
    fn scroll_up(&self) -> bool {
        self.is_scroll() && self.button & 1 == 0
    }
}

/// Legacy X10 mouse report (`ESC [ M Cb Cx Cy`, all bytes +32) for terminals
/// without SGR-1006 support. Release is Cb==3, wheel is 64/65, drag is 32+btn.
fn parse_legacy_mouse(key: &str) -> Option<MouseEvent> {
    let b = key.as_bytes();
    if b.len() != 6 || b[0] != 0x1b || b[1] != b'[' || b[2] != b'M' {
        return None;
    }
    let button = b[3].wrapping_sub(32) as u32;
    let col = b[4].wrapping_sub(32) as usize;
    let row = b[5].wrapping_sub(32) as usize;
    if col == 0 || row == 0 {
        return None;
    }
    Some(MouseEvent { button, x: col, y: row, is_release: button == 3 })
}
/// Split one input chunk into individual mouse events.
/// `read_key` may glue several SGR (`ESC [ < Cb ; Cx ; Cy M/m`) or legacy
/// (`ESC [ M Cb Cx Cy`) reports together when the terminal flushes a burst
/// (fast wheel scrolling, touchpad gestures). Parsing the chunk as a single
/// event fails, so the whole burst would be silently dropped.
fn parse_mouse_events(key: &str) -> Vec<MouseEvent> {
    const SGR_PREFIX: &str = "\x1b[<";
    const LEGACY_PREFIX: &str = "\x1b[M";
    let mut out = Vec::new();
    let mut i = 0;
    while i < key.len() {
        let rest = &key[i..];
        if let Some(tail) = rest.strip_prefix(SGR_PREFIX) {
            match tail.find(['M', 'm']) {
                Some(end) => {
                    if let Some(ev) = parse_sgr_mouse(&rest[..SGR_PREFIX.len() + end + 1]) {
                        out.push(ev);
                    }
                    i += SGR_PREFIX.len() + end + 1;
                }
                None => break, // trailing partial report; ignore
            }
        } else if rest.starts_with(LEGACY_PREFIX) {
            if rest.len() < 6 {
                break; // trailing partial report; ignore
            }
            if let Some(ev) = parse_legacy_mouse(&rest[..6]) {
                out.push(ev);
            }
            i += 6;
        } else {
            // Stray bytes between reports; skip one char and keep scanning.
            i += rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        }
    }
    out
}
/// `M` = press/drag/scroll, `m` = release. Returns 1-indexed `x`/`y`.
/// Parse SGR mouse sequences: `ESC [ < Cb ; Cx ; Cy M/m`.
fn parse_sgr_mouse(key: &str) -> Option<MouseEvent> {
    let body = key.strip_prefix("\x1b[<")?;
    let is_release = body.ends_with('m');
    if !body.ends_with('M') && !is_release {
        return None;
    }
    let inner = &body[..body.len().saturating_sub(1)];
    let mut parts = inner.split(';');
    let button: u32 = parts.next()?.parse().ok()?;
    let x: usize = parts.next()?.parse().ok()?;
    let y: usize = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if x == 0 || y == 0 {
        return None;
    }
    Some(MouseEvent { button, x, y, is_release })
}

fn is_ctrl_k(k: &str) -> bool { k == "\x0b" || k == "\x1b[75;5u" || k == "\x1b[107;5u" }
fn is_ctrl_shift_o(k: &str) -> bool { k == "\x1b[79;6u" || k == "\x1b[111;6u" }
fn is_ctrl_shift_h(k: &str) -> bool { k == "\x1b[72;6u" || k == "\x1b[104;6u" }
fn is_alt_z(k: &str) -> bool { matches!(k, "\x1bz" | "\x1bZ" | "\x1b[90;3u" | "\x1b[122;3u") }
fn is_alt_r(k: &str) -> bool { matches!(k, "\x1br" | "\x1bR" | "\x1b[82;3u" | "\x1b[114;3u") }
/// Alt+letter: `Esc`+letter in either case, or Kitty `CSI-u` (`ESC [ code ; 3 u`)
/// with the letter's codepoint. `letter` is matched case-insensitively.
fn is_alt_key(k: &str, letter: u8) -> bool {
    let lo = letter.to_ascii_lowercase();
    let hi = letter.to_ascii_uppercase();
    let b = k.as_bytes();
    if b.len() == 2 && b[0] == 0x1b && (b[1] == lo || b[1] == hi) {
        return true;
    }
    if k.len() > 4 && k.starts_with("\x1b[") && k.ends_with(";3u") {
        if let Ok(code) = k[2..k.len() - 3].parse::<u8>() {
            return code == lo || code == hi;
        }
    }
    false
}
/// F2: xterm `ESC O Q` or the `ESC [ 12 ~` form.
fn is_f2(k: &str) -> bool { matches!(k, "\x1bOQ" | "\x1b[12~") }
/// Shared `%` convention: `%Foo` = case-sensitive, otherwise case-insensitive.
/// Used by both in-file find and Find in Files so behaviour stays in sync.
fn parse_search_query(query: &str) -> (String, bool) {
    if let Some(rest) = query.strip_prefix('%') {
        (rest.to_string(), false)
    } else {
        (query.to_string(), true)
    }
}

fn find_ranges(lines: &[String], needle: &str, ignore_case: bool) -> (Vec<(Pos, Pos)>, bool) {
    let mut matches = Vec::new();
    if needle.is_empty() { return (matches, false); }
    let folded;
    let needle = if ignore_case { folded = needle.to_ascii_lowercase(); &folded } else { needle };
    for (line, text) in lines.iter().enumerate() {
        let folded;
        let hay = if ignore_case { folded = text.to_ascii_lowercase(); &folded } else { text };
        for (col, hit) in hay.match_indices(needle) {
            if matches.len() >= REPLACE_MATCH_LIMIT { return (matches, true); }
            matches.push((Pos { line, col }, Pos { line, col: col + hit.len() }));
        }
    }
    (matches, false)
}
fn project_line_matches(line: &str, needle: &str, ignore_case: bool) -> bool {
    if needle.is_empty() {
        return false;
    }
    if ignore_case {
        line.to_ascii_lowercase().contains(&needle.to_ascii_lowercase())
    } else {
        line.contains(needle)
    }
}

/// Count non-overlapping occurrences of `needle` in one line.
/// Byte-safe: ASCII case-folding never changes byte length or boundaries.
fn count_matches_in_line(line: &str, needle: &str, ignore_case: bool) -> usize {
    if needle.is_empty() {
        return 0;
    }
    let mut count = 0usize;
    let mut from = 0usize;
    if ignore_case {
        let lower = line.to_ascii_lowercase();
        let nl = needle.to_ascii_lowercase();
        while let Some(p) = lower[from..].find(&nl).map(|p| p + from) {
            count += 1;
            from = p + needle.len();
        }
    } else {
        while let Some(p) = line[from..].find(needle).map(|p| p + from) {
            count += 1;
            from = p + needle.len();
        }
    }
    count
}

fn replacement_ranges(text: &str, needle: &str, replacement: &str, ignore_case: bool, limit: usize) -> (Vec<std::ops::Range<usize>>, Vec<String>, bool) {
    let mut ranges = Vec::new();
    let mut snippets = Vec::new();
    if needle.is_empty() { return (ranges, snippets, false); }
    let folded;
    let needle = if ignore_case { folded = needle.to_ascii_lowercase(); &folded } else { needle };
    let mut offset = 0;
    let mut snippet_count = 0;
    for (line_nr, line) in text.split_inclusive('\n').enumerate() {
        let folded;
        let hay = if ignore_case { folded = line.to_ascii_lowercase(); &folded } else { line };
        let mut first = None;
        let mut capped = false;
        for (pos, found) in hay.match_indices(needle) {
            if ranges.len() == limit { capped = true; break; }
            first.get_or_insert(pos);
            ranges.push(offset + pos..offset + pos + found.len());
        }
        if let Some(pos) = first.filter(|_| snippet_count < 5) {
            let start = clamp_char_boundary(line, pos.saturating_sub(20));
            let tail = pos + needle.len();
            let end = clamp_char_boundary(line, tail.saturating_add(30).min(line.len()));
            let after = format!("{}{}{}", &line[start..pos], truncate_plain(replacement, 36), &line[tail..end]);
            snippets.push(format!("L{} − {}", line_nr + 1, escape_control(truncate_plain(&line[start..end], 90).trim_end())));
            snippets.push(format!("L{} + {}", line_nr + 1, escape_control(after.trim_end())));
            snippet_count += 1;
        }
        if capped { return (ranges, snippets, true); }
        offset += line.len();
    }
    (ranges, snippets, false)
}

/// Replace all non-overlapping occurrences of `needle` in one line,
/// returning the new line plus the replacement count.
#[cfg(test)]
fn replace_in_line(line: &str, needle: &str, replacement: &str, ignore_case: bool) -> (String, usize) {
    if needle.is_empty() {
        return (line.to_string(), 0);
    }
    let mut out = String::with_capacity(line.len());
    let mut count = 0usize;
    let mut last = 0usize;
    let mut from = 0usize;
    if ignore_case {
        let lower = line.to_ascii_lowercase();
        let nl = needle.to_ascii_lowercase();
        while let Some(p) = lower[from..].find(&nl).map(|p| p + from) {
            out.push_str(&line[last..p]);
            out.push_str(replacement);
            count += 1;
            last = p + needle.len();
            from = last;
        }
    } else {
        while let Some(p) = line[from..].find(needle).map(|p| p + from) {
            out.push_str(&line[last..p]);
            out.push_str(replacement);
            count += 1;
            last = p + needle.len();
            from = last;
        }
    }
    out.push_str(&line[last..]);
    (out, count)
}
fn is_ctrl_shift_z(k: &str) -> bool { k == "\x1b[90;6u" || k == "\x1b[122;6u" }
fn is_ctrl_backspace(k: &str) -> bool { k == "\x17" || k == "\x1b[127;5u" || k == "\x1b[8;5u" }
fn is_ctrl_left(k: &str) -> bool { matches!(k, "\x1b[1;5D" | "\x1b[5D" | "\x1bO5D" | "\x1bOd" | "\x1b[1;3D" | "\x1b[3D") }
fn is_ctrl_right(k: &str) -> bool { matches!(k, "\x1b[1;5C" | "\x1b[5C" | "\x1bO5C" | "\x1bOc" | "\x1b[1;3C" | "\x1b[3C") }
fn is_ctrl_shift_left(k: &str) -> bool { k == "\x1b[1;6D" || k == "\x1b[68;6u" }
fn is_ctrl_shift_right(k: &str) -> bool { k == "\x1b[1;6C" || k == "\x1b[67;6u" }
fn is_ctrl_home(k: &str) -> bool { matches!(k, "\x1b[1;5H" | "\x1b[7;5~" | "\x1bO5H") }
fn is_ctrl_end(k: &str) -> bool { matches!(k, "\x1b[1;5F" | "\x1b[8;5~" | "\x1bO5F") }
fn is_ctrl_shift_home(k: &str) -> bool { k == "\x1b[1;6H" || k == "\x1b[7;6~" }
fn is_ctrl_shift_end(k: &str) -> bool { k == "\x1b[1;6F" || k == "\x1b[8;6~" }
fn is_alt_up(k: &str) -> bool { matches!(k, "\x1b[1;3A" | "\x1b\x1b[A") }
fn is_alt_down(k: &str) -> bool { matches!(k, "\x1b[1;3B" | "\x1b\x1b[B") }
fn is_alt_shift_up(k: &str) -> bool { matches!(k, "\x1b[1;4A" | "\x1b\x1b[1;2A") }
fn is_alt_shift_down(k: &str) -> bool { matches!(k, "\x1b[1;4B" | "\x1b\x1b[1;2B") }
fn is_ctrl_shift_e(k: &str) -> bool { k == "\x1b[69;6u" || k == "\x1b[101;6u" }
fn tab_number(k: &str) -> Option<usize> {
    if k.len() == 2 && k.as_bytes()[0] == 0x1b && (b'1'..=b'9').contains(&k.as_bytes()[1]) { return Some((k.as_bytes()[1] - b'0') as usize); }
    None
}

/// Map a click column to a byte index in `line`, starting the walk at
/// `start_byte` (the current `col_offset`). `visual_target` is the 0-based
/// cell offset from the first visible cell. Tab/wide/control chars use the
/// same widths as rendering (`display_cell` + `visual_width`).
fn editor_click_col(line: &str, start_byte: usize, visual_target: usize) -> usize {
    let mut byte_i = clamp_char_boundary(line, min(start_byte, line.len()));
    let mut used = 0usize;
    while byte_i < line.len() {
        let ch = next_char(line, byte_i);
        let w = visual_width(&display_cell(ch));
        if used + w > visual_target {
            break;
        }
        used += w;
        byte_i += ch.len();
    }
    byte_i
}

/// Byte range of the word at `col` (`is_word_char` run), if any.
/// Only the end of line falls back to the word before the caret.
fn word_range_at(line: &str, col: usize) -> Option<(usize, usize)> {
    let col = clamp_char_boundary(line, min(col, line.len()));
    let mut start = if col < line.len() && is_word_char(next_char(line, col)) {
        col
    } else if col == line.len() && col > 0 && is_word_char(prev_char(line, col)) {
        prev_char_boundary(line, col)
    } else {
        return None;
    };
    while start > 0 && is_word_char(prev_char(line, start)) {
        start = prev_char_boundary(line, start);
    }
    let mut end = start;
    while end < line.len() && is_word_char(next_char(line, end)) {
        end = next_char_boundary(line, end);
    }
    if start < end { Some((start, end)) } else { None }
}

/// All shortcuts shown in the Ctrl+K dialog: (keys, action).
fn shortcut_defs() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Ctrl+S", "Save"),
        ("Ctrl+O", "Quick open file / symbol / file:line / :line"),
        ("Ctrl+P", "Command palette"),
        ("Ctrl+K", "This shortcuts dialog (searchable)"),
        ("Ctrl+F", "Find dialog (%term = case-sensitive)"),
        ("Ctrl+L", "Find next (uses last pattern)"),
        ("Ctrl+Shift+O", "Find in files (separate modal)"),
        ("Ctrl+R", "Search & replace dialog"),
        ("Ctrl+Shift+H", "Search & replace in the project"),
        ("Ctrl+G", "Go to line"),
        ("Ctrl+E", "Go to end of line"),
        ("Home / End", "Go to start / end of line"),
        ("Ctrl+Home / Alt+Up", "Go to start of file (Shift = select)"),
        ("Ctrl+End / Alt+Down", "Go to end of file (Shift = select)"),
        ("Ctrl+T", "Focus tree/editor"),
        ("Ctrl+H", "Hide/show tree (tree focus only)"),
        ("+ / -", "Tree width (tree focus only)"),
        ("Alt+Z", "Toggle word wrap"),
        ("Alt+R", "Enable/disable RTL mode (right-aligns editor text)"),
        ("Alt+S", "Save as"),
        ("Alt+N", "New file in project"),
        ("Alt+M", "New folder in project"),
        ("F2", "Rename file/folder"),
        ("Alt+D", "Delete file/folder"),
        ("Alt+U", "Check for update"),
        ("Alt+A", "Toggle autosave"),
        ("Alt+T", "Indent with Tabs"),
        ("Alt+I", "Indent with Spaces (4)"),
        ("Alt+F", "Format selection or file"),
        ("Alt+W", "Welcome dialog"),
        ("Alt+L", "Set syntax menu"),
        ("Ctrl+N", "New empty tab"),
        ("+ on the tab bar", "New empty tab"),
        ("Ctrl+D", "Close tab (asks if modified)"),
        ("Ctrl+Q", "Quit (asks if any tab modified)"),
        ("Ctrl+Z / Ctrl+Y", "Undo / redo"),
        ("Ctrl+C / Ctrl+X", "Copy / cut selection or line"),
        ("Ctrl+V", "Paste"),
        ("Ctrl+A", "Select all"),
        ("Ctrl+W", "Delete current line"),
        ("Alt+1-9", "Switch a visible tab"),
        ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous tab"),
        ("Tab", "Accept autocomplete"),
        ("Click", "Move cursor / open file / expand folder / switch tab"),
        ("Click status chips", "Toggle tree/autosave / switch Tabs and Spaces"),
        ("Drag", "Select text"),
        ("Double-click (editor)", "Select word"),
        ("Double-click (sidebar)", "Repeat activation; rename with F2 or the context menu"),
        ("Triple-click", "Select line"),
        ("Right-click", "Context menu (tab / sidebar / editor)"),
        ("Middle-click tab", "Close tab"),
        ("Wheel", "Pan editor, move sidebar, cycle tabs"),
        ("Click outside a dialog", "Close it"),
    ]
}

/// Map a 1-based topbar click column to a position in `tab_widths`.
/// `prefix_w` is the plain-cell width of the bar prefix (title area).
fn tab_hit_index(prefix_w: usize, tab_widths: &[usize], click_col: usize) -> Option<usize> {
    if click_col == 0 || click_col <= prefix_w {
        return None;
    }
    let mut x = prefix_w + 1;
    for (i, w) in tab_widths.iter().enumerate() {
        if click_col >= x && click_col < x + w {
            return Some(i);
        }
        x += w;
    }
    None
}

fn titlebar_layout(cols: usize, mode: &str, full_clock: &str) -> TitlebarLayout {
    let prefix_width = 4 + 1 + mode.len() + 2;
    let quit_width = visual_width(QUIT_LABEL);
    let full_clock = if full_clock.is_empty() { String::new() } else { format!(" {full_clock} ") };
    let short_time: String = full_clock
        .trim()
        .chars()
        .take(5)
        .collect();
    let short_clock = if short_time.is_empty() { String::new() } else { format!(" {short_time} ") };
    let full_clock_width = visual_width(&full_clock);
    let short_clock_width = visual_width(&short_clock);
    let actions = [(" Open ", "quick-open"), (" Commands ", "commands"), (" Shortcuts ", "shortcuts")];
    let action_width: usize = actions.iter().map(|(label, _)| visual_width(label) + 1).sum();
    let room_for_clock = prefix_width + quit_width + action_width;
    let (clock, clock_width) = if cols >= room_for_clock + full_clock_width {
        (full_clock, full_clock_width)
    } else if cols >= room_for_clock + short_clock_width {
        (short_clock, short_clock_width)
    } else {
        (String::new(), 0)
    };
    let right_width = quit_width + clock_width;
    let quit_start = cols.saturating_sub(right_width) + 1;
    let mut next_cell = prefix_width + 1;
    let mut buttons = Vec::new();
    for (label, action) in actions {
        let label_width = visual_width(label);
        let occupied = 1 + label_width;
        if next_cell + occupied - 1 >= quit_start {
            break;
        }
        let label_start = next_cell + 1;
        buttons.push((label, action, label_start, label_start + label_width - 1));
        next_cell += occupied;
    }
    TitlebarLayout { prefix_width, clock, quit_start, buttons }
}

fn status_chip_action(text: &str) -> Option<StatusClickAction> {
    if text == " autosave:on " || text == " autosave:off " {
        Some(StatusClickAction::ToggleAutosave)
    } else if text == " tabs " || text.starts_with(" spaces:") {
        Some(StatusClickAction::ToggleIndent)
    } else if text == " tree shown " || text == " tree hidden " {
        Some(StatusClickAction::ToggleTree)
    } else {
        None
    }
}

fn status_click_action(
    col: usize,
    autosave: Option<(usize, usize)>,
    indent: Option<(usize, usize)>,
    tree: Option<(usize, usize)>,
) -> Option<StatusClickAction> {
    if autosave.map(|(start, end)| (start..=end).contains(&col)).unwrap_or(false) {
        Some(StatusClickAction::ToggleAutosave)
    } else if indent.map(|(start, end)| (start..=end).contains(&col)).unwrap_or(false) {
        Some(StatusClickAction::ToggleIndent)
    } else if tree.map(|(start, end)| (start..=end).contains(&col)).unwrap_or(false) {
        Some(StatusClickAction::ToggleTree)
    } else {
        None
    }
}

fn tree_row_index(scroll: usize, screen_row: usize) -> usize {
    scroll + screen_row.saturating_sub(3)
}

fn duplicate_tree_wheel_report(last: Option<TreeWheelStamp>, ev: MouseEvent, now: Instant) -> bool {
    last.map(|previous| {
        previous.scroll_up == ev.scroll_up()
            && previous.x == ev.x
            && previous.y == ev.y
            && now.checked_duration_since(previous.at)
                .map(|elapsed| elapsed < Duration::from_millis(40))
                .unwrap_or(false)
    })
    .unwrap_or(false)
}

fn is_tree_double_click(last_path: Option<&Path>, last_time: Option<Instant>, path: &Path, now: Instant) -> bool {
    if last_path != Some(path) {
        return false;
    }
    last_time
        .and_then(|then| now.checked_duration_since(then))
        .map(|elapsed| elapsed < Duration::from_millis(500))
        .unwrap_or(false)
}

fn ellipsize_visual(text: &str, width: usize) -> String {
    if visual_width(text) <= width {
        return text.to_string();
    }
    if width == 0 {
        return String::new();
    }
    if width == 1 {
        return "…".to_string();
    }
    let room = width - 1;
    let left_width = (room + 1) / 2;
    let right_width = room / 2;
    let mut left = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let w = visual_width(&ch.to_string());
        if used + w > left_width {
            break;
        }
        left.push(ch);
        used += w;
    }
    let mut right_chars = Vec::new();
    used = 0;
    for ch in text.chars().rev() {
        let w = visual_width(&ch.to_string());
        if used + w > right_width {
            break;
        }
        right_chars.push(ch);
        used += w;
    }
    right_chars.reverse();
    format!("{left}…{}", right_chars.into_iter().collect::<String>())
}

fn status_path_chip(path: &str, width: usize) -> String {
    if visual_width(path) + 2 <= width {
        format!(" {path} ")
    } else if width >= 3 {
        format!(" {} ", ellipsize_visual(path, width - 2))
    } else {
        ellipsize_visual(path, width)
    }
}

/// Clamp a context menu into the visible area (1-based terminal cells).
/// Returns (start_col, start_row, width, height); the status line stays clear.
fn context_menu_geometry(item_count: usize, max_item_w: usize, col: usize, row: usize, cols: usize, rows: usize) -> (usize, usize, usize, usize) {
    let width = min(max_item_w + 6, cols.saturating_sub(2)).max(12);
    // top, title, rule, items, bottom
    let height = min(item_count + 4, rows.saturating_sub(1)).max(5);
    let start_col = min(col, (cols + 1).saturating_sub(width)).max(1);
    let start_row = min(row, rows.saturating_sub(height)).max(1);
    (start_col, start_row, width, height)
}

/// 1-based origin of a box, kept off the status line when it fits.
fn centered_box(cols: usize, rows: usize, width: usize, height: usize) -> (usize, usize) {
    let col = max(1, (cols.saturating_sub(width)) / 2 + 1);
    let mut row = max(2, (rows.saturating_sub(height)) / 2 + 1);
    let limit = rows.saturating_sub(1).max(1);
    if row + height - 1 > limit {
        row = limit.saturating_sub(height.saturating_sub(1)).max(1);
    }
    (col, row)
}

const PASTE_START: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";

/// Split a buffer that begins with a bracketed-paste start marker.
/// `None` when the end marker is not in the buffer yet.
fn take_bracketed_paste(bytes: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if !bytes.starts_with(PASTE_START) {
        return None;
    }
    let body_and_end = &bytes[PASTE_START.len()..];
    let pos = find_bytes(body_and_end, PASTE_END)?;
    let body = body_and_end[..pos].to_vec();
    let rest = body_and_end[pos + PASTE_END.len()..].to_vec();
    Some((body, rest))
}

fn is_fast_paste_byte(byte: u8) -> bool {
    byte == b'\t' || byte == b'\n' || byte == b'\r' || (byte >= 0x20 && byte != 0x7f)
}

fn pending_is_paste_burst(pending: &VecDeque<u8>) -> bool {
    if pending.len() >= 16 {
        return true;
    }
    // A typed character followed by Enter must stay a real newline (auto-indent).
    let newlines = pending.iter().filter(|byte| **byte == b'\n' || **byte == b'\r').count();
    newlines >= 1 && pending.len() >= 8
}

fn buffer_hash(lines: &[String]) -> u64 {
    let mut hasher = DefaultHasher::new();
    lines.len().hash(&mut hasher);
    for line in lines {
        line.hash(&mut hasher);
    }
    hasher.finish()
}

fn chip_row_width(chips: &[(String, &str, &str, bool)]) -> usize {
    let mut width = 0usize;
    for (i, (text, _, _, _)) in chips.iter().enumerate() {
        if i > 0 {
            width += 1;
        }
        width += visual_width(text);
    }
    width
}

fn window_indexes(len: usize, current: usize, max_visible: usize) -> std::ops::Range<usize> {
    if max_visible == 0 || len <= max_visible {
        return 0..len;
    }
    let current = current.min(len - 1);
    let start = current.saturating_sub(max_visible / 2).min(len - max_visible);
    start..start + max_visible
}

fn visual_at_byte(line: &str, byte_col: usize) -> usize {
    let byte_col = clamp_char_boundary(line, min(byte_col, line.len()));
    visual_width(&line[..byte_col])
}

fn byte_at_visual(line: &str, visual_col: usize) -> usize {
    let mut byte_i = 0usize;
    let mut used = 0usize;
    while byte_i < line.len() {
        if used >= visual_col {
            break;
        }
        let ch = next_char(line, byte_i);
        let w = visual_width(&display_cell(ch));
        if used + w > visual_col {
            break;
        }
        used += w;
        byte_i += ch.len();
    }
    byte_i
}

/// Visual column where the viewport should start so `cursor_byte` is on screen.
fn fit_visual_offset(line: &str, cursor_byte: usize, width: usize) -> usize {
    let cursor_vis = visual_at_byte(line, cursor_byte);
    if width == 0 {
        return cursor_vis;
    }
    let mut offset = cursor_vis.saturating_sub(width - 1);
    loop {
        let start_byte = byte_at_visual(line, offset);
        let start_vis = visual_at_byte(line, start_byte);
        if cursor_vis < start_vis + width || start_byte >= cursor_byte {
            return start_vis;
        }
        let next = next_char_boundary(line, start_byte);
        if next <= start_byte {
            return start_vis;
        }
        offset = visual_at_byte(line, next);
    }
}

fn shift_visual(text: &str, cols: usize) -> String {
    if cols == 0 {
        return text.to_string();
    }
    let mut used = 0usize;
    for (i, ch) in text.char_indices() {
        if used >= cols {
            return text[i..].to_string();
        }
        let w = visual_width(&text[i..i + ch.len_utf8()]);
        if used + w > cols {
            return text[i + ch.len_utf8()..].to_string();
        }
        used += w;
    }
    String::new()
}

/// Split `line` into byte ranges that each fit in `width` visual cells.
/// Hard wrap by width (tabs/wide/control aware via `display_cell`).
/// Empty lines yield one empty segment. Guarantees char boundaries and
/// at least one char per segment (a single wide cell wider than `width`
/// still occupies its own row).
fn wrap_segments(line: &str, width: usize) -> Vec<(usize, usize)> {
    if width == 0 {
        return vec![(0, line.len())];
    }
    if line.is_empty() {
        return vec![(0, 0)];
    }
    let mut segs = Vec::new();
    let mut seg_start = 0usize;
    let mut used = 0usize;
    let mut i = 0usize;
    while i < line.len() {
        let ch = next_char(line, i);
        let w = max(1, visual_width(&display_cell(ch)));
        if used > 0 && used + w > width {
            segs.push((seg_start, i));
            seg_start = i;
            used = 0;
            continue;
        }
        used += w;
        i += ch.len();
    }
    segs.push((seg_start, line.len()));
    segs
}

/// Index of the segment holding `byte` (byte==len belongs to the last one).
fn wrap_segment_index(segs: &[(usize, usize)], byte: usize) -> usize {
    for (idx, (s, e)) in segs.iter().enumerate() {
        if byte >= *s && byte < *e {
            return idx;
        }
    }
    segs.len().saturating_sub(1)
}

/// Total display rows for `lines` at `width` when soft-wrapped.
fn wrapped_row_count(lines: &[String], width: usize) -> usize {
    lines.iter().map(|l| wrap_segments(l, width.max(1)).len()).sum::<usize>().max(1)
}

fn line_as_clipboard(lines: &[String], line: usize) -> String {
    let text = lines.get(line).cloned().unwrap_or_default();
    if line + 1 < lines.len() {
        format!("{text}\n")
    } else {
        text
    }
}

fn count_in_lines(lines: &[String], needle: &str, ignore_case: bool) -> usize {
    lines.iter().map(|line| count_matches_in_line(line, needle, ignore_case)).sum()
}

fn apply_line_edit(value: &mut String, cursor: &mut usize, key: &str) -> bool {
    let mut chars: Vec<char> = value.chars().collect();
    let cur = (*cursor).min(chars.len());
    match key {
        "\x7f" | "\x08" => {
            if cur == 0 {
                return true;
            }
            chars.remove(cur - 1);
            *cursor = cur - 1;
        }
        "\x15" => {
            chars.clear();
            *cursor = 0;
        }
        "\x1b[D" => *cursor = cur.saturating_sub(1),
        "\x1b[C" => *cursor = min(chars.len(), cur + 1),
        "\x1b[H" | "\x1bOH" | "\x1b[1~" => *cursor = 0,
        "\x1b[F" | "\x1bOF" | "\x1b[4~" => *cursor = chars.len(),
        _ => {
            if let Some(pasted) = key.strip_prefix("\0AZPASTE:") {
                let extra: Vec<char> = pasted.replace(['\r', '\n'], " ").chars().collect();
                let n = extra.len();
                chars.splice(cur..cur, extra);
                *cursor = cur + n;
            } else if is_printable(key) {
                let extra: Vec<char> = key.chars().collect();
                let n = extra.len();
                chars.splice(cur..cur, extra);
                *cursor = cur + n;
            } else {
                return false;
            }
        }
    }
    *value = chars.into_iter().collect();
    true
}

fn field_window(value: &str, cursor: usize, width: usize) -> (String, usize) {
    let chars: Vec<char> = value.chars().collect();
    let cursor = cursor.min(chars.len());
    if width == 0 {
        return (String::new(), 0);
    }
    if chars.len() <= width {
        return (chars.into_iter().collect(), cursor);
    }
    let start = cursor.saturating_sub(width / 2).min(chars.len().saturating_sub(width));
    let end = min(chars.len(), start + width);
    let shown: String = chars[start..end].iter().collect();
    (shown, cursor - start)
}

fn scrollbar_thumb(track: usize, view: usize, content: usize, offset: usize) -> (usize, usize) {
    if track == 0 {
        return (0, 0);
    }
    if content <= view || view == 0 {
        return (0, track);
    }
    let thumb = max(1, track * view / content).min(track);
    let max_off = content - view;
    let travel = track - thumb;
    let start = if max_off == 0 || travel == 0 { 0 } else { travel * offset.min(max_off) / max_off };
    (start.min(travel), thumb)
}

fn scrollbar_offset(track: usize, view: usize, content: usize, click: usize) -> usize {
    if content <= view || track == 0 {
        return 0;
    }
    let thumb = max(1, track * view / content).min(track);
    let travel = track.saturating_sub(thumb);
    let max_off = content - view;
    if travel == 0 {
        return 0;
    }
    let pos = click.saturating_sub(thumb / 2).min(travel);
    max_off * pos / travel
}

struct PickerFrame {
    start_col: usize,
    start_row: usize,
    width: usize,
    height: usize,
    list_rows: usize,
}

fn picker_frame(cols: usize, rows: usize) -> PickerFrame {
    let list_rows = min(12, max(1, rows.saturating_sub(8)));
    let desired = max(50, cols * 62 / 100);
    let max_allowed = cols.saturating_sub(2).max(20);
    let min_allowed = max_allowed.min(30);
    let width = min(max_allowed, desired).max(min_allowed).max(20);
    let height = list_rows + 4;
    let start_col = max(1, (cols.saturating_sub(width)) / 2 + 1);
    let start_row = max(2, (rows.saturating_sub(height)) / 2 + 1);
    PickerFrame { start_col, start_row, width, height, list_rows }
}

enum PickerMouse {
    NotMouse,
    Handled(usize),
    Cancel,
    Activate(usize),
}

enum ReplaceTarget {
    Buffer,
    File(PathBuf),
    Dir(PathBuf),
}

struct ReplaceCount {
    key: String,
    files: Vec<PathBuf>,
    index: usize,
    count: usize,
    done: bool,
    capped: bool,
}

impl ReplaceCount {
    fn idle() -> Self {
        Self { key: String::new(), files: Vec::new(), index: 0, count: 0, done: false, capped: false }
    }
    fn invalidate(&mut self) {
        self.key.clear();
        self.done = false;
    }
}

#[derive(Clone, Copy)]
struct ReplaceGeom {
    col: usize,
    row: usize,
    width: usize,
    height: usize,
    replace_btn: (usize, usize, usize),
    cancel_btn: (usize, usize, usize),
    field_rows: [usize; 3],
}

impl ReplaceGeom {
    fn contains(&self, x: usize, y: usize) -> bool {
        x >= self.col && x < self.col + self.width && y >= self.row && y < self.row + self.height
    }
    fn hits(&self, x: usize, y: usize, btn: (usize, usize, usize)) -> bool {
        y == btn.1 && x >= btn.0 && x < btn.0 + btn.2
    }
    fn field_at(&self, y: usize) -> Option<usize> {
        self.field_rows.iter().position(|row| *row == y)
    }
}

fn is_ctrl_tab(k: &str) -> bool {
    matches!(k, "\x1b[1;5I" | "\x1b[27;5;9~" | "\x1b[9;5u")
}
fn is_ctrl_shift_tab(k: &str) -> bool {
    matches!(k, "\x1b[1;6I" | "\x1b[27;6;9~" | "\x1b[9;6u")
}

fn escape_sequence_done(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"\x1b[M") && bytes.len() >= 6 {
        return true;
    }
    if bytes.len() < 2 {
        return false;
    }
    matches!(bytes[bytes.len() - 1], b'~' | b'u' | b'A' | b'B' | b'C' | b'D' | b'H' | b'F' | b'M' | b'm')
}

#[cfg(unix)]
fn stdin_pending() -> bool {
    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }
    unsafe extern "C" {
        fn poll(fds: *mut PollFd, nfds: c_ulong, timeout: c_int) -> c_int;
    }
    let mut fd = PollFd { fd: io::stdin().as_raw_fd(), events: 1, revents: 0 };
    unsafe { poll(&mut fd, 1, 0) > 0 }
}

#[cfg(not(unix))]
fn stdin_pending() -> bool { false }

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|window| window == needle)
}
fn remove_last_char(s: &mut String) { if let Some((idx, _)) = s.char_indices().last() { s.truncate(idx); } }

fn pos_gt(a: Pos, b: Pos) -> bool { a.line > b.line || (a.line == b.line && a.col > b.col) }
fn range_overlaps_selection(line: usize, start_col: usize, end_col: usize, a: Pos, b: Pos) -> bool {
    let start = Pos { line, col: start_col };
    let end = Pos { line, col: end_col };
    pos_gt(end, a) && pos_gt(b, start)
}

fn display_cell(ch: &str) -> String {
    if ch == "\t" { return "    ".to_string(); }
    let mut chars = ch.chars();
    if let Some(c) = chars.next() {
        if c.is_control() {
            let code = c as u32;
            if code < 128 { return format!("^{}", ((code as u8) + 64) as char); }
            return " ".to_string();
        }
    }
    ch.to_string()
}

fn text_between(lines: &[String], start: Pos, end: Pos) -> String {
    if start.line == end.line { return lines[start.line][start.col..end.col].to_string(); }
    let mut out = String::new();
    out.push_str(&lines[start.line][start.col..]);
    out.push('\n');
    for line in start.line + 1..end.line { out.push_str(&lines[line]); out.push('\n'); }
    out.push_str(&lines[end.line][..end.col]);
    out
}

fn end_pos_for_text(start: Pos, text: &str) -> Pos {
    let parts: Vec<&str> = text.split('\n').collect();
    if parts.len() == 1 { Pos { line: start.line, col: start.col + text.len() } } else { Pos { line: start.line + parts.len() - 1, col: parts.last().unwrap().len() } }
}

/// Indent unit for `Tab` and new auto-indent levels: `\t` or 4 spaces.
fn indent_unit(use_spaces: bool) -> &'static str {
    if use_spaces { "    " } else { "\t" }
}

fn indent_for_newline(before: &str, after: &str, unit: &str) -> String {
    let mut indent: String = before.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let trimmed = before.trim_end();
    if trimmed.ends_with('{') || trimmed.ends_with('[') || trimmed.ends_with('(') || trimmed.ends_with(':') { indent.push_str(unit); }
    let after_trim = after.trim_start();
    if (after_trim.starts_with('}') || after_trim.starts_with(']') || after_trim.starts_with(')')) && !indent.is_empty() {
        if indent.ends_with('\t') { indent.pop(); } else if indent.len() >= 4 { indent.truncate(indent.len() - 4); }
    }
    indent
}

/// Parse `settings.txt` (`autosave=0/1`, `indent=tabs/spaces`). Unknown or
/// missing lines keep defaults (autosave off, tabs).
fn parse_settings_text(data: &str) -> (bool, bool) {
    let mut autosave = false;
    let mut use_spaces = false;
    for line in data.lines() {
        match line.trim() {
            "autosave=1" | "autosave=on" | "autosave=true" => autosave = true,
            "autosave=0" | "autosave=off" | "autosave=false" => autosave = false,
            "indent=spaces" | "indent=spaces:4" | "indent=4" | "indent=space" => use_spaces = true,
            "indent=tabs" | "indent=tab" => use_spaces = false,
            _ => {}
        }
    }
    (autosave, use_spaces)
}

fn format_settings_text(autosave: bool, use_spaces: bool) -> String {
    format!("autosave={}\nindent={}\n", if autosave { 1 } else { 0 }, if use_spaces { "spaces" } else { "tabs" })
}

/// Net `{[(` minus `}])` on one line, ignoring brackets inside
/// `"`, `'`, `` ` `` strings (with `\` escapes) and anything after a
/// `//` comment start outside strings. Other comment styles are left in:
/// a full-line comment is skipped by the caller, an inline `#`/`--`
/// comment is miscounted only if it holds unbalanced brackets.
fn bracket_delta(line: &str) -> i32 {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if escaped { escaped = false; }
            else if c == '\\' { escaped = true; }
            else if c == q { quote = None; }
            continue;
        }
        match c {
            '"' | '\'' | '`' => quote = Some(c),
            '/' if chars.peek() == Some(&'/') => break,
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth -= 1,
            _ => {}
        }
    }
    depth
}

/// Re-indent every line: leading `}])/ ` dedents one level first, then the
/// line is prefixed with `unit` x level. Blank lines become empty. A line
/// ending in `:` (same rule as auto-indent) adds a level, like `{` does.
/// Full-line `//`, `#`, `--` comments keep the current level. Heuristic —
/// continuation lines and switch `case:` bodies may need a manual nudge.
fn reindent_lines(lines: &[String], unit: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(lines.len());
    let mut level = 0i32;
    for line in lines {
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            out.push(String::new());
            continue;
        }
        let is_comment = trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with("--");
        let eff = if matches!(trimmed.chars().next(), Some('}' | ']' | ')')) {
            (level - 1).max(0)
        } else {
            level
        };
        out.push(format!("{}{trimmed}", unit.repeat(eff as usize)));
        if !is_comment {
            level += bracket_delta(trimmed);
            if trimmed.ends_with(':') {
                level += 1;
            }
        }
        if level < 0 {
            level = 0;
        }
    }
    out
}

fn find_in_line(line: &str, needle: &str, offset: usize, ignore_case: bool) -> Option<usize> {
    let offset = clamp_char_boundary(line, min(offset, line.len()));
    if ignore_case {
        let hay = line[offset..].to_ascii_lowercase();
        let n = needle.to_ascii_lowercase();
        hay.find(&n).map(|p| offset + p)
    } else { line[offset..].find(needle).map(|p| offset + p) }
}

fn parse_quick_open_query(query: &str) -> (bool, String, Option<usize>) {
    let q = query.trim();
    if let Some(rest) = q.strip_prefix(':') {
        return (true, String::new(), rest.parse().ok());
    }
    if let Some((left, right)) = q.rsplit_once(':') {
        if let Ok(n) = right.parse::<usize>() { return (false, left.to_string(), Some(n)); }
    }
    (false, q.to_string(), None)
}

fn quick_score(label: &str, query: &str) -> Option<i32> {
    let label_l = label.to_ascii_lowercase();
    let query_l = query.to_ascii_lowercase();
    if query_l.is_empty() { return Some(0); }
    if let Some(pos) = label_l.find(&query_l) { return Some(pos as i32); }
    let mut score = 0i32;
    let mut last = 0usize;
    for ch in query_l.chars() {
        if let Some(pos) = label_l[last..].find(ch) {
            score += pos as i32 + 2;
            last += pos + ch.len_utf8();
        } else { return None; }
    }
    Some(score + 50)
}

/// Byte ranges in `text` to render bold for `query`.
/// Mirrors `quick_score()`: contiguous substring wins, else per-char fuzzy.
fn match_bold_ranges(text: &str, query: &str) -> Vec<(usize, usize)> {
    let q = query.trim();
    if q.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let text_l = text.to_ascii_lowercase();
    let q_l = q.to_ascii_lowercase();
    if let Some(byte_pos) = text_l.find(&q_l) {
        // Map back to original byte range (ASCII-lowercase keeps byte len).
        let end = (byte_pos + q.len()).min(text.len());
        let end = clamp_char_boundary(text, end);
        return vec![(byte_pos, end)];
    }
    // Fuzzy: bold each query char at its first in-order occurrence.
    let mut out = Vec::new();
    let mut search_from = 0usize;
    for ch in q_l.chars() {
        if search_from >= text_l.len() {
            break;
        }
        if let Some(rel) = text_l[search_from..].find(ch) {
            let abs = search_from + rel;
            let end = (abs + ch.len_utf8()).min(text.len());
            out.push((abs, end));
            search_from = end;
        } else {
            break;
        }
    }
    out
}

/// Wrap byte ranges in bold on/off. Caller must size with `fit_ansi()`.
fn apply_bold_ansi(text: &str, ranges: &[(usize, usize)]) -> String {
    if ranges.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut cursor = 0usize;
    for (a, b) in ranges {
        let a = (*a).min(text.len());
        let b = (*b).min(text.len()).max(a);
        if a > cursor {
            out.push_str(&text[cursor..a]);
        }
        out.push_str("\x1b[1m");
        out.push_str(&text[a..b]);
        out.push_str("\x1b[22m");
        cursor = b;
    }
    if cursor < text.len() {
        out.push_str(&text[cursor..]);
    }
    out
}

fn extract_symbols(text: &str, syntax: SyntaxMode) -> Vec<(String, usize)> {
    plugins::extract_symbols(text, syntax)
}

fn is_word_char(s: &str) -> bool { s.chars().next().map(|c| c.is_alphanumeric() || c == '_').unwrap_or(false) }
fn is_space_char(s: &str) -> bool { s.chars().next().map(|c| c.is_whitespace()).unwrap_or(false) }

fn stty_command() -> Command {
    let mut cmd = Command::new("stty");
    if let Ok(tty) = File::open("/dev/tty") {
        cmd.stdin(tty);
    } else {
        cmd.stdin(Stdio::inherit());
    }
    cmd
}

fn stty_output<const N: usize>(args: [&str; N]) -> io::Result<Vec<u8>> {
    let out = stty_command().args(args).output()?;
    if out.status.success() { Ok(out.stdout) } else { Err(io::Error::new(io::ErrorKind::Other, "stty failed")) }
}

fn stty_status<const N: usize>(args: [&str; N]) -> io::Result<()> {
    let status = stty_command().args(args).status()?;
    if status.success() { Ok(()) } else { Err(io::Error::new(io::ErrorKind::Other, "stty failed")) }
}

#[cfg(unix)]
#[repr(C)]
struct WinSize {
    ws_row: c_ushort,
    ws_col: c_ushort,
    ws_xpixel: c_ushort,
    ws_ypixel: c_ushort,
}

#[cfg(unix)]
unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

#[cfg(unix)]
fn terminal_size_from_ioctl() -> Option<(usize, usize)> {
    // Linux and macOS/BSD use different TIOCGWINSZ request numbers.
    // Linux: 0x5413. macOS/BSD: 0x40087468 (built from _IOR('t', 104, winsize)).
    #[cfg(target_os = "macos")]
    const TIOCGWINSZ: c_ulong = 0x4008_7468;
    #[cfg(not(target_os = "macos"))]
    const TIOCGWINSZ: c_ulong = 0x5413;
    let tty = File::open("/dev/tty").ok();
    let fd = tty.as_ref().map(|f| f.as_raw_fd()).unwrap_or(0);
    let mut size = WinSize { ws_row: 0, ws_col: 0, ws_xpixel: 0, ws_ypixel: 0 };
    let ok = unsafe { ioctl(fd, TIOCGWINSZ, &mut size) } == 0;
    if ok && size.ws_row > 0 && size.ws_col > 0 {
        Some((size.ws_row as usize, size.ws_col as usize))
    } else {
        None
    }
}

#[cfg(not(unix))]
fn terminal_size_from_ioctl() -> Option<(usize, usize)> { None }

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i];
        let b1 = if i + 1 < data.len() { data[i + 1] } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0b11) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < data.len() { out.push(TABLE[(((b1 & 0b1111) << 2) | (b2 >> 6)) as usize] as char); } else { out.push('='); }
        if i + 2 < data.len() { out.push(TABLE[(b2 & 0b11_1111) as usize] as char); } else { out.push('='); }
        i += 3;
    }
    out
}

/// Update check: compare our version against `Cargo.toml` on GitHub main.
/// Runs once at launch (short curl timeout, silent on any failure). Set
/// `AZ_NO_UPDATE_CHECK=1` to skip.
const UPDATE_CHECK_URL: &str = "https://raw.githubusercontent.com/arazgholami/az/refs/heads/main/Cargo.toml";

/// The one command the update button runs: same repo the version was
/// checked against, executed with the terminal restored so progress and
/// password prompts are visible.
const UPDATE_INSTALL_CMD: &str = "curl -fsSL https://raw.githubusercontent.com/arazgholami/az/refs/heads/main/install.sh | sh";

/// Reads the `[package] version` from Cargo.toml text.
fn parse_remote_version(text: &str) -> Option<String> {
    let mut in_package = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_package = t == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        let Some(rest) = t.strip_prefix("version") else { continue; };
        let Some(rest) = rest.trim_start().strip_prefix('=') else { continue; };
        let Some(quoted) = rest.trim_start().strip_prefix('"') else { continue; };
        let Some(end) = quoted.find('"') else { continue; };
        return Some(quoted[..end].to_string());
    }
    None
}

fn version_part_num(s: &str) -> u64 {
    s.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)
}

/// True when `remote` is a strictly newer dotted version than `local`.
fn is_newer_version(remote: &str, local: &str) -> bool {
    let r: Vec<&str> = remote.trim().split('.').collect();
    let l: Vec<&str> = local.trim().split('.').collect();
    for i in 0..max(r.len(), l.len()) {
        let a = r.get(i).map(|s| version_part_num(s)).unwrap_or(0);
        let b = l.get(i).map(|s| version_part_num(s)).unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

fn osc52_sequence(text: &str) -> String {
    format!("\x1b]52;c;{}\x07", base64_encode(text.as_bytes()))
}

/// Pipe `text` to a clipboard tool's stdin. True only on exit success.
fn pipe_to_clipboard_tool(prog: &str, args: &[&str], text: &str) -> bool {
    let mut child = match Command::new(prog)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    let wrote = child
        .stdin
        .as_mut()
        .map(|s| s.write_all(text.as_bytes()).is_ok())
        .unwrap_or(false);
    // Close stdin so the tool sees EOF before we wait: clipboard tools
    // (wl-copy/xclip/xsel/pbcopy) read stdin to end before exiting, so
    // waiting with the pipe still open deadlocks the editor.
    drop(child.stdin.take());
    child.wait().map(|s| s.success()).unwrap_or(false) && wrote
}

/// Best-effort verified clipboard write via external tools:
/// Wayland (`wl-copy`), X11 (`xclip`/`xsel`), macOS (`pbcopy`).
fn try_clipboard_tool(text: &str) -> bool {
    if env::var("WAYLAND_DISPLAY").is_ok() && pipe_to_clipboard_tool("wl-copy", &[], text) {
        return true;
    }
    if env::var("DISPLAY").is_ok() {
        if pipe_to_clipboard_tool("xclip", &["-selection", "clipboard"], text) {
            return true;
        }
        if pipe_to_clipboard_tool("xsel", &["--clipboard", "--input"], text) {
            return true;
        }
    }
    pipe_to_clipboard_tool("pbcopy", &[], text)
}

/// Read the OS clipboard. `Some("")` means a tool answered and it was empty.
/// `None` means no tool could be used; the caller tries the Wayland protocol.
fn read_clipboard_command(prog: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn read_system_clipboard() -> Option<String> {
    if env::var("WAYLAND_DISPLAY").is_ok() {
        if let Some(text) = read_clipboard_command("wl-paste", &["-n"]) {
            return Some(text);
        }
    }
    if env::var("DISPLAY").is_ok() {
        if let Some(text) = read_clipboard_command("xclip", &["-selection", "clipboard", "-o"]) {
            return Some(text);
        }
        if let Some(text) = read_clipboard_command("xsel", &["--clipboard", "--output"]) {
            return Some(text);
        }
    }
    if let Some(text) = read_clipboard_command("pbpaste", &[]) {
        return Some(text);
    }
    wayland_clip::paste()
}

fn simple_hash(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
    format!("{h:016x}")
}

fn escape_state(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '=' => out.push_str("\\e"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape_state(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('e') => out.push('='),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else { out.push(c); }
    }
    out
}

fn parse_state_headers(headers: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in headers.lines() {
        if let Some((k, v)) = line.split_once('=') { map.insert(k.to_string(), unescape_state(v)); }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_path_file_line() {
        assert_eq!(parse_cli_path("main.rs:20"), ("main.rs".to_string(), Some(20)));
        assert_eq!(parse_cli_path("a/b.php:1"), ("a/b.php".to_string(), Some(1)));
    }

    #[test]
    fn cli_path_bare_line() {
        assert_eq!(parse_cli_path(":20"), (".".to_string(), Some(20)));
    }

    #[test]
    fn cli_path_plain() {
        assert_eq!(parse_cli_path("src/main.rs"), ("src/main.rs".to_string(), None));
        assert_eq!(parse_cli_path("."), (".".to_string(), None));
    }

    #[test]
    fn absolute_is_absolute() {
        let p = absolute_path(Path::new("src/main.rs"), None);
        assert!(p.is_absolute(), "expected absolute, got {p:?}");
    }

    #[test]
    fn absolute_normalises_dotdot() {
        let cwd = env::current_dir().unwrap();
        let p = absolute_path(Path::new("a/../b"), Some(&cwd));
        assert!(!p.to_string_lossy().contains(".."));
        assert!(p.to_string_lossy().ends_with("b"));
    }

    #[test]
    fn quick_open_query_parsing() {
        assert_eq!(
            parse_quick_open_query(":20"),
            (true, String::new(), Some(20))
        );
        let (bare, q, line) = parse_quick_open_query("main.rs:20");
        assert!(!bare);
        assert_eq!(q, "main.rs");
        assert_eq!(line, Some(20));
    }

    #[test]
    fn html_auto_close_recovers_tag_after_gt() {
        assert_eq!(
            crate::plugins::html::last_unclosed_tag("<div>"),
            Some("div".to_string())
        );
        assert_eq!(crate::plugins::html::last_unclosed_tag("<br/>"), None);
        assert_eq!(
            crate::plugins::html::last_unclosed_tag("</div>"),
            None
        );
    }

    #[test]
    fn find_case_insensitive() {
        assert_eq!(find_in_line("Hello World", "world", 0, true), Some(6));
        assert_eq!(find_in_line("Hello World", "world", 0, false), None);
    }

    #[test]
    fn search_query_percent_is_case_sensitive() {
        assert_eq!(parse_search_query("%Foo"), ("Foo".to_string(), false));
        assert_eq!(parse_search_query("Foo"), ("Foo".to_string(), true));
        assert_eq!(parse_search_query("%"), (String::new(), false));
        assert_eq!(parse_search_query(""), (String::new(), true));
    }

    #[test]
    fn project_line_matches_respects_case() {
        assert!(project_line_matches("Hello World", "world", true));
        assert!(!project_line_matches("Hello World", "world", false));
        assert!(project_line_matches("Hello World", "World", false));
        assert!(!project_line_matches("anything", "", true));
        assert!(!project_line_matches("anything", "", false));
    }

    #[test]
    fn ctrl_navigation_bindings() {
        assert!(is_ctrl_home("\x1b[1;5H"));
        assert!(is_ctrl_home("\x1b[7;5~"));
        assert!(!is_ctrl_home("\x1b[H"));
        assert!(is_ctrl_end("\x1b[1;5F"));
        assert!(is_ctrl_end("\x1b[8;5~"));
        assert!(!is_ctrl_end("\x1b[F"));
        assert!(is_alt_up("\x1b[1;3A"));
        assert!(is_alt_up("\x1b\x1b[A"));
        assert!(!is_alt_up("\x1b[A"));
        assert!(is_alt_down("\x1b[1;3B"));
        assert!(is_alt_down("\x1b\x1b[B"));
        assert!(!is_alt_down("\x1b[B"));
        assert!(is_alt_shift_up("\x1b[1;4A"));
        assert!(is_alt_shift_up("\x1b\x1b[1;2A"));
        assert!(is_alt_shift_down("\x1b[1;4B"));
        assert!(is_alt_shift_down("\x1b\x1b[1;2B"));
        assert!(is_ctrl_shift_home("\x1b[1;6H"));
        assert!(is_ctrl_shift_end("\x1b[1;6F"));
        assert!(is_ctrl_shift_e("\x1b[69;6u"));
        assert!(is_ctrl_shift_e("\x1b[101;6u"));
        assert!(!is_ctrl_shift_e("\x1b[70;6u"));
    }

    #[test]
    fn ctrl_shift_find_bindings() {
        assert!(is_ctrl_shift_o("\x1b[79;6u"));
        assert!(is_ctrl_shift_o("\x1b[111;6u"));
        assert!(!is_ctrl_shift_o("\x1b[70;6u"));
    }

    #[test]
    fn ctrl_shift_h_binding() {
        assert!(is_ctrl_shift_h("\x1b[72;6u"));
        assert!(is_ctrl_shift_h("\x1b[104;6u"));
        assert!(!is_ctrl_shift_h("\x1b[79;6u"));
        assert!(!is_ctrl_shift_h("\x1b[H"));
    }

    #[test]
    fn replace_in_line_cases() {
        assert_eq!(replace_in_line("foo bar foo", "foo", "baz", false), ("baz bar baz".to_string(), 2));
        assert_eq!(replace_in_line("Foo BAR foo", "foo", "baz", true), ("baz BAR baz".to_string(), 2));
        assert_eq!(replace_in_line("Foo BAR", "foo", "baz", false), ("Foo BAR".to_string(), 0));
        assert_eq!(replace_in_line("aaa", "aa", "b", false), ("ba".to_string(), 1));
        assert_eq!(replace_in_line("hello", "", "x", false), ("hello".to_string(), 0));
        assert_eq!(replace_in_line("hello", "l", "", false), ("heo".to_string(), 2));
        assert_eq!(replace_in_line("héllo Héllo", "héllo", "hi", true), ("hi hi".to_string(), 2));
        assert_eq!(count_matches_in_line("foo Foo", "foo", true), 2);
        assert_eq!(count_matches_in_line("foo Foo", "foo", false), 1);
        assert_eq!(count_matches_in_line("anything", "", true), 0);
    }

    #[test]
    fn context_menu_geometry_clamps() {
        // Fits as requested: items plus title, rule, and borders.
        assert_eq!(context_menu_geometry(6, 20, 10, 5, 80, 24), (10, 5, 26, 10));
        // Bottom-right corner: shifted up/left, status line stays clear.
        let (c, r, w, h) = context_menu_geometry(9, 20, 79, 23, 80, 24);
        assert_eq!((w, h), (26, 13));
        assert!(c + w - 1 <= 80);
        assert!(r + h - 1 <= 23);
        // Narrow terminal: width clamped, still on screen.
        let (c2, r2, w2, h2) = context_menu_geometry(9, 40, 30, 9, 30, 10);
        assert!(w2 <= 28 && c2 >= 1 && c2 + w2 - 1 <= 30);
        assert!(r2 >= 1 && r2 + h2 - 1 <= 9);
    }

    #[test]
    fn titlebar_layout_keeps_rendered_actions_and_hitboxes_in_bounds() {
        let clock = "06:43 PM  09/10/2026";
        for cols in [30, 31, 40, 41, 64, 80] {
            let layout = titlebar_layout(cols, "editor", clock);
            let quit_end = layout.quit_start + visual_width(QUIT_LABEL) - 1;
            assert!(layout.quit_start > layout.prefix_width, "quit overlaps prefix at {cols} columns");
            assert!(quit_end <= cols, "quit extends past {cols} columns");
            let mut previous_end = layout.prefix_width;
            let mut occupied = layout.prefix_width;
            for (label, _, start, end) in &layout.buttons {
                assert!(*start > previous_end, "button {label:?} overlaps at {cols} columns");
                assert!(*end < layout.quit_start, "button {label:?} overlaps Quit at {cols} columns");
                previous_end = *end;
                occupied += 1 + visual_width(label);
            }
            let filler = layout.quit_start.saturating_sub(occupied + 1);
            let total = occupied + filler + visual_width(QUIT_LABEL) + visual_width(&layout.clock);
            assert_eq!(total, cols, "titlebar should use exactly the terminal width");
        }
        let narrow = titlebar_layout(30, "editor", clock);
        assert!(narrow.clock.is_empty());
        assert_eq!(narrow.buttons[0].1, "quick-open");
        assert!(titlebar_layout(40, "editor", clock).buttons.iter().any(|b| b.1 == "commands"));
        assert_eq!(titlebar_layout(80, "editor", clock).buttons.len(), 3);
    }

    #[test]
    fn status_chip_clicks_map_to_autosave_and_indent_actions() {
        assert_eq!(status_chip_action(" autosave:on "), Some(StatusClickAction::ToggleAutosave));
        assert_eq!(status_chip_action(" autosave:off "), Some(StatusClickAction::ToggleAutosave));
        assert_eq!(status_chip_action(" tabs "), Some(StatusClickAction::ToggleIndent));
        assert_eq!(status_chip_action(" spaces:4 "), Some(StatusClickAction::ToggleIndent));
        assert_eq!(status_chip_action(" tree shown "), Some(StatusClickAction::ToggleTree));
        assert_eq!(status_chip_action(" tree hidden "), Some(StatusClickAction::ToggleTree));
        assert_eq!(status_chip_action(" PHP "), None);

        let autosave = Some((4, 16));
        let indent = Some((20, 29));
        let tree = Some((31, 41));
        assert_eq!(status_click_action(4, autosave, indent, tree), Some(StatusClickAction::ToggleAutosave));
        assert_eq!(status_click_action(29, autosave, indent, tree), Some(StatusClickAction::ToggleIndent));
        assert_eq!(status_click_action(31, autosave, indent, tree), Some(StatusClickAction::ToggleTree));
        assert_eq!(status_click_action(17, autosave, indent, tree), None);
    }

    #[test]
    fn tree_row_indices_include_the_tabbar_row() {
        assert_eq!(tree_row_index(0, 3), 0);
        assert_eq!(tree_row_index(5, 3), 5);
        assert_eq!(tree_row_index(5, 4), 6);

        let mut editor = Editor::new(vec!["az".into()]);
        editor.cols = 80;
        editor.tree_width = 28;
        editor.needs_tree_refresh = false;
        editor.tree_rows = vec![
            TreeRow { path: editor.root.clone(), is_dir: true, depth: 0, name: "PROJECT".into() },
            TreeRow { path: editor.root.join("child.rs"), is_dir: false, depth: 1, name: "child.rs".into() },
        ];
        let tabbar = editor.render_tabbar();
        let first_content_row = editor.render_tree_line(0);
        assert!(tabbar.contains("PROJECT"));
        assert!(first_content_row.contains("child.rs"));
        assert!(!first_content_row.contains("PROJECT"));

        editor.handle_mouse(MouseEvent { button: 0, x: 1, y: 3, is_release: false });
        assert!(!editor.expanded.contains(&editor.root), "clicking the aligned root row should toggle it");
        editor.handle_mouse(MouseEvent { button: 65, x: 1, y: 3, is_release: false });
        assert_eq!(editor.tree_index, 1, "wheel over the tree header should move tree selection");
    }

    #[test]
    fn repeated_tree_wheel_reports_from_one_notch_are_coalesced() {
        let now = Instant::now();
        let down = MouseEvent { button: 65, x: 12, y: 8, is_release: false };
        let previous = Some(TreeWheelStamp { at: now, scroll_up: false, x: 12, y: 8 });
        assert!(duplicate_tree_wheel_report(previous, down, now + Duration::from_millis(15)));
        assert!(!duplicate_tree_wheel_report(previous, down, now + Duration::from_millis(40)));
        assert!(!duplicate_tree_wheel_report(previous, MouseEvent { x: 13, ..down }, now + Duration::from_millis(15)));
        assert!(!duplicate_tree_wheel_report(previous, MouseEvent { button: 64, ..down }, now + Duration::from_millis(15)));
    }

    #[test]
    fn triple_tree_wheel_burst_moves_selection_once() {
        let mut editor = Editor::new(vec!["az".into()]);
        editor.tree_width = 28;
        editor.needs_tree_refresh = false;
        editor.tree_rows = (0..5)
            .map(|index| TreeRow {
                path: editor.root.join(format!("f{index}")),
                is_dir: false,
                depth: 1,
                name: format!("f{index}"),
            })
            .collect();
        editor.tree_index = 0;
        let burst = "\x1b[<65;5;3M".repeat(3);
        editor.handle_key(burst);
        assert_eq!(editor.tree_index, 1);
    }

    #[test]
    fn author_dialog_and_palette_aliases_show_contact_details() {
        let mut editor = Editor::new(vec!["az".into()]);
        editor.cols = 30;
        editor.rows = 10;
        let dialog = editor.author_dialog();
        for text in [" Author ", "az", "Made by Araz Gray", "arazgray.com", "hi@arazgray.com"] {
            assert!(dialog.contains(text), "missing {text:?} from author dialog");
        }
        let commands = editor.command_items();
        for (label, action) in [("Author", "author"), ("Contact", "contact"), ("Support", "support")] {
            assert!(commands.iter().any(|item| item.label.starts_with(&format!("{label} (")) && item.action.as_deref() == Some(action)));
        }
    }

    #[test]
    fn status_line_records_visible_autosave_and_indent_hitboxes() {
        let mut editor = Editor::new(vec!["az".into()]);
        editor.cols = 80;
        editor.rows = 24;
        editor.status_line = 24;
        let off_line = editor.render_status_line();
        assert!(off_line.contains("autosave:off"));
        assert!(off_line.contains("tree shown"));
        let autosave = editor.autosave_hitbox.expect("autosave chip should be clickable");
        let indent = editor.indent_hitbox.expect("indent chip should be clickable");
        let tree = editor.tree_hitbox.expect("tree chip should be clickable");
        assert!(tree.1 < autosave.0);
        assert!(autosave.1 < indent.0);
        assert_eq!(status_click_action(autosave.0, Some(autosave), Some(indent), Some(tree)), Some(StatusClickAction::ToggleAutosave));
        assert_eq!(status_click_action(indent.0, Some(autosave), Some(indent), Some(tree)), Some(StatusClickAction::ToggleIndent));
        assert_eq!(status_click_action(tree.0, Some(autosave), Some(indent), Some(tree)), Some(StatusClickAction::ToggleTree));

        let tree = editor.tree_hitbox.expect("tree chip should be clickable");
        editor.handle_mouse(MouseEvent { button: 0, x: tree.0, y: editor.status_line, is_release: false });
        assert!(editor.sidebar_hidden);
        assert!(editor.render_status_line().contains("tree hidden"));
        let hidden_tree = editor.tree_hitbox.expect("hidden tree chip should remain clickable");
        editor.handle_mouse(MouseEvent { button: 0, x: hidden_tree.0, y: editor.status_line, is_release: false });
        assert!(!editor.sidebar_hidden);

        editor.autosave = true;
        let on_line = editor.render_status_line();
        assert!(on_line.contains("autosave:on"));
        assert!(editor.autosave_hitbox.is_some());
    }

    #[test]
    fn tree_double_click_does_not_change_activation_into_rename() {
        let path = Path::new("src/main.rs");
        let now = Instant::now();
        assert!(is_tree_double_click(Some(path), Some(now), path, now + Duration::from_millis(300)));
        assert!(!is_tree_double_click(Some(path), Some(now), path, now + Duration::from_millis(500)));
        assert!(!is_tree_double_click(Some(Path::new("src/lib.rs")), Some(now), path, now));
        assert!(!is_tree_double_click(Some(path), None, path, now));
    }

    #[test]
    fn visual_ellipsis_respects_cell_width() {
        let path = "very/long/日本語/file.rs";
        for width in 0..=12 {
            let shown = ellipsize_visual(path, width);
            assert!(visual_width(&shown) <= width, "{shown:?} exceeds {width} cells");
        }
        assert_eq!(ellipsize_visual("short.rs", 20), "short.rs");
        assert!(ellipsize_visual(path, 9).contains('…'));
        for width in 0..=16 {
            let chip = status_path_chip(path, width);
            assert!(visual_width(&chip) <= width, "status chip {chip:?} exceeds {width} cells");
        }
    }

    #[test]
    fn compact_welcome_keeps_version_shortcuts_and_continue_hint_visible() {
        let mut editor = Editor::new(vec!["az".into()]);
        editor.cols = 30;
        editor.rows = 10;
        let welcome = editor.welcome_dialog();
        assert!(welcome.contains(&format!("Version: {}", env!("CARGO_PKG_VERSION"))));
        assert!(welcome.contains("Ctrl+K: shortcuts"));
        assert!(welcome.contains("Any key to continue"));
    }

    #[test]
    fn ctrl_k_binding() {
        assert!(is_ctrl_k("\x0b"));
        assert!(is_ctrl_k("\x1b[75;5u"));
        assert!(is_ctrl_k("\x1b[107;5u"));
        assert!(!is_ctrl_k("\x1f"));
        assert!(!is_ctrl_k("k"));
        // Shortcuts dialog has full coverage including itself.
        for want in [
            "Ctrl+S", "Ctrl+O", "Ctrl+P", "Ctrl+K", "Ctrl+F", "Ctrl+L",
            "Ctrl+Shift+O", "Ctrl+R", "Ctrl+Shift+H", "Ctrl+G",
        ] {
            assert!(shortcut_defs().iter().any(|(l, _)| *l == want), "missing {want}");
        }
    }

    #[test]
    fn osc52_sequence_bytes() {
        assert_eq!(osc52_sequence("hi"), "\x1b]52;c;aGk=\x07");
        assert_eq!(osc52_sequence(""), "\x1b]52;c;\x07");
        // Missing tool fails fast without hanging.
        assert!(!pipe_to_clipboard_tool("az-definitely-not-a-tool", &[], "x"));
    }

    #[test]
    fn escape_roundtrip() {
        let s = "a=b\tc\nd\\e";
        assert_eq!(unescape_state(&escape_state(s)), s);
    }

    fn has_comment(segs: &[crate::Segment]) -> bool {
        segs.iter().any(|s| s.color == crate::COMMENT)
    }

    #[test]
    fn blade_css_id_is_not_php_comment() {
        // Real Blade <style> case: #header is ID selector, not PHP `#` comment.
        let segs = crate::plugins::highlight_segments("#header { background: #fff; }", SyntaxMode::Blade);
        assert!(!has_comment(&segs), "CSS ID line flagged as comment: {segs:?}");
        // ID selector should highlight (yellow), hex should highlight (orange via css).
        let id_hit = segs.iter().any(|s| s.start == 0 && s.end == 7);
        assert!(id_hit, "expected #header range, got {segs:?}");
    }

    #[test]
    fn blade_hex_color_is_not_comment() {
        let segs = crate::plugins::highlight_segments("  color: #fff;", SyntaxMode::Blade);
        assert!(!has_comment(&segs), "hex color flagged as comment: {segs:?}");
    }

    #[test]
    fn blade_href_hash_is_not_comment() {
        let segs = crate::plugins::highlight_segments("<a href=\"#section\">", SyntaxMode::Blade);
        assert!(!has_comment(&segs), "href #section flagged as comment: {segs:?}");
    }

    #[test]
    fn blade_https_is_not_comment() {
        let segs = crate::plugins::highlight_segments("<a href=\"https://example.com\">", SyntaxMode::Blade);
        assert!(!has_comment(&segs), "https URL flagged as comment: {segs:?}");
        let segs_php = crate::plugins::highlight_segments("$u = \"https://example.com\";", SyntaxMode::Php);
        assert!(!has_comment(&segs_php), "PHP string URL flagged as comment: {segs_php:?}");
    }

    #[test]
    fn php_real_comments_still_work() {
        let segs = crate::plugins::highlight_segments("# real comment", SyntaxMode::Php);
        assert!(has_comment(&segs));
        let segs2 = crate::plugins::highlight_segments("$x = 1; // trailing", SyntaxMode::Php);
        assert!(has_comment(&segs2));
    }

    #[test]
    fn blade_directive_vs_email() {
        let segs = crate::plugins::highlight_segments("  @if($x)", SyntaxMode::Blade);
        assert!(segs.iter().any(|s| s.color == crate::PURPLE), "expected @if purple: {segs:?}");
        let segs2 = crate::plugins::highlight_segments("contact user@example.com here", SyntaxMode::Blade);
        // @example in email must NOT be marked as Blade directive.
        let bad = segs2.iter().any(|s| s.color == crate::PURPLE);
        assert!(!bad, "email flagged as Blade: {segs2:?}");
    }

    #[test]
    fn new_modes_from_word_and_path() {
        use std::path::Path;
        let cases = [
            ("md", SyntaxMode::Markdown),
            ("json", SyntaxMode::Json),
            ("toml", SyntaxMode::Toml),
            ("yaml", SyntaxMode::Yaml),
            ("sh", SyntaxMode::Bash),
            ("env", SyntaxMode::Dotenv),
            ("ini", SyntaxMode::Ini),
            ("log", SyntaxMode::Log),
            ("rs", SyntaxMode::Rust),
            ("nginx", SyntaxMode::Nginx),
            ("apache", SyntaxMode::Apache),
            ("dockerfile", SyntaxMode::Dockerfile),
            ("sql", SyntaxMode::Sql),
            ("python", SyntaxMode::Python),
            ("java", SyntaxMode::Java),
            ("csharp", SyntaxMode::Csharp),
            ("cpp", SyntaxMode::Cpp),
            ("c", SyntaxMode::C),
            ("go", SyntaxMode::Go),
            ("kotlin", SyntaxMode::Kotlin),
            ("swift", SyntaxMode::Swift),
            ("ruby", SyntaxMode::Ruby),
            ("dart", SyntaxMode::Dart),
            ("scala", SyntaxMode::Scala),
            ("r", SyntaxMode::R),
            ("lua", SyntaxMode::Lua),
            ("perl", SyntaxMode::Perl),
            ("haskell", SyntaxMode::Haskell),
            ("elixir", SyntaxMode::Elixir),
            ("clojure", SyntaxMode::Clojure),
            ("zig", SyntaxMode::Zig),
            ("julia", SyntaxMode::Julia),
            ("objc", SyntaxMode::Objc),
            ("makefile", SyntaxMode::Makefile),
            ("cmake", SyntaxMode::Cmake),
            ("powershell", SyntaxMode::Powershell),
            ("proto", SyntaxMode::Proto),
            ("graphql", SyntaxMode::Graphql),
            ("terraform", SyntaxMode::Terraform),
            ("vue", SyntaxMode::Vue),
            ("svelte", SyntaxMode::Svelte),
            ("asm", SyntaxMode::Asm),
            ("tex", SyntaxMode::Tex),
            ("erlang", SyntaxMode::Erlang),
            ("solidity", SyntaxMode::Solidity),
            ("ada", SyntaxMode::Ada),
            ("arduino", SyntaxMode::Arduino),
            ("asciidoc", SyntaxMode::Asciidoc),
            ("ats", SyntaxMode::Ats),
            ("awk", SyntaxMode::Awk),
            ("batch", SyntaxMode::Bat),
            ("b", SyntaxMode::B),
            ("caddyfile", SyntaxMode::Caddyfile),
            ("cake", SyntaxMode::Cake),
            ("coffeescript", SyntaxMode::Coffeescript),
            ("conky", SyntaxMode::Conky),
            ("crontab", SyntaxMode::Crontab),
            ("crystal", SyntaxMode::Crystal),
            ("cuda", SyntaxMode::Cuda),
            ("cython", SyntaxMode::Cython),
            ("d", SyntaxMode::D),
            ("dot", SyntaxMode::Dot),
            ("ebuild", SyntaxMode::Ebuild),
            ("elm", SyntaxMode::Elm),
            ("erb", SyntaxMode::Erb),
            ("portage", SyntaxMode::Etcportage),
            ("fish", SyntaxMode::Fish),
            ("forth", SyntaxMode::Forth),
            ("fortran", SyntaxMode::Fortran),
            ("freebsd", SyntaxMode::Freebsd),
            ("fsharp", SyntaxMode::Fsharp),
            ("gdscript", SyntaxMode::Gdscript),
            ("gemini", SyntaxMode::Gemini),
            ("git-commit", SyntaxMode::Gitcommit),
            ("git-config", SyntaxMode::Gitconfig),
            ("git-rebase", SyntaxMode::Gitrebase),
            ("gleam", SyntaxMode::Gleam),
            ("glsl", SyntaxMode::Glsl),
            ("gnuplot", SyntaxMode::Gnuplot),
            ("godoc", SyntaxMode::Godoc),
            ("golo", SyntaxMode::Golo),
            ("gomod", SyntaxMode::Gomod),
            ("groff", SyntaxMode::Groff),
            ("groovy", SyntaxMode::Groovy),
            ("haml", SyntaxMode::Haml),
            ("hare", SyntaxMode::Hare),
            ("hc", SyntaxMode::Hc),
            ("inputrc", SyntaxMode::Inputrc),
            ("jinja2", SyntaxMode::Jinja2),
            ("jsonnet", SyntaxMode::Jsonnet),
            ("just", SyntaxMode::Justfile),
            ("keymap", SyntaxMode::Keymap),
            ("kickstart", SyntaxMode::Kickstart),
            ("kvlang", SyntaxMode::Kvlang),
            ("ledger", SyntaxMode::Ledger),
            ("lfe", SyntaxMode::Lfe),
            ("lilypond", SyntaxMode::Lilypond),
            ("lisp", SyntaxMode::Lisp),
            ("mail", SyntaxMode::Mail),
            ("man", SyntaxMode::Man),
            ("mc", SyntaxMode::Mc),
            ("meson", SyntaxMode::Meson),
            ("micro", SyntaxMode::Micro),
            ("mpd", SyntaxMode::Mpd),
            ("msbuild", SyntaxMode::Msbuild),
            ("nanorc", SyntaxMode::Nanorc),
            ("nftables", SyntaxMode::Nftables),
            ("nim", SyntaxMode::Nim),
            ("nix", SyntaxMode::Nix),
            ("nu", SyntaxMode::Nu),
            ("ocaml", SyntaxMode::Ocaml),
            ("octave", SyntaxMode::Octave),
            ("odin", SyntaxMode::Odin),
            ("pascal", SyntaxMode::Pascal),
            ("patch", SyntaxMode::Patch),
            ("pkg-config", SyntaxMode::Pkgconfig),
            ("peg", SyntaxMode::Peg),
            ("po", SyntaxMode::Po),
            ("pony", SyntaxMode::Pony),
            ("pov", SyntaxMode::Pov),
            ("privoxy", SyntaxMode::Privoxy),
            ("prql", SyntaxMode::Prql),
            ("puppet", SyntaxMode::Puppet),
            ("raku", SyntaxMode::Raku),
            ("renpy", SyntaxMode::Renpy),
            ("rpmspec", SyntaxMode::Rpmspec),
            ("rst", SyntaxMode::Rest),
            ("sage", SyntaxMode::Sage),
            ("salt", SyntaxMode::Salt),
            ("sed", SyntaxMode::Sed),
            ("smalltalk", SyntaxMode::Smalltalk),
            ("stata", SyntaxMode::Stata),
            ("tcl", SyntaxMode::Tcl),
            ("twig", SyntaxMode::Twig),
            ("v", SyntaxMode::V),
            ("vala", SyntaxMode::Vala),
            ("verilog", SyntaxMode::Verilog),
            ("vhdl", SyntaxMode::Vhdl),
            ("vi", SyntaxMode::Vi),
            ("xresources", SyntaxMode::Xresources),
            ("yum", SyntaxMode::Yum),
            ("zscript", SyntaxMode::Zscript),
            ("openscad", SyntaxMode::Scad),
            ("ts", SyntaxMode::TypeScript),
            ("xml", SyntaxMode::Xml),
        ];
        for (word, mode) in cases {
            assert_eq!(SyntaxMode::from_word(word), Some(mode), "word {word}");
        }
        assert_eq!(SyntaxMode::from_path(Some(Path::new("x.md"))), SyntaxMode::Markdown);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("x.json"))), SyntaxMode::Json);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("Cargo.toml"))), SyntaxMode::Toml);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.yaml"))), SyntaxMode::Yaml);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("run.sh"))), SyntaxMode::Bash);
        assert_eq!(SyntaxMode::from_path(Some(Path::new(".env"))), SyntaxMode::Dotenv);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("app.ini"))), SyntaxMode::Ini);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("out.log"))), SyntaxMode::Log);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("main.rs"))), SyntaxMode::Rust);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("Dockerfile"))), SyntaxMode::Dockerfile);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("q.sql"))), SyntaxMode::Sql);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.ts"))), SyntaxMode::TypeScript);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.xml"))), SyntaxMode::Xml);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("nginx.conf"))), SyntaxMode::Nginx);
        assert_eq!(SyntaxMode::from_path(Some(Path::new(".htaccess"))), SyntaxMode::Apache);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.service"))), SyntaxMode::Systemd);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.py"))), SyntaxMode::Python);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("A.java"))), SyntaxMode::Java);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.cs"))), SyntaxMode::Csharp);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.cpp"))), SyntaxMode::Cpp);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.c"))), SyntaxMode::C);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.go"))), SyntaxMode::Go);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.kt"))), SyntaxMode::Kotlin);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.swift"))), SyntaxMode::Swift);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.rb"))), SyntaxMode::Ruby);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("Gemfile"))), SyntaxMode::Ruby);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.dart"))), SyntaxMode::Dart);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.scala"))), SyntaxMode::Scala);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.r"))), SyntaxMode::R);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.lua"))), SyntaxMode::Lua);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.pl"))), SyntaxMode::Perl);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.hs"))), SyntaxMode::Haskell);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.ex"))), SyntaxMode::Elixir);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.clj"))), SyntaxMode::Clojure);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.zig"))), SyntaxMode::Zig);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.jl"))), SyntaxMode::Julia);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.m"))), SyntaxMode::Objc);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("Makefile"))), SyntaxMode::Makefile);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("build.mk"))), SyntaxMode::Makefile);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("CMakeLists.txt"))), SyntaxMode::Cmake);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("run.ps1"))), SyntaxMode::Powershell);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.proto"))), SyntaxMode::Proto);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.graphql"))), SyntaxMode::Graphql);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("main.tf"))), SyntaxMode::Terraform);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("App.vue"))), SyntaxMode::Vue);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("App.svelte"))), SyntaxMode::Svelte);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("boot.s"))), SyntaxMode::Asm);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("paper.tex"))), SyntaxMode::Tex);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("server.erl"))), SyntaxMode::Erlang);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("Token.sol"))), SyntaxMode::Solidity);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.ads"))), SyntaxMode::Ada);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.ino"))), SyntaxMode::Arduino);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.asc"))), SyntaxMode::Asciidoc);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.dats"))), SyntaxMode::Ats);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.awk"))), SyntaxMode::Awk);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.bat"))), SyntaxMode::Bat);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.b"))), SyntaxMode::B);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("caddyfile"))), SyntaxMode::Caddyfile);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.cake"))), SyntaxMode::Cake);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.coffee"))), SyntaxMode::Coffeescript);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("conky.conf"))), SyntaxMode::Conky);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("crontab"))), SyntaxMode::Crontab);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.cr"))), SyntaxMode::Crystal);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.cu"))), SyntaxMode::Cuda);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.pyx"))), SyntaxMode::Cython);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.d"))), SyntaxMode::D);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.dot"))), SyntaxMode::Dot);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.ebuild"))), SyntaxMode::Ebuild);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.elm"))), SyntaxMode::Elm);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.erb"))), SyntaxMode::Erb);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.keywords"))), SyntaxMode::Etcportage);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.fish"))), SyntaxMode::Fish);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.forth"))), SyntaxMode::Forth);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.f"))), SyntaxMode::Fortran);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("generic"))), SyntaxMode::Freebsd);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.fs"))), SyntaxMode::Fsharp);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.gd"))), SyntaxMode::Gdscript);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.gmi"))), SyntaxMode::Gemini);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("commit_editmsg"))), SyntaxMode::Gitcommit);
        assert_eq!(SyntaxMode::from_path(Some(Path::new(".gitconfig"))), SyntaxMode::Gitconfig);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("git-rebase-todo"))), SyntaxMode::Gitrebase);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.gleam"))), SyntaxMode::Gleam);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.frag"))), SyntaxMode::Glsl);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.gnu"))), SyntaxMode::Gnuplot);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.godoc"))), SyntaxMode::Godoc);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.golo"))), SyntaxMode::Golo);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("go.mod"))), SyntaxMode::Gomod);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.me"))), SyntaxMode::Groff);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.groovy"))), SyntaxMode::Groovy);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.haml"))), SyntaxMode::Haml);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.ha"))), SyntaxMode::Hare);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.hc"))), SyntaxMode::Hc);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("inputrc"))), SyntaxMode::Inputrc);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.j2"))), SyntaxMode::Jinja2);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.jsonnet"))), SyntaxMode::Jsonnet);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.just"))), SyntaxMode::Justfile);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.map"))), SyntaxMode::Keymap);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.ks"))), SyntaxMode::Kickstart);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.kv"))), SyntaxMode::Kvlang);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.ledger"))), SyntaxMode::Ledger);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.lfe"))), SyntaxMode::Lfe);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.ly"))), SyntaxMode::Lilypond);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.el"))), SyntaxMode::Lisp);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.eml"))), SyntaxMode::Mail);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.1"))), SyntaxMode::Man);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.mc"))), SyntaxMode::Mc);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("meson.build"))), SyntaxMode::Meson);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.micro"))), SyntaxMode::Micro);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("mpd.conf"))), SyntaxMode::Mpd);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.props"))), SyntaxMode::Msbuild);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("nanorc"))), SyntaxMode::Nanorc);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("nftables.conf"))), SyntaxMode::Nftables);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.nim"))), SyntaxMode::Nim);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.nix"))), SyntaxMode::Nix);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.nu"))), SyntaxMode::Nu);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.ml"))), SyntaxMode::Ocaml);
        assert_eq!(SyntaxMode::from_word("octave"), Some(SyntaxMode::Octave));
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.odin"))), SyntaxMode::Odin);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.pas"))), SyntaxMode::Pascal);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.patch"))), SyntaxMode::Patch);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.pc"))), SyntaxMode::Pkgconfig);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.peg"))), SyntaxMode::Peg);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.po"))), SyntaxMode::Po);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.pony"))), SyntaxMode::Pony);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.pov"))), SyntaxMode::Pov);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.action"))), SyntaxMode::Privoxy);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.prql"))), SyntaxMode::Prql);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.pp"))), SyntaxMode::Puppet);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.p6"))), SyntaxMode::Raku);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.rpy"))), SyntaxMode::Renpy);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.spec"))), SyntaxMode::Rpmspec);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.rest"))), SyntaxMode::Rest);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.sage"))), SyntaxMode::Sage);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.sls"))), SyntaxMode::Salt);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.sed"))), SyntaxMode::Sed);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.st"))), SyntaxMode::Smalltalk);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.do"))), SyntaxMode::Stata);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.tcl"))), SyntaxMode::Tcl);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.twig"))), SyntaxMode::Twig);
        assert_eq!(SyntaxMode::from_word("v"), Some(SyntaxMode::V));
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.vala"))), SyntaxMode::Vala);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.v"))), SyntaxMode::Verilog);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.vhdl"))), SyntaxMode::Vhdl);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.vim"))), SyntaxMode::Vi);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("xdefaults"))), SyntaxMode::Xresources);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.repo"))), SyntaxMode::Yum);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.zc"))), SyntaxMode::Zscript);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("a.scad"))), SyntaxMode::Scad);
    }

    #[test]
    fn parity_conflicts_keep_existing_modes() {
        use std::path::Path;
        // Overlapping extensions stay with the established mode.
        assert_eq!(SyntaxMode::from_path(Some(Path::new("x.fs"))), SyntaxMode::Fsharp);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("x.f"))), SyntaxMode::Fortran);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("x.pyi"))), SyntaxMode::Python);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("x.m"))), SyntaxMode::Objc);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("x.v"))), SyntaxMode::Verilog);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("x.hh"))), SyntaxMode::Cpp);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("x.mm"))), SyntaxMode::Objc);
        // Special filenames and paths resolve to the new modes.
        assert_eq!(SyntaxMode::from_path(Some(Path::new("COMMIT_EDITMSG"))), SyntaxMode::Gitcommit);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("go.mod"))), SyntaxMode::Gomod);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("Jenkinsfile"))), SyntaxMode::Groovy);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("meson.build"))), SyntaxMode::Meson);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("Xmodmap"))), SyntaxMode::Keymap);
        assert_eq!(SyntaxMode::from_path(Some(Path::new(".vimrc"))), SyntaxMode::Vi);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("x.repo"))), SyntaxMode::Yum);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("Justfile"))), SyntaxMode::Justfile);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("Caddyfile"))), SyntaxMode::Caddyfile);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("crontab"))), SyntaxMode::Crontab);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("conky.conf"))), SyntaxMode::Conky);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("mpd.conf"))), SyntaxMode::Mpd);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("nim.cfg"))), SyntaxMode::Nim);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("Xdefaults"))), SyntaxMode::Xresources);
        assert_eq!(SyntaxMode::from_path(Some(Path::new(".inputrc"))), SyntaxMode::Inputrc);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("nftables.conf"))), SyntaxMode::Nftables);
        assert_eq!(SyntaxMode::from_path(Some(Path::new(".git/config"))), SyntaxMode::Gitconfig);
    }

    #[test]
    fn plain_text_marks_symbols_and_stripes_rows() {
        use std::path::Path;
        assert_eq!(SyntaxMode::from_path(Some(Path::new("notes.txt"))), SyntaxMode::Plain);
        let line = "Hello ~!@#$%^&*()[]";
        let segs = crate::plugins::highlight_segments(line, SyntaxMode::Plain);
        assert_eq!(segs.len(), 3);
        assert_eq!(&line[segs[0].start..segs[0].end], "~!@#$%^&*");
        assert_eq!(segs[0].color, ORANGE);
        assert_eq!(&line[segs[1].start..segs[1].end], "()");
        assert_eq!(segs[1].color, BLUE);
        assert_eq!(&line[segs[2].start..segs[2].end], "[]");
        assert_eq!(segs[2].color, YELLOW);
        assert!(crate::plugins::highlight_segments("abc", SyntaxMode::Plain).is_empty());
        let digits = crate::plugins::highlight_segments("abc 123", SyntaxMode::Plain);
        assert_eq!(digits.len(), 1);
        assert_eq!(&"abc 123"[digits[0].start..digits[0].end], "123");
        assert_eq!(digits[0].color, ORANGE);
        assert_eq!(editor_row_bg(SyntaxMode::Plain, 0), BG);
        assert_eq!(editor_row_bg(SyntaxMode::Plain, 1), BG_FLOAT);
        assert_eq!(editor_row_bg(SyntaxMode::Php, 1), BG);

        let dir = std::env::temp_dir().join(format!("az-plain-stripe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("n.txt");
        std::fs::write(&file, "hello!\nworld\n").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.cols = 80;
        ed.rows = 24;
        let even = ed.render_editor_line("hello!", 0, SyntaxMode::Plain, 20);
        let odd = ed.render_editor_line("hello!", 1, SyntaxMode::Plain, 20);
        assert!(even.contains("38;2;255;158;100"), "symbol color missing: {even}");
        assert!(even.contains("48;2;26;27;38"), "even row should stay on BG: {even}");
        assert!(odd.contains("48;2;31;35;53"), "odd row should use BG_FLOAT: {odd}");
        let code = ed.render_editor_line("hello!", 1, SyntaxMode::Php, 20);
        assert!(!code.contains("48;2;31;35;53"), "code rows must not stripe: {code}");
        ed.tab_mut().syntax_mode = Some(SyntaxMode::Plain);
        let painted = ed.render_content();
        assert!(painted.contains("48;2;26;27;38"));
        assert!(painted.contains("48;2;31;35;53"));
        ed.tab_mut().syntax_mode = Some(SyntaxMode::Php);
        let code_pane = ed.render_content();
        assert!(!code_pane.contains("48;2;31;35;53"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rtl_editor_text_stays_out_of_the_tree() {
        let dir = std::env::temp_dir().join(format!("az-rtl-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("notes.txt");
        std::fs::write(&file, "x\n").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.cols = 100;
        ed.rows = 24;
        ed.tree_width = 28;
        ed.sidebar_hidden = false;
        // A large plain file, and a tree that does not fill the screen. Those
        // rows have no LTR filename, so the RTL line used to set the paragraph
        // direction and the terminal mirrored it into the sidebar.
        ed.tab_mut().lines = (0..20_000).map(|i| if i == 3 { "سلام دنیا".to_string() } else { format!("line {i}") }).collect();
        ed.tab_mut().syntax_mode = Some(SyntaxMode::Plain);
        ed.tree_rows.clear();
        let painted = ed.render_content();
        assert!(painted.contains(BIDI_LRM), "each row must force LTR");
        assert!(painted.contains(BIDI_LRI), "tree and gutter must be isolated");
        let idx = painted.find('س').expect("arabic line");
        let open = painted[..idx].rfind(BIDI_FSI).expect("editor isolate");
        let close = painted[idx..].find(BIDI_PDI).expect("isolate end");
        assert!(open < idx && close > 0);
        let row_start = painted[..idx].rfind(BIDI_LRM).expect("row mark");
        assert!(row_start < open);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_modes_highlight_smoke() {
        let cases = [
            ("# Title", SyntaxMode::Markdown),
            ("{\"a\": 1}", SyntaxMode::Json),
            ("[pkg] # c", SyntaxMode::Toml),
            ("key: 1 # c", SyntaxMode::Yaml),
            ("#!/bin/sh # c", SyntaxMode::Bash),
            ("KEY=1 # c", SyntaxMode::Dotenv),
            ("[s] ; c", SyntaxMode::Ini),
            ("2026-09-30 ERROR boom", SyntaxMode::Log),
            ("fn main() // c", SyntaxMode::Rust),
            ("server { # c", SyntaxMode::Nginx),
            ("<VirtualHost # c", SyntaxMode::Apache),
            ("FROM rust # c", SyntaxMode::Dockerfile),
            ("[Unit] # c", SyntaxMode::Systemd),
            ("SELECT 1 -- c", SyntaxMode::Sql),
            ("const x: number = 1", SyntaxMode::TypeScript),
            ("<tag attr=\"v\">", SyntaxMode::Xml),
            ("def hello(): # c", SyntaxMode::Python),
            ("public class A // c", SyntaxMode::Java),
            ("public class A // c", SyntaxMode::Csharp),
            ("int main() // c", SyntaxMode::Cpp),
            ("int main() // c", SyntaxMode::C),
            ("func main() // c", SyntaxMode::Go),
            ("fun main() // c", SyntaxMode::Kotlin),
            ("func view() // c", SyntaxMode::Swift),
            ("def hello # c", SyntaxMode::Ruby),
            ("class App // c", SyntaxMode::Dart),
            ("def hello // c", SyntaxMode::Scala),
            ("x <- 1 # c", SyntaxMode::R),
            ("local x = 1 -- c", SyntaxMode::Lua),
            ("my $x = 1; # c", SyntaxMode::Perl),
            ("main = putStrLn x -- c", SyntaxMode::Haskell),
            ("def hello do # c", SyntaxMode::Elixir),
            ("(defn hello [] ; c", SyntaxMode::Clojure),
            ("fn main() // c", SyntaxMode::Zig),
            ("function f() # c", SyntaxMode::Julia),
            ("@interface App // c", SyntaxMode::Objc),
            ("build: # c", SyntaxMode::Makefile),
            ("project(foo) # c", SyntaxMode::Cmake),
            ("Get-ChildItem # c", SyntaxMode::Powershell),
            ("message Foo // c", SyntaxMode::Proto),
            ("type Query # c", SyntaxMode::Graphql),
            ("resource aws_x # c", SyntaxMode::Terraform),
            ("<template> # c", SyntaxMode::Vue),
            ("<script> // c", SyntaxMode::Svelte),
            ("mov eax, 1 ; c", SyntaxMode::Asm),
            ("\\section{Intro} % c", SyntaxMode::Tex),
            ("hello() -> % c", SyntaxMode::Erlang),
            ("contract Token // c", SyntaxMode::Solidity),
            ("-- comment", SyntaxMode::Ada),
            ("void setup() // c", SyntaxMode::Arduino),
            ("// comment", SyntaxMode::Asciidoc),
            ("// comment", SyntaxMode::Ats),
            ("# comment", SyntaxMode::Awk),
            ("REM hello", SyntaxMode::Bat),
            ("// comment", SyntaxMode::B),
            ("# comment", SyntaxMode::Caddyfile),
            ("Task(\"Build\"); // c", SyntaxMode::Cake),
            ("# comment", SyntaxMode::Coffeescript),
            ("# comment", SyntaxMode::Conky),
            ("# comment", SyntaxMode::Crontab),
            ("# comment", SyntaxMode::Crystal),
            ("// comment", SyntaxMode::Cuda),
            ("# comment", SyntaxMode::Cython),
            ("// comment", SyntaxMode::D),
            ("// comment", SyntaxMode::Dot),
            ("# comment", SyntaxMode::Ebuild),
            ("-- comment", SyntaxMode::Elm),
            ("<%# comment %>", SyntaxMode::Erb),
            ("# comment", SyntaxMode::Etcportage),
            ("# comment", SyntaxMode::Fish),
            ("\\ comment", SyntaxMode::Forth),
            ("! comment", SyntaxMode::Fortran),
            ("# comment", SyntaxMode::Freebsd),
            ("// comment", SyntaxMode::Fsharp),
            ("# comment", SyntaxMode::Gdscript),
            ("# Title", SyntaxMode::Gemini),
            ("# comment", SyntaxMode::Gitcommit),
            ("[core]", SyntaxMode::Gitconfig),
            ("pick abc1234 subject", SyntaxMode::Gitrebase),
            ("// comment", SyntaxMode::Gleam),
            ("// comment", SyntaxMode::Glsl),
            ("# comment", SyntaxMode::Gnuplot),
            ("// doc", SyntaxMode::Godoc),
            ("# comment", SyntaxMode::Golo),
            ("module example.com/foo // c", SyntaxMode::Gomod),
            (".TH FOO 1", SyntaxMode::Groff),
            ("// comment", SyntaxMode::Groovy),
            ("-# comment", SyntaxMode::Haml),
            ("// comment", SyntaxMode::Hare),
            ("U0 Main() // c", SyntaxMode::Hc),
            ("# comment", SyntaxMode::Inputrc),
            ("{# comment #}", SyntaxMode::Jinja2),
            ("// comment", SyntaxMode::Jsonnet),
            ("build: # c", SyntaxMode::Justfile),
            ("! comment", SyntaxMode::Keymap),
            ("%packages", SyntaxMode::Kickstart),
            ("# comment", SyntaxMode::Kvlang),
            ("2024-01-02 payee", SyntaxMode::Ledger),
            ("; comment", SyntaxMode::Lfe),
            ("% comment", SyntaxMode::Lilypond),
            ("; comment", SyntaxMode::Lisp),
            ("> quoted", SyntaxMode::Mail),
            (".TH FOO 1", SyntaxMode::Man),
            ("dnl comment", SyntaxMode::Mc),
            ("# comment", SyntaxMode::Meson),
            ("# comment", SyntaxMode::Micro),
            ("# comment", SyntaxMode::Mpd),
            ("<!-- comment -->", SyntaxMode::Msbuild),
            ("# comment", SyntaxMode::Nanorc),
            ("# comment", SyntaxMode::Nftables),
            ("# comment", SyntaxMode::Nim),
            ("# comment", SyntaxMode::Nix),
            ("# comment", SyntaxMode::Nu),
            ("(* comment *)", SyntaxMode::Ocaml),
            ("% comment", SyntaxMode::Octave),
            ("// comment", SyntaxMode::Odin),
            ("// comment", SyntaxMode::Pascal),
            ("+++ b/file", SyntaxMode::Patch),
            ("# comment", SyntaxMode::Pkgconfig),
            ("-- comment", SyntaxMode::Peg),
            ("# comment", SyntaxMode::Po),
            ("// comment", SyntaxMode::Pony),
            ("// comment", SyntaxMode::Pov),
            ("# comment", SyntaxMode::Privoxy),
            ("# comment", SyntaxMode::Prql),
            ("# comment", SyntaxMode::Puppet),
            ("# comment", SyntaxMode::Raku),
            ("label start: # c", SyntaxMode::Renpy),
            ("%description", SyntaxMode::Rpmspec),
            (".. comment", SyntaxMode::Rest),
            ("# comment", SyntaxMode::Sage),
            ("# comment", SyntaxMode::Salt),
            ("# comment", SyntaxMode::Sed),
            ("\" comment \"", SyntaxMode::Smalltalk),
            ("* comment", SyntaxMode::Stata),
            ("# comment", SyntaxMode::Tcl),
            ("{# comment #}", SyntaxMode::Twig),
            ("fn main() // c", SyntaxMode::V),
            ("// comment", SyntaxMode::Vala),
            ("// comment", SyntaxMode::Verilog),
            ("-- comment", SyntaxMode::Vhdl),
            ("\" comment", SyntaxMode::Vi),
            ("! comment", SyntaxMode::Xresources),
            ("[main]", SyntaxMode::Yum),
            ("// comment", SyntaxMode::Zscript),
            ("// comment", SyntaxMode::Scad),
        ];
        for (line, mode) in cases {
            let segs = crate::plugins::highlight_segments(line, mode);
            assert!(!segs.is_empty(), "no segments for {line:?} in {mode:?}");
        }
    }

    #[test]
    fn remote_version_parsing() {
        let toml = "[package]\nname = \"az\"\nversion = \"2.6.0\"\nedition = \"2021\"\n";
        assert_eq!(parse_remote_version(toml), Some("2.6.0".to_string()));
        assert_eq!(parse_remote_version("nothing here"), None);
        // A version outside [package] must not match.
        assert_eq!(parse_remote_version("[dependencies]\nfoo = \"1\"\n"), None);
        // Malformed entries are skipped, not fatal.
        assert_eq!(parse_remote_version("[package]\nname = \"az\"\n"), None);
    }

    #[test]
    fn palette_has_check_for_update() {
        let ed = Editor::new(vec!["az".into()]);
        let items = ed.command_items();
        assert!(items.iter().any(|i| i.action.as_deref() == Some("check-update")
            && i.label == "Check for update (Alt+U)"));
    }

    #[test]
    fn palette_has_autosave_and_indent() {
        let ed = Editor::new(vec!["az".into()]);
        let items = ed.command_items();
        assert!(items.iter().any(|i| i.action.as_deref() == Some("toggle-autosave")
            && i.label == "Enable autosave (Alt+A)"));
        assert!(items.iter().any(|i| i.action.as_deref() == Some("indent-tabs")));
        assert!(items.iter().any(|i| i.action.as_deref() == Some("indent-spaces")));
        let mut on = Editor::new(vec!["az".into()]);
        on.autosave = true;
        let items_on = on.command_items();
        assert!(items_on.iter().any(|i| i.action.as_deref() == Some("toggle-autosave")
            && i.label == "Disable autosave (Alt+A)"));
    }

    #[test]
    fn reindent_braces_with_tabs() {
        let lines = vec![
            "fn f() {".to_string(),
            "let x = 1;".to_string(),
            "if x {".to_string(),
            "y();".to_string(),
            "}".to_string(),
            "}".to_string(),
        ];
        assert_eq!(
            reindent_lines(&lines, "\t"),
            vec!["fn f() {", "\tlet x = 1;", "\tif x {", "\t\ty();", "\t}", "}"]
        );
    }

    #[test]
    fn reindent_spaces_strings_comments_and_blanks() {
        let lines = vec![
            "def f():".to_string(),
            "s = \"{\";".to_string(),
            "x = 1; // }".to_string(),
            "".to_string(),
            "   ".to_string(),
            "# comment {".to_string(),
            "return x".to_string(),
        ];
        assert_eq!(
            reindent_lines(&lines, "    "),
            vec![
                "def f():",
                "    s = \"{\";",
                "    x = 1; // }",
                "",
                "",
                "    # comment {",
                "    return x",
            ]
        );
    }

    #[test]
    fn reindent_never_negative_and_keeps_level() {
        let lines = vec!["}".to_string(), "x();".to_string()];
        assert_eq!(reindent_lines(&lines, "\t"), vec!["}", "x();"]);
    }

    #[test]
    fn palette_has_format_indent() {
        let ed = Editor::new(vec!["az".into()]);
        let items = ed.command_items();
        assert!(items.iter().any(|i| i.action.as_deref() == Some("format-indent")));
        assert!(items.iter().any(|i| i.action.as_deref() == Some("set-syntax-menu")));
    }

    #[test]
    fn palette_every_row_shows_its_shortcut() {
        // Each row is `Name (Key)` for actions, `Name (set <name>)` for the
        // language leaves (all reachable keyboard-only via Alt+L).
        let ed = Editor::new(vec!["az".into()]);
        for item in ed.command_items() {
            assert!(item.action.is_some(), "palette row without action: {}", item.label);
            assert!(
                item.label.ends_with(')') && item.label.contains('('),
                "palette row without shortcut: {}",
                item.label
            );
        }
    }

    #[test]
    fn shortcuts_dialog_lists_new_keys() {
        for want in [
            "Alt+S", "Alt+N", "Alt+M", "F2", "Alt+D", "Alt+U", "Alt+A",
            "Alt+T", "Alt+I", "Alt+F", "Alt+W", "Alt+L",
        ] {
            assert!(shortcut_defs().iter().any(|(l, _)| *l == want), "missing {want}");
        }
    }

    #[test]
    fn alt_letter_keys() {
        assert!(is_alt_key("\x1ba", b'a'));
        assert!(is_alt_key("\x1bA", b'a'));
        assert!(is_alt_key("\x1b[97;3u", b'a'));
        assert!(is_alt_key("\x1b[65;3u", b'a'));
        assert!(!is_alt_key("\x1bb", b'a'));
        assert!(!is_alt_key("a", b'a'));
        assert!(!is_alt_key("\x1b", b'a'));
        assert!(is_f2("\x1bOQ"));
        assert!(is_f2("\x1b[12~"));
        assert!(!is_f2("\x1bOR"));
    }

    #[test]
    fn cli_flags_parsing() {
        let args = vec!["az".to_string(), "--autosave=1".to_string(), "--indent=spaces".to_string(), "f.rs:10".to_string()];
        let (flags, pos) = parse_cli_args(&args);
        assert_eq!(flags.autosave, Some(true));
        assert_eq!(flags.spaces, Some(true));
        assert_eq!(pos, vec!["f.rs:10".to_string()]);
        let args = vec!["az".to_string(), "--no-autosave".to_string(), "--tabs".to_string(), "--wrap".to_string(), "--rtl".to_string()];
        let (flags, pos) = parse_cli_args(&args);
        assert_eq!(flags.autosave, Some(false));
        assert_eq!(flags.spaces, Some(false));
        assert_eq!(flags.wrap, Some(true));
        assert_eq!(flags.rtl, Some(true));
        assert!(pos.is_empty());
        // Unknown flags never become filenames; `--` quotes dashy paths.
        let args = vec!["az".to_string(), "--bogus".to_string(), "--".to_string(), "--weird".to_string()];
        let (flags, pos) = parse_cli_args(&args);
        assert!(!flags.any());
        assert_eq!(pos, vec!["--weird".to_string()]);
        // Flags ride along in Editor::new without touching the target.
        let ed = Editor::new(vec!["az".into(), "--as=1".into(), "--indent=tab".into()]);
        assert_eq!(ed.cli_flags.autosave, Some(true));
        assert_eq!(ed.cli_flags.spaces, Some(false));
    }

    #[test]
    fn restart_exe_prefers_live_binary() {
        // In the test harness the binary exists, so restart resolves to it
        // instead of falling back to PATH search.
        let exe = env::current_exe().unwrap();
        assert!(exe.exists());
        assert_eq!(Editor::restart_exe(), exe);
    }

    #[test]
    fn strip_deleted_suffix_recovers_reinstalled_path() {
        // After dpkg/rm+cp swaps the file, /proc/self/exe reads as deleted;
        // stripping recovers the path the installer just wrote.
        assert_eq!(
            Editor::strip_deleted_suffix(Path::new("/usr/bin/az (deleted)")),
            PathBuf::from("/usr/bin/az")
        );
        assert_eq!(
            Editor::strip_deleted_suffix(Path::new("/usr/bin/az")),
            PathBuf::from("/usr/bin/az")
        );
    }

    #[test]
    fn indent_unit_tabs_vs_spaces() {
        assert_eq!(indent_unit(false), "\t");
        assert_eq!(indent_unit(true), "    ");
    }

    #[test]
    fn indent_for_newline_respects_unit() {
        // New indent level after `{` uses the configured unit.
        assert_eq!(indent_for_newline("fn f() {", "", "    "), "    ");
        assert_eq!(indent_for_newline("fn f() {", "", "\t"), "\t");
        // Existing leading whitespace copies verbatim (all languages alike).
        assert_eq!(indent_for_newline("    x = 1", "", "    "), "    ");
        assert_eq!(indent_for_newline("\t\tx = 1", "", "\t"), "\t\t");
        // A closing bracket on the new line pops one level.
        assert_eq!(indent_for_newline("    {", "}", "    "), "    ");
        assert_eq!(indent_for_newline("\t{", "}", "\t"), "\t");
        assert_eq!(indent_for_newline("        }", "}", "    "), "    ");
    }

    #[test]
    fn settings_text_roundtrip() {
        assert_eq!(parse_settings_text("autosave=1\nindent=spaces\n"), (true, true));
        assert_eq!(parse_settings_text("autosave=0\nindent=tabs\n"), (false, false));
        assert_eq!(parse_settings_text(""), (false, false));
        assert_eq!(parse_settings_text("junk\n"), (false, false));
        assert_eq!(format_settings_text(true, true), "autosave=1\nindent=spaces\n");
        assert_eq!(format_settings_text(false, false), "autosave=0\nindent=tabs\n");
        let (a, s) = parse_settings_text(&format_settings_text(true, false));
        assert_eq!((a, s), (true, false));
    }

    #[test]
    fn updater_runs_checked_repo_installer() {
        // The button must install from the same repo the version was
        // checked against — never a different remote.
        assert!(UPDATE_INSTALL_CMD.contains("raw.githubusercontent.com/arazgholami/az"));
        assert!(UPDATE_CHECK_URL.starts_with("https://raw.githubusercontent.com/arazgholami/az/"));
        assert!(UPDATE_INSTALL_CMD.starts_with("curl -fsSL "));
    }

    #[test]
    fn newer_version_comparison() {        assert!(is_newer_version("2.6.0", "2.5.0"));
        assert!(is_newer_version("2.6", "2.5.0"));
        assert!(is_newer_version("3.0.0", "2.9.9"));
        assert!(is_newer_version("2.5.1", "2.5.0"));
        assert!(!is_newer_version("2.5.0", "2.5.0"));
        assert!(!is_newer_version("2.4.9", "2.5.0"));
        assert!(!is_newer_version("2.5.0", "2.6.0"));
        assert!(!is_newer_version("2.5.0", "2.5"));
    }

    #[test]
    fn picker_bold_ranges_substring() {
        assert_eq!(match_bold_ranges("main.rs", "main"), vec![(0, 4)]);
        assert_eq!(match_bold_ranges("Save as", "save"), vec![(0, 4)]);
        assert!(match_bold_ranges("main.rs", "").is_empty());
    }

    #[test]
    fn picker_bold_ranges_fuzzy() {
        // Subsequence fallback bolds each char in order.
        let ranges = match_bold_ranges("command palette", "cp");
        assert_eq!(ranges.len(), 2);
        // No match at all -> empty.
        assert!(match_bold_ranges("abc", "xyz").is_empty());
    }

    #[test]
    fn picker_bold_ansi_wraps() {
        let out = apply_bold_ansi("main.rs", &[(0, 4)]);
        assert_eq!(out, "\x1b[1mmain\x1b[22m.rs");
        assert_eq!(apply_bold_ansi("abc", &[]), "abc");
    }

    #[test]
    fn sgr_mouse_click_and_scroll() {
        let click = parse_sgr_mouse("\x1b[<0;30;10M").unwrap();
        assert_eq!(click.button, 0);
        assert_eq!((click.x, click.y), (30, 10));
        assert!(!click.is_release);
        assert!(!click.is_scroll());

        let release = parse_sgr_mouse("\x1b[<0;30;10m").unwrap();
        assert!(release.is_release);

        let up = parse_sgr_mouse("\x1b[<64;10;5M").unwrap();
        assert!(up.is_scroll());
        assert!(up.scroll_up());

        let down = parse_sgr_mouse("\x1b[<65;10;5M").unwrap();
        assert!(down.is_scroll());
        assert!(!down.scroll_up());

        assert!(parse_sgr_mouse("\x1b[A").is_none());
        assert!(parse_sgr_mouse("\x1b[<0;0;0M").is_none());
    }

    #[test]
    fn legacy_mouse_parsing() {
        // ESC [ M Cb Cx Cy, all +32: ' '(0), '>'(30), '*'(10).
        let click = parse_legacy_mouse("\x1b[M >*").unwrap();
        assert_eq!(click.button, 0);
        assert_eq!((click.x, click.y), (30, 10));
        assert!(!click.is_release);
        assert!(!click.is_scroll());
        // Release is Cb==3 ('#'), wheel up/down are 64/65 ('`'/'a').
        assert!(parse_legacy_mouse("\x1b[M#**").unwrap().is_release);
        let up = parse_legacy_mouse("\x1b[M`*+").unwrap();
        assert!(up.is_scroll() && up.scroll_up());
        let down = parse_legacy_mouse("\x1b[Ma*+").unwrap();
        assert!(down.is_scroll() && !down.scroll_up());
        assert_eq!(parse_legacy_mouse("\x1b[<0;30;10M"), None);
        assert_eq!(parse_legacy_mouse("\x1b[Mab"), None);
        assert_eq!(parse_legacy_mouse("hello"), None);
    }

    #[test]
    fn word_range_at_selects_words() {
        assert_eq!(word_range_at("hello world", 0), Some((0, 5)));
        assert_eq!(word_range_at("hello world", 4), Some((0, 5)));
        assert_eq!(word_range_at("hello world", 6), Some((6, 11)));
        assert_eq!(word_range_at("hello world", 5), None);
        assert_eq!(word_range_at("a  b", 2), None);
        // Caret just past a word still counts as inside it.
        assert_eq!(word_range_at("hello world", 11), Some((6, 11)));
        assert_eq!(word_range_at("foo_bar", 3), Some((0, 7)));
        assert_eq!(word_range_at("a+b", 1), None);
        assert_eq!(word_range_at("a+b", 2), Some((2, 3)));
        assert_eq!(word_range_at("", 0), None);
        assert_eq!(word_range_at("héllo", 1), Some((0, 6)));
    }

    #[test]
    fn editor_click_col_maps_visual_to_bytes() {        // "a\tb": `a` is 1 cell, tab is 4 cells.
        assert_eq!(editor_click_col("a\tb", 0, 0), 0);
        assert_eq!(editor_click_col("a\tb", 0, 1), 1);
        // Inside the tab (visual 1..5) stays at tab start.
        assert_eq!(editor_click_col("a\tb", 0, 2), 1);
        assert_eq!(editor_click_col("a\tb", 0, 5), 2);
        // Past EOL clamps to line length.
        assert_eq!(editor_click_col("a\tb", 0, 100), 3);
        // Multi-byte: é is 2 bytes, 1 cell; wide char is 2 cells.
        assert_eq!(editor_click_col("héllo", 0, 2), 3);
        assert_eq!(editor_click_col("あx", 0, 1), 0);
        assert_eq!(editor_click_col("あx", 0, 2), 3);
        // Topbar: prefix occupies cols 1..=prefix_w, tabs follow back to back.
        assert_eq!(tab_hit_index(10, &[5, 7], 10), None);
        assert_eq!(tab_hit_index(10, &[5, 7], 11), Some(0));
        assert_eq!(tab_hit_index(10, &[5, 7], 15), Some(0));
        assert_eq!(tab_hit_index(10, &[5, 7], 16), Some(1));
        assert_eq!(tab_hit_index(10, &[5, 7], 22), Some(1));
        assert_eq!(tab_hit_index(10, &[5, 7], 23), None);
        assert_eq!(tab_hit_index(10, &[], 11), None);
    }

    #[test]
    fn mouse_burst_splits_into_events() {
        // Fast scrolling glues several SGR reports into one stdin read.
        let evs = parse_mouse_events("\x1b[<65;60;10M\x1b[<65;60;10M\x1b[<64;60;10M");
        assert_eq!(evs.len(), 3);
        assert!(evs[0].is_scroll() && !evs[0].scroll_up());
        assert_eq!((evs[1].x, evs[1].y), (60, 10));
        assert!(evs[2].scroll_up());
        // Single reports still yield exactly one event.
        assert_eq!(parse_mouse_events("\x1b[<0;30;10M").len(), 1);
        // Trailing partial report is ignored, complete ones are kept.
        assert_eq!(parse_mouse_events("\x1b[<65;60;10M\x1b[<65;").len(), 1);
        // Legacy bursts split into 6-byte reports too.
        assert_eq!(parse_mouse_events("\x1b[Ma*+\x1b[M`*+").len(), 2);
        // Non-mouse input yields nothing (and never loops forever).
        assert!(parse_mouse_events("hello").is_empty());
    }

    #[test]
    fn wheel_events_scroll_editor_and_tree() {
        let dir = std::env::temp_dir().join("az-wheel-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..10 {
            std::fs::write(dir.join(format!("f{i}.txt")), "x\n").unwrap();
        }
        let big = dir.join("big.txt");
        std::fs::write(&big, (0..100).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n")).unwrap();
        let mut ed = Editor::new(vec!["az".to_string(), big.to_str().unwrap().to_string()]);
        ed.rows = 24;
        ed.cols = 80;
        ed.content_height = 19;
        ed.refresh_tree();
        ed.selection_anchor = Some(Pos { line: 0, col: 0 });
        // One wheel notch pans the viewport. The caret and the selection stay.
        ed.handle_key("\x1b[<65;60;10M".to_string());
        assert_eq!(ed.tab().cursor.line, 0);
        assert_eq!(ed.tab().row_offset, 1);
        assert!(ed.selection_anchor.is_some());
        // A burst still applies every event (previously the whole burst was dropped).
        ed.handle_key("\x1b[<65;60;10M\x1b[<65;60;10M\x1b[<65;60;10M".to_string());
        assert_eq!(ed.tab().cursor.line, 0);
        assert_eq!(ed.tab().row_offset, 4);
        // Wheel-up scrolls back one line.
        ed.handle_key("\x1b[<64;60;10M".to_string());
        assert_eq!(ed.tab().row_offset, 3);
        assert_eq!(ed.tab().cursor.line, 0);
        // Wheel over the sidebar moves the tree selection by one row.
        ed.tree_index = 0;
        ed.handle_key("\x1b[<65;5;10M".to_string());
        assert_eq!(ed.tree_index, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clipboard_pipe_closes_stdin_before_wait() {
        // `cat` only exits after stdin EOF: proves stdin is closed before
        // wait() instead of deadlocking (wl-copy/xclip/xsel/pbcopy read
        // stdin to end the same way).
        assert!(pipe_to_clipboard_tool("cat", &[], "hello"));
        assert!(!pipe_to_clipboard_tool("az-definitely-missing-tool", &[], "hello"));
    }

    #[test]
    fn bracketed_paste_keeps_body_and_trailing_input() {
        let buf = b"\x1b[200~line1\nline2\x1b[201~\x1b[A";
        let (body, rest) = take_bracketed_paste(buf).unwrap();
        assert_eq!(body, b"line1\nline2");
        assert_eq!(rest, b"\x1b[A");
        assert!(take_bracketed_paste(b"\x1b[200~partial").is_none());
        assert!(take_bracketed_paste(b"\x1b[A").is_none());
    }

    #[test]
    fn fast_paste_burst_stops_at_escape() {
        let pending: VecDeque<u8> = b"hello\nworld\x1b[A".iter().copied().collect();
        assert!(pending_is_paste_burst(&pending));
        let mut raw = Vec::new();
        let mut rest = pending;
        while rest.front().copied().is_some_and(is_fast_paste_byte) {
            raw.push(rest.pop_front().unwrap());
        }
        assert_eq!(raw, b"hello\nworld");
        assert_eq!(rest.into_iter().collect::<Vec<_>>(), b"\x1b[A");
    }

    #[test]
    fn bulk_paste_is_one_undo_step() {
        let dir = std::env::temp_dir().join("az-paste-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.txt");
        std::fs::write(&file, "").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().to_string()]);
        ed.handle_key("\0AZPASTE:line1\nline2\nline3".into());
        assert_eq!(ed.tab().lines, vec!["line1", "line2", "line3"]);
        assert_eq!(ed.tab().undo.len(), 1);
        ed.undo();
        assert_eq!(ed.tab().lines, vec![""]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sudo_failure_hides_password_prompt() {
        assert_eq!(sudo_failure_message(b"[sudo] password for araz: \n"), "wrong password");
        assert_eq!(sudo_failure_message(b"sorry, try again\n"), "sorry, try again");
    }

    #[test]
    fn readonly_file_is_permission_denied() {
        let path = std::env::temp_dir().join(format!("az-perm-{}", std::process::id()));
        std::fs::write(&path, b"x").unwrap();
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&path, perms).unwrap();
        let err = std::fs::write(&path, b"y").unwrap_err();
        let _ = std::fs::set_permissions(&path, {
            let mut p = std::fs::metadata(&path).unwrap().permissions();
            p.set_readonly(false);
            p
        });
        let _ = std::fs::remove_file(&path);
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn shell_rc_and_shebang_use_bash() {
        use std::path::{Path, PathBuf};
        assert_eq!(SyntaxMode::from_path(Some(Path::new("/home/x/.bashrc"))), SyntaxMode::Bash);
        assert_eq!(SyntaxMode::from_path(Some(Path::new(".bash_profile"))), SyntaxMode::Bash);
        assert_eq!(SyntaxMode::from_path(Some(Path::new(".zshrc"))), SyntaxMode::Bash);
        assert_eq!(SyntaxMode::from_path(Some(Path::new("profile"))), SyntaxMode::Bash);
        assert_eq!(plugins::tree_color(Path::new(".bashrc"), false), RED);
        assert_eq!(plugins::syntax_from_shebang("#!/bin/bash"), Some(SyntaxMode::Bash));
        assert_eq!(plugins::syntax_from_shebang("#!/usr/bin/env sh"), Some(SyntaxMode::Bash));
        assert_eq!(plugins::syntax_from_shebang("#!/usr/bin/python3"), None);
        let mut tab = Tab::empty();
        tab.lines = vec!["#!/usr/bin/env bash".to_string()];
        assert_eq!(tab.syntax(), SyntaxMode::Bash);
        tab.path = Some(PathBuf::from("app.py"));
        tab.lines = vec!["#!/bin/bash".to_string()];
        assert_eq!(tab.syntax(), SyntaxMode::Python);
        tab.syntax_mode = Some(SyntaxMode::Python);
        tab.path = Some(PathBuf::from(".bashrc"));
        assert_eq!(tab.syntax(), SyntaxMode::Python);
    }

    #[test]
    fn typed_enter_is_not_a_paste() {
        let short: VecDeque<u8> = b"x\n".iter().copied().collect();
        assert!(!pending_is_paste_burst(&short));
        let enough: VecDeque<u8> = b"abcdefg\n".iter().copied().collect();
        assert!(pending_is_paste_burst(&enough));
    }

    #[test]
    fn tab_window_keeps_current_visible() {
        assert_eq!(window_indexes(5, 2, 9).collect::<Vec<_>>(), vec![0, 1, 2, 3, 4]);
        assert_eq!(window_indexes(12, 0, 9).collect::<Vec<_>>(), (0..9).collect::<Vec<_>>());
        assert_eq!(window_indexes(12, 11, 9).collect::<Vec<_>>(), (3..12).collect::<Vec<_>>());
        let mid = window_indexes(12, 6, 9).collect::<Vec<_>>();
        assert_eq!(mid.len(), 9);
        assert!(mid.contains(&6));
    }

    #[test]
    fn visual_scroll_keeps_tab_on_screen() {
        let line = "\t\t\tx";
        assert_eq!(visual_at_byte(line, 3), 12);
        assert_eq!(fit_visual_offset(line, 3, 10), 4);
        let start = fit_visual_offset(line, 3, 10);
        assert!(visual_at_byte(line, 3) >= start);
        assert!(visual_at_byte(line, 3) < start + 10);
        assert_eq!(line_as_clipboard(&["a".into(), "b".into()], 0), "a\n");
        assert_eq!(line_as_clipboard(&["a".into(), "b".into()], 1), "b");
    }

    #[test]
    fn vertical_scrollbar_only_when_pane_overflows() {
        let dir = std::env::temp_dir().join(format!("az-vscroll-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("v.txt");
        std::fs::write(&file, "one\ntwo\n").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.rows = 24;
        ed.cols = 80;
        ed.content_height = 19;
        ed.tree_width = 28;
        ed.sidebar_hidden = false;
        ed.needs_tree_refresh = false;
        ed.tree_rows = (0..5)
            .map(|i| TreeRow {
                path: dir.join(format!("f{i}")),
                is_dir: false,
                depth: 1,
                name: format!("f{i}"),
            })
            .collect();
        ed.refresh_hscroll();
        assert!(!ed.show_editor_vscroll, "short buffer");
        assert!(!ed.show_tree_vscroll, "short tree");
        assert!(!ed.render_content().contains('┃'));

        let view = ed.editor_view_rows();
        ed.tab_mut().lines = vec!["fit".into(); view];
        ed.refresh_hscroll();
        assert!(!ed.show_editor_vscroll, "exact fit");

        ed.tab_mut().lines = (0..80).map(|i| format!("line {i}")).collect();
        ed.tab_mut().cursor = Pos { line: 0, col: 0 };
        ed.tab_mut().row_offset = 0;
        ed.tree_rows = (0..60)
            .map(|i| TreeRow {
                path: dir.join(format!("f{i}")),
                is_dir: false,
                depth: 1,
                name: format!("f{i}"),
            })
            .collect();
        ed.tree_index = 0;
        ed.tree_scroll = 0;
        ed.follow_cursor = true;
        ed.follow_tree = true;
        ed.refresh_hscroll();
        assert!(ed.show_editor_vscroll);
        assert!(ed.show_tree_vscroll);
        let painted = ed.render_content();
        assert!(painted.contains('┃'));
        assert!(painted.contains('│'));

        let y = 3 + ed.vscroll_track();
        ed.handle_key(format!("\x1b[<0;{};{y}M", ed.cols));
        assert_eq!(ed.tab().cursor.line, 0);
        assert!(ed.tab().row_offset > 0);
        assert!(!ed.follow_cursor);
        let jumped = ed.tab().row_offset;
        ed.ensure_editor_visible();
        assert_eq!(ed.tab().row_offset, jumped);

        ed.handle_key(format!("\x1b[<32;{};4M", ed.cols));
        assert!(ed.tab().row_offset < jumped);
        assert_eq!(ed.tab().cursor.line, 0);
        ed.handle_key(format!("\x1b[<0;{};4m", ed.cols));
        assert!(ed.vscroll_drag.is_none());

        ed.handle_key(format!("\x1b[<0;{};{y}M", ed.tree_width));
        assert_eq!(ed.tree_index, 0);
        assert!(ed.tree_scroll > 0);
        assert!(!ed.follow_tree);
        let tree_at = ed.tree_scroll;
        ed.ensure_tree_visible();
        assert_eq!(ed.tree_scroll, tree_at);

        ed.handle_key(format!("\x1b[<2;{};{y}M", ed.tree_width));
        assert_eq!(ed.tree_index, 0);
        assert_eq!(ed.tree_scroll, tree_at);

        ed.sidebar_hidden = true;
        ed.refresh_hscroll();
        assert!(!ed.show_tree_vscroll);
        assert!(ed.show_editor_vscroll);

        ed.tab_mut().lines = vec!["only".into()];
        ed.tab_mut().row_offset = 5;
        ed.refresh_hscroll();
        ed.ensure_editor_visible();
        assert!(!ed.show_editor_vscroll);
        assert_eq!(ed.tab().row_offset, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn titlebar_hit_matches_label() {
        let mode = "editor";
        let prefix = format!(" az   {mode} ");
        assert_eq!(prefix.len(), 7 + mode.len());
        let x = 4 + 1 + mode.len() + 2 + 1;
        assert_eq!(x, prefix.len() + 1);
        let label = " Open ";
        assert_eq!((x + 1)..=(x + label.len()), (prefix.len() + 2)..=(prefix.len() + 1 + label.len()));
    }

    #[test]
    fn titlebar_quit_button_sits_left_of_clock() {
        let dir = std::env::temp_dir().join(format!("az-quitbtn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("q.txt");
        std::fs::write(&file, "x").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.cols = 80;
        ed.rows = 24;
        let regions = ed.titlebar_button_regions();
        let quit = regions.iter().find(|(_, a, _, _)| *a == "quit").expect("quit region");
        assert_eq!(quit.0, QUIT_LABEL);
        let clock_w = visual_width(&format!(" {} ", ed.clock_text()));
        assert_eq!(quit.2, 80 - (clock_w + visual_width(QUIT_LABEL)) + 1);
        assert_eq!(quit.3, 80 - clock_w);
        assert_eq!(ed.titlebar_button_action(quit.2), Some("quit"));
        assert_eq!(ed.titlebar_button_action(80), None);
        let bar = ed.render_titlebar();
        assert!(bar.contains(QUIT_LABEL));
        assert!(bar.contains("48;2;247;118;142"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn welcome_logo_matches_logo_file() {
        let rows = welcome_logo_rows(include_str!("../logo.txt"));
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|(_, w)| *w == 9));
        let joined: String = rows.iter().map(|(s, _)| s.as_str()).collect();
        assert!(joined.contains('█'));
        assert!(joined.contains('▀'));
        // #578bfb dark ink, #7aa2f7 light ink and the solid fills.
        assert!(joined.contains("38;2;87;139;251"));
        assert!(joined.contains("38;2;122;162;247"));
        assert!(joined.contains("48;2;122;162;247"));
        assert!(!joined.contains(";47m"));
        assert!(logo_sgr_is_dark(90));
        assert!(!logo_sgr_is_dark(97));
    }

    #[test]
    fn welcome_enter_does_not_toggle_tree() {
        let dir = std::env::temp_dir().join(format!("az-welcome-enter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let mut ed = Editor::new(vec!["az".into(), dir.to_str().unwrap().into()]);
        assert!(matches!(ed.focus, Focus::Tree));
        assert!(ed.expanded.contains(&ed.root));
        // The dismissing Enter belongs to the dialog: the folder stays open.
        ed.dismiss_welcome_key("\r".to_string());
        assert!(ed.expanded.contains(&ed.root));
        // Without the guard, the same keypress collapses it (the bug).
        ed.handle_key("\r".to_string());
        assert!(!ed.expanded.contains(&ed.root));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn welcome_dialog_shows_tagline_and_version() {
        let dir = std::env::temp_dir().join(format!("az-welcome-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("w.txt");
        std::fs::write(&file, "x").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.cols = 120;
        ed.rows = 40;
        let welcome = ed.welcome_dialog();
        assert!(welcome.contains("The TUI text editor you've always wanted"));
        assert!(welcome.contains("Batteries included."));
        assert!(welcome.contains("A perfect alternative to Vim and Nano"));
        assert!(welcome.contains("With more than 150 language/syntax support."));
        assert!(welcome.contains(&format!("Version: {}", env!("CARGO_PKG_VERSION"))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn welcome_dialog_is_centered_in_the_viewport() {
        let dir = std::env::temp_dir().join(format!("az-welcome-pos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("w.txt");
        std::fs::write(&file, "x").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.cols = 120;
        ed.rows = 40;
        let welcome = ed.welcome_dialog();
        let (col, row) = centered_box(120, 40, 101, 22);
        assert_eq!((col, row), (10, 10));
        assert!(welcome.contains(&format!("\x1b[{row};{col}H")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn welcome_and_search_dialogs_share_chrome() {
        let dir = std::env::temp_dir().join(format!("az-dialogs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("d.txt");
        std::fs::write(&file, "foo\n").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.cols = 80;
        ed.rows = 24;
        let welcome = ed.welcome_dialog();
        assert!(welcome.contains(" Welcome "));
        assert!(welcome.contains('█'));
        assert!(welcome.contains("╔"));
        assert!(welcome.contains("╠"));
        let (search, geom) = ed.search_replace_text(".", "foo", "bar", 1, &[1, 3, 3], &{
            let mut job = ReplaceCount::idle();
            job.done = true;
            job.count = 1;
            job
        });
        assert!(search.contains(" Replace in Folder "));
        assert!(search.contains("Preview"));
        assert!(search.contains("╠"));
        assert!(search.contains(" 1 match"));
        assert_eq!(geom.height, 9);
        assert!(geom.row + geom.height - 1 < ed.rows);
        let menu = ed.context_menu_string(" Edit ", &["Cut".into(), "Copy".into()], 0, 0, 10, 6, 20, 6);
        assert!(menu.contains(" Edit "));
        assert!(menu.contains(BIDI_FSI));
        assert!(!menu.contains(BIDI_LRI));
        assert!(menu.contains("╠"));
        assert!(menu.contains(" 1 Cut"));
        ed.find_highlights = find_ranges(&ed.tab().lines, "foo", true).0;
        let (find, buttons) = ed.find_bar_text("foo", 3, 0, false, Some(0), false);
        assert!(find.contains(" Find "));
        assert!(find.contains(" Next "));
        assert!(find.contains(" Close "));
        assert!(find.contains(" 1 of 1"));
        assert!(find.contains("Case sensitive"));
        assert!(!find.contains("Replace"));
        assert!(!find.contains("Path"));
        assert_eq!(buttons[2].1, ed.cols);
        assert!(find.contains("\x1b[23;1H"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn picker_click_outside_cancels() {
        let dir = std::env::temp_dir().join(format!("az-picker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.txt");
        std::fs::write(&file, "x").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.rows = 24;
        ed.cols = 80;
        assert!(matches!(ed.picker_mouse("\x1b[<0;1;1M", 0, 3), PickerMouse::Cancel));
        let frame = picker_frame(80, 24);
        let key = format!("\x1b[<0;{};{}M", frame.start_col + 2, frame.start_row + 4);
        assert!(matches!(ed.picker_mouse(&key, 0, 3), PickerMouse::Activate(0)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_tab_shortcut_opens_untitled() {
        let dir = std::env::temp_dir().join(format!("az-newtab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("n.txt");
        std::fs::write(&file, "keep").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.handle_key("\x0e".into());
        assert_eq!(ed.tabs.len(), 2);
        assert!(ed.tab().path.is_none());
        assert_eq!(ed.tab().lines, vec!["".to_string()]);
        assert_eq!(ed.message, "New file. Ctrl+S to choose a filename");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrap_and_undo_restores_text() {
        let dir = std::env::temp_dir().join(format!("az-wrap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("w.txt");
        std::fs::write(&file, "hello").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.handle_key("\x01".into());
        ed.handle_key("(".into());
        assert_eq!(ed.tab().lines, vec!["(hello)".to_string()]);
        ed.undo();
        assert_eq!(ed.tab().lines, vec!["hello".to_string()]);
        ed.handle_key("\x01".into());
        ed.handle_key("\"".into());
        assert_eq!(ed.tab().lines, vec!["\"hello\"".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_then_undo_clears_dirty_when_text_matches() {
        let dir = std::env::temp_dir().join(format!("az-dirty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("u.txt");
        std::fs::write(&file, "hello").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.handle_key("!".into());
        assert!(ed.tab().modified);
        ed.undo();
        assert_eq!(ed.tab().lines, vec!["hello".to_string()]);
        assert!(!ed.tab().modified);
        assert!(ed.tab().revision > ed.tab().saved_revision);
        ed.handle_key("!".into());
        ed.handle_key("\x13".into());
        assert!(!ed.tab().modified);
        ed.handle_key("?".into());
        assert!(ed.tab().modified);
        ed.undo();
        assert_eq!(ed.tab().lines, vec!["!hello".to_string()]);
        assert!(!ed.tab().modified);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crlf_file_roundtrips() {
        let dir = std::env::temp_dir().join(format!("az-crlf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("c.txt");
        std::fs::write(&file, b"a\r\nb\r\n").unwrap();
        let tab = Tab::from_path(file).unwrap();
        assert!(tab.crlf);
        assert_eq!(tab.lines, vec!["a".to_string(), "b".to_string(), "".to_string()]);
        assert_eq!(tab.text(), "a\r\nb\r\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn alt_wrap_and_rtl_bindings() {
        assert!(is_alt_z("\x1bz"));
        assert!(is_alt_z("\x1bZ"));
        assert!(is_alt_z("\x1b[122;3u"));
        assert!(is_alt_z("\x1b[90;3u"));
        assert!(!is_alt_z("\x1br"));
        assert!(is_alt_r("\x1br"));
        assert!(is_alt_r("\x1bR"));
        assert!(is_alt_r("\x1b[114;3u"));
        assert!(is_alt_r("\x1b[82;3u"));
        assert!(!is_alt_r("\x1bz"));
    }

    #[test]
    fn wrap_segments_split_by_visual_width() {
        assert_eq!(wrap_segments("", 10), vec![(0, 0)]);
        assert_eq!(wrap_segments("abc", 10), vec![(0, 3)]);
        assert_eq!(wrap_segments("abcdef", 4), vec![(0, 4), (4, 6)]);
        // Tab is 4 cells: "a\tb" is 1+4+1 = 6 cells.
        let segs = wrap_segments("a\tb", 5);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].1, 2);
        assert_eq!(wrap_segment_index(&segs, 0), 0);
        assert_eq!(wrap_segment_index(&segs, 2), 1);
        assert_eq!(wrapped_row_count(&["abcdef".to_string(), "xy".to_string()], 4), 3);
    }

    #[test]
    fn wrap_toggle_renders_multiple_rows_and_hides_hscroll() {
        fn strip_ansi(s: &str) -> String {
            let mut o = String::new();
            let b = s.as_bytes();
            let mut i = 0usize;
            while i < b.len() {
                if b[i] == 0x1b {
                    i += 1;
                    while i < b.len() && b[i] != b'm' { i += 1; }
                    i += 1;
                } else {
                    o.push(b[i] as char);
                    i += 1;
                }
            }
            o
        }
        let dir = std::env::temp_dir().join(format!("az-wrap-render-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("w.txt");
        std::fs::write(&file, "abcdef\ngh\n").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.cols = 60;
        ed.rows = 24;
        ed.content_height = 19;
        ed.tree_width = 28;
        ed.sidebar_hidden = true;
        ed.refresh_hscroll();
        ed.ensure_editor_visible();
        // Narrow the editor so "abcdef" must fold.
        ed.cols = ed.editor_start_col() + ed.line_number_gutter_width() + 4 - 1;
        ed.refresh_hscroll();
        assert!(ed.show_hscroll, "long line should need hscroll when wrap is off");
        ed.toggle_word_wrap();
        assert!(ed.word_wrap);
        assert_eq!(ed.tab().col_offset, 0);
        ed.refresh_hscroll();
        assert!(!ed.show_hscroll, "wrap must hide the horizontal bar");
        let painted = strip_ansi(&ed.render_content());
        // "abcdef" at width 4 folds into "abcd" + "ef", plus "gh": 3 rows.
        assert_eq!(wrapped_row_count(&ed.tab().lines, ed.editor_text_width()), 4);
        assert!(painted.contains("abcd"), "first fold missing: {painted:?}");
        assert!(painted.contains("ef"), "second fold missing");
        // Cursor on the second segment maps to the second screen row.
        ed.tab_mut().cursor = Pos { line: 0, col: 5 };
        ed.follow_cursor = true;
        ed.ensure_editor_visible();
        let (row, _) = ed.cursor_screen_position().expect("cursor visible");
        assert_eq!(row, 5);
        // Clicking the second wrapped row lands past the fold.
        let text_first = ed.editor_start_col() + ed.line_number_gutter_width();
        let pos = ed.click_to_pos(text_first + 1, 5).expect("click maps");
        assert_eq!(pos.line, 0);
        assert!(pos.col >= 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rtl_renders_right_aligned_with_mirrored_cursor() {
        fn strip_ansi(s: &str) -> String {
            let mut o = String::new();
            let b = s.as_bytes();
            let mut i = 0usize;
            while i < b.len() {
                if b[i] == 0x1b {
                    i += 1;
                    while i < b.len() && b[i] != b'm' { i += 1; }
                    i += 1;
                } else {
                    // Keep zero-width isolates out of the plain comparison.
                    let ch = s[i..].chars().next().unwrap();
                    if ch != '\u{2067}' && ch != '\u{2066}' && ch != '\u{2068}' && ch != '\u{2069}' && ch != '\u{200e}' {
                        o.push(ch);
                    }
                    i += ch.len_utf8();
                }
            }
            o
        }
        let dir = std::env::temp_dir().join(format!("az-rtl-render-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("r.txt");
        std::fs::write(&file, "abc\n").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.cols = 80;
        ed.rows = 24;
        ed.content_height = 19;
        ed.sidebar_hidden = true;
        ed.refresh_hscroll();
        ed.toggle_rtl();
        assert!(ed.rtl);
        let width = ed.editor_text_width();
        let rendered = ed.render_editor_line("abc", 0, SyntaxMode::Plain, width);
        assert!(rendered.contains(BIDI_RLI), "rtl must use RLI isolate");
        assert!(!rendered.contains(BIDI_FSI));
        // Right-aligned: padding comes before the text.
        let stripped = strip_ansi(&rendered);
        assert!(stripped.ends_with("abc"), "rtl text should sit on the right: {stripped:?}");
        assert!(stripped.len() >= width);
        // Mirrored caret: start-of-line sits on the right, end on the left.
        ed.tab_mut().cursor = Pos { line: 0, col: 0 };
        ed.follow_cursor = true;
        ed.ensure_editor_visible();
        let text_first = ed.editor_start_col() + ed.line_number_gutter_width();
        let (_, right) = ed.cursor_screen_position().expect("cursor");
        assert_eq!(right, text_first + width - 1);
        ed.tab_mut().cursor = Pos { line: 0, col: 3 };
        let (_, left) = ed.cursor_screen_position().expect("cursor");
        assert!(left < right);
        // Mirrored click: rightmost cell maps to the start of the line.
        let pos = ed.click_to_pos(text_first + width - 1, 4).expect("click");
        assert_eq!(pos.col, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn overlay_rows_are_bidi_isolated() {
        // Dialog/menu rows are painted over editor text. Without an isolate,
        // row-level bidi merges the LTR chrome with surrounding RTL runs and
        // the box comes out garbled (split borders, interleaved words).
        let dir = std::env::temp_dir().join(format!("az-overlay-bidi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("o.txt");
        std::fs::write(&file, "x\n").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.cols = 80;
        ed.rows = 24;
        let menu = ed.context_menu_string(" Edit ", &["Cut".into(), "Copy".into()], 0, 0, 10, 6, 20, 6);
        assert!(menu.contains(BIDI_FSI), "menu rows must open a first-strong isolate");
        assert!(!menu.contains(BIDI_LRI), "Konsole must not receive explicit LRI markers here");
        assert!(menu.contains(BIDI_PDI), "menu rows must close the isolate");
        let cut = menu.find("1 Cut").expect("item");
        assert!(menu[..cut].rfind(BIDI_FSI).is_some());
        assert!(menu[cut..].find(BIDI_PDI).is_some());
        let welcome = ed.welcome_dialog();
        assert!(welcome.contains(BIDI_LRI) && welcome.contains(BIDI_PDI));
        let items = vec![PickerItem { label: "main.rs".into(), detail: "file".into(), path: None, line: None, action: None }];
        let picker = ed.simple_picker_string(" Quick Open ", "", "type", &items, 0, "No match", "");
        assert!(picker.contains(BIDI_LRI) && picker.contains(BIDI_PDI));
        let (search, _) = ed.search_replace_text(".", "foo", "bar", 1, &[1, 3, 3], &{
            let mut job = ReplaceCount::idle();
            job.done = true;
            job.count = 1;
            job
        });
        assert!(search.contains(BIDI_LRI) && search.contains(BIDI_PDI));
        let (find, _) = ed.find_bar_text("foo", 3, 0, false, None, false);
        assert!(find.contains(BIDI_LRI) && find.contains(BIDI_PDI));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rtl_mode_label_and_menu_alignment() {
        let dir = std::env::temp_dir().join(format!("az-rtl-label-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("o.txt");
        std::fs::write(&file, "x\n").unwrap();
        let mut ed = Editor::new(vec!["az".into(), file.to_str().unwrap().into()]);
        ed.cols = 80;
        ed.rows = 24;
        // Palette offers "Enable RTL Mode" while off, "Disable" while on.
        assert!(ed.command_items().iter().any(|c| c.label == "Enable RTL Mode (Alt+R)" && c.action.as_deref() == Some("toggle-rtl")));
        ed.toggle_rtl();
        assert!(ed.command_items().iter().any(|c| c.label == "Disable RTL Mode (Alt+R)" && c.action.as_deref() == Some("toggle-rtl")));
        // RTL mode right-aligns menu text (padding moves to the left).
        let menu = ed.context_menu_string(" Edit ", &["Cut".into()], 0, 0, 10, 6, 20, 6);
        let row = menu.find("1 Cut").expect("item");
        let line_start = menu[..row].rfind('║').expect("cell start");
        assert!(menu[line_start..row].ends_with("  "), "padding must sit left of the item");
        ed.toggle_rtl();
        let menu_ltr = ed.context_menu_string(" Edit ", &["Cut".into()], 0, 0, 10, 6, 20, 6);
        let row_ltr = menu_ltr.find("1 Cut").expect("item");
        let line_start_ltr = menu_ltr[..row_ltr].rfind('║').expect("cell start");
        // LTR keeps the item flush left (only the leading " 1" space).
        assert!(menu_ltr[line_start_ltr..row_ltr].ends_with(' '));
        assert!(!menu_ltr[line_start_ltr..row_ltr].ends_with("  "));
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct TestDir(PathBuf);
    impl TestDir {
        fn new() -> Self {
            let dir = env::temp_dir().join(format!("az-test-{}", Tab::empty().id));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn editor(&self, rel: &str) -> Editor {
            Editor::new(vec!["az".into(), self.0.join(rel).to_string_lossy().into_owned()])
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn manual_and_automatic_saves_share_the_conflict_guard() {
        let dir = TestDir::new();
        let path = dir.0.join("a.txt");
        fs::write(&path, "old disk").unwrap();
        let mut ed = dir.editor("a.txt");
        ed.tab_mut().lines[0] = "in-memory edits".into();
        ed.tab_mut().modified = true;
        fs::write(&path, "external edit").unwrap();
        for allow_sudo in [true, false] {
            assert!(matches!(ed.checked_save(&path, false, None, allow_sudo), Ok(SaveCheck::Conflict)));
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "external edit");
        assert!(ed.tab().modified && ed.tab().conflict);
    }

    #[test]
    fn unsupported_encoding_is_read_only_even_on_save_as() {
        let dir = TestDir::new();
        let path = dir.0.join("data");
        let contents = b"\xff\0abc";
        fs::write(&path, contents).unwrap();
        let mut ed = dir.editor("data");
        let before = ed.tab().lines.clone();
        ed.delete_current_line();
        ed.insert_text("oops");
        assert_eq!(ed.tab().lines, before);
        assert!(ed.checked_save(&path, false, None, false).is_err());
        assert_eq!(fs::read(&path).unwrap(), contents);
    }

    #[test]
    fn replacement_plans_cap_and_preserve_line_endings_and_skip_changed_files() {
        let dir = TestDir::new();
        let a = dir.0.join("a.txt");
        let b = dir.0.join("b.txt");
        let c = dir.0.join("c.txt");
        fs::write(&a, "foo\r\nfoo\n").unwrap();
        fs::write(&b, "foo\r\n").unwrap();
        fs::write(&c, "foo\n".repeat(REPLACE_MATCH_LIMIT + 20)).unwrap();
        let mut ed = dir.editor("");
        let mut plan = ed.build_replace_plan(&dir.0, "foo", "bar", false);
        assert!(plan.capped);
        assert_eq!(plan.files.iter().map(|f| f.ranges.len()).sum::<usize>(), REPLACE_MATCH_LIMIT);
        plan.files.iter_mut().find(|f| f.path == c).unwrap().selected = false;
        fs::write(&b, "external foo\n").unwrap();
        let result = ed.write_replace_plan(plan, "bar");
        assert!(result.contains("Replaced 2 in 1 file"));
        assert!(result.contains("1 changed since preview"));
        assert_eq!(fs::read_to_string(&a).unwrap(), "bar\r\nbar\n");
        assert_eq!(fs::read_to_string(&b).unwrap(), "external foo\n");
        assert!(fs::read_to_string(&c).unwrap().starts_with("foo\n"));
    }

    #[test]
    fn nested_project_rules_are_used_by_tree_and_search_with_a_shared_override() {
        let dir = TestDir::new();
        let src = dir.0.join("src");
        fs::create_dir(&src).unwrap();
        fs::write(dir.0.join(".gitignore"), "*.log\n!keep.log\n").unwrap();
        fs::write(dir.0.join(".editorconfig"), "root = true\n[*]\nindent_style = space\nindent_size = 2\n").unwrap();
        fs::write(src.join(".editorconfig"), "[*.{rs,toml}]\nindent_size = 3\n").unwrap();
        for name in ["a.log", "keep.log", "lib.rs"] {
            fs::write(src.join(name), "text").unwrap();
        }
        let mut ed = dir.editor("src/lib.rs");
        assert_eq!(ed.indent_text(), "   ");
        ed.root = dir.0.clone();
        ed.expanded.extend([dir.0.clone(), src.clone()]);
        ed.refresh_tree();
        assert!(!ed.tree_rows.iter().any(|row| row.path.ends_with("a.log")));
        assert!(ed.tree_rows.iter().any(|row| row.path.ends_with("keep.log")));
        assert!(!ed.collect_quick_open_files(100).iter().any(|item| item.label.ends_with("a.log")));
        ed.toggle_include_ignored();
        ed.refresh_tree();
        assert!(ed.tree_rows.iter().any(|row| row.path.ends_with("a.log")));
        assert!(ed.collect_quick_open_files(100).iter().any(|item| item.label.ends_with("a.log")));
    }

    #[test]
    fn compact_tabs_keep_a_long_active_name_and_new_tab_button_clickable() {
        let mut ed = Editor::new(vec!["az".into()]);
        for _ in 0..9 { ed.new_tab(true); }
        ed.tab_mut().name = "long-title-with-字-wide.txt".into();
        ed.apply_terminal_size(14, 40);
        let (prefix, widths) = ed.topbar_tab_widths();
        assert_eq!(prefix, 0);
        let total = widths.iter().sum::<usize>();
        assert!(total <= 40);
        assert_eq!(tab_hit_index(prefix, &widths, total), Some(ed.visible_tab_indexes().len()));
        assert!(ed.visible_tab_indexes().contains(&ed.tab_index));
        let tabbar = ed.render_tabs_text("");
        assert!(tabbar.contains("…"));
        assert!(tabbar.contains(" + "));
        assert_eq!(ed.titlebar_button_action(7), Some("tree-drawer"));
    }
}
