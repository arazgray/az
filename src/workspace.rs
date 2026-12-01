//! Optional project conventions. No Git process, config dialog or dependency.
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

const GENERATED: &[&str] = &[
    "node_modules",
    "vendor",
    ".idea",
    ".vscode",
    "target",
    "dist",
    "build",
    "__pycache__",
    ".next",
    ".nuxt",
];

fn small_config(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > 256 * 1024 {
        return None;
    }
    fs::read_to_string(path).ok()
}

#[derive(Clone, Default)]
pub(crate) struct Ignore(Rc<Vec<(PathBuf, Rc<Vec<IgnoreRule>>)>>);

struct IgnoreRule {
    pattern: String,
    full_path: bool,
    directories_only: bool,
    include: bool,
}

impl Ignore {
    pub(crate) fn parent_rules(root: &Path, scope: &Path) -> Self {
        let mut rules = Self::default();
        if let Ok(rel) = scope.strip_prefix(root) {
            let mut higher: Vec<_> = root
                .ancestors()
                .take_while(|dir| !dir.join(".git").exists())
                .skip(1)
                .collect();
            if let Some(git_root) = root.ancestors().find(|dir| dir.join(".git").exists()) {
                if git_root != root {
                    higher.push(git_root);
                    for ancestor in higher.into_iter().rev() {
                        rules = rules.enter(ancestor);
                    }
                }
            }
            let mut dir = root.to_path_buf();
            for part in rel.components() {
                rules = rules.enter(&dir);
                dir.push(part);
            }
        }
        rules
    }

    pub(crate) fn enter(&self, dir: &Path) -> Self {
        let Some(data) = small_config(&dir.join(".gitignore")) else {
            return self.clone();
        };
        let rules: Vec<_> = data.lines().filter_map(IgnoreRule::parse).collect();
        if rules.is_empty() {
            return self.clone();
        }
        let mut layers = (*self.0).clone();
        layers.push((dir.to_path_buf(), Rc::new(rules)));
        Self(Rc::new(layers))
    }

    pub(crate) fn hides(&self, path: &Path, is_dir: bool, include_ignored: bool) -> bool {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        if name == ".git" {
            return true;
        }
        if include_ignored {
            return false;
        }
        let mut ignored = is_dir && GENERATED.contains(&name);
        for (base, rules) in self.0.iter() {
            let Ok(rel) = path.strip_prefix(base) else {
                continue;
            };
            let rel = slash_path(rel);
            for rule in rules.iter() {
                if rule.directories_only && !is_dir {
                    continue;
                }
                if glob(&rule.pattern, if rule.full_path { &rel } else { name }) {
                    ignored = !rule.include;
                }
            }
        }
        ignored
    }
}

impl IgnoreRule {
    fn parse(raw: &str) -> Option<Self> {
        let mut raw = raw.trim_end_matches('\r');
        while raw.ends_with(' ') && !raw.ends_with("\\ ") {
            raw = &raw[..raw.len() - 1];
        }
        if raw.is_empty() || raw.starts_with('#') || raw.len() > 1024 {
            return None;
        }
        let (pattern, include) = raw.strip_prefix('!').map_or((raw, false), |p| (p, true));
        let directories_only = pattern.ends_with('/');
        let pattern = if directories_only {
            &pattern[..pattern.len() - 1]
        } else {
            pattern
        };
        let full_path = pattern.contains('/');
        let pattern = pattern.strip_prefix('/').unwrap_or(pattern);
        if pattern.is_empty() {
            return None;
        }
        Some(Self {
            pattern: pattern.into(),
            full_path,
            directories_only,
            include,
        })
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Indentation {
    pub(crate) spaces: Option<bool>,
    pub(crate) width: Option<usize>,
}

pub(crate) fn indentation(path: &Path) -> Indentation {
    let mut sections = Vec::new();
    for dir in path.parent().into_iter().flat_map(Path::ancestors) {
        let Some(data) = small_config(&dir.join(".editorconfig")) else {
            continue;
        };
        let mut root = false;
        let mut in_section = false;
        let mut matches = false;
        let mut values = HashMap::new();
        let rel = slash_path(path.strip_prefix(dir).unwrap_or(path));
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        for line in data.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some(pattern) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                in_section = true;
                let target = if pattern.contains('/') { &rel } else { name };
                matches = config_glob(pattern.trim_start_matches('/'), target, 0);
            } else if let Some((key, value)) = line.split_once('=') {
                let key = key.trim().to_ascii_lowercase();
                let value = value.trim().to_ascii_lowercase();
                if !in_section && key == "root" {
                    root = value == "true";
                }
                if matches && matches!(key.as_str(), "indent_style" | "indent_size" | "tab_width") {
                    values.insert(key, value);
                }
            }
        }
        sections.push(values);
        if root {
            break;
        }
    }
    let mut values = HashMap::new();
    for section in sections.into_iter().rev() {
        values.extend(section);
    }
    let spaces = match values.get("indent_style").map(String::as_str) {
        Some("space") => Some(true),
        Some("tab") => Some(false),
        _ => None,
    };
    let width_key = if values.get("indent_size").is_some_and(|size| size == "tab") {
        "tab_width"
    } else {
        "indent_size"
    };
    let width = values
        .get(width_key)
        .and_then(|v| v.parse().ok())
        .filter(|n| (1..=16).contains(n));
    Indentation { spaces, width }
}

fn slash_path(path: &Path) -> String {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn config_glob(pattern: &str, target: &str, depth: usize) -> bool {
    if pattern.len() > 1024 || depth > 8 {
        return false;
    }
    if let Some((head, tail)) = pattern.split_once('{') {
        if let Some((options, rest)) = tail.split_once('}') {
            if let Some((from, to)) = options.split_once("..") {
                if let (Ok(from), Ok(to)) = (from.parse::<i32>(), to.parse::<i32>()) {
                    if from <= to && to.saturating_sub(from) <= 100 {
                        return (from..=to)
                            .any(|n| config_glob(&format!("{head}{n}{rest}"), target, depth + 1));
                    }
                }
            } else if options.contains(',') {
                return options
                    .split(',')
                    .any(|p| config_glob(&format!("{head}{p}{rest}"), target, depth + 1));
            }
        }
    }
    glob(pattern, target)
}

fn glob(pattern: &str, target: &str) -> bool {
    // Fast path for the common literal name. The bounded pattern length and
    // memoized wildcard states keep user-supplied globs from backtracking.
    if !pattern.contains(['*', '?', '[', '\\']) {
        return pattern == target;
    }
    let pattern: Vec<_> = pattern.chars().collect();
    let target: Vec<_> = target.chars().collect();
    let mut memo = HashMap::new();
    fn visit(
        p: &[char],
        t: &[char],
        i: usize,
        j: usize,
        memo: &mut HashMap<(usize, usize), bool>,
    ) -> bool {
        if let Some(&known) = memo.get(&(i, j)) {
            return known;
        }
        let c = t.get(j).copied();
        let result = match p.get(i) {
            None => c.is_none(),
            Some('*') => {
                let mut end = i + 1;
                while p.get(end) == Some(&'*') {
                    end += 1;
                }
                let recursive = end > i + 1
                    && (i == 0 || p[i - 1] == '/')
                    && matches!(p.get(end), None | Some('/'));
                (recursive
                    && p.get(end) == Some(&'/')
                    && (j == 0 || t[j - 1] == '/')
                    && visit(p, t, end + 1, j, memo))
                    || (!recursive || p.get(end) != Some(&'/')) && visit(p, t, end, j, memo)
                    || c.is_some_and(|c| c != '/' || recursive) && visit(p, t, i, j + 1, memo)
            }
            Some('?') => c.is_some_and(|c| c != '/') && visit(p, t, i + 1, j + 1, memo),
            Some('\\') if i + 1 < p.len() => c == Some(p[i + 1]) && visit(p, t, i + 2, j + 1, memo),
            Some('[') => {
                let start = i + 1 + usize::from(matches!(p.get(i + 1), Some('!' | '^')));
                if let Some(end) = p
                    .iter()
                    .enumerate()
                    .skip(start + 1)
                    .find_map(|(n, c)| (*c == ']').then_some(n))
                {
                    c.is_some_and(|c| {
                        if c == '/' {
                            return false;
                        }
                        let mut k = start;
                        let mut found = false;
                        while k < end {
                            if k + 2 < end && p[k + 1] == '-' {
                                found |= (p[k]..=p[k + 2]).contains(&c);
                                k += 3;
                            } else {
                                found |= p[k] == c;
                                k += 1;
                            }
                        }
                        (found != (start != i + 1)) && visit(p, t, end + 1, j + 1, memo)
                    })
                } else {
                    c == Some('[') && visit(p, t, i + 1, j + 1, memo)
                }
            }
            Some(&literal) => c == Some(literal) && visit(p, t, i + 1, j + 1, memo),
        };
        memo.insert((i, j), result);
        result
    }
    visit(&pattern, &target, 0, 0, &mut memo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_star_consumes_whole_directories() {
        assert!(glob("docs/**/note?.md", "docs/note1.md"));
        assert!(glob("docs/**/note?.md", "docs/ä/old/note2.md"));
        assert!(!glob("docs/**/note?.md", "docs/canote2.md"));
        assert!(!glob("docs/*.md", "docs/old/note.md"));
        assert!(glob(r"\#notes[0-9].md", "#notes7.md"));
        assert!(!glob("draft[!a-c].txt", "draftb.txt"));
        assert!(config_glob("bench{1..4}.{rs,md}", "bench3.rs", 0));
    }

    #[test]
    fn supported_rules_have_order_negation_and_path_scope() {
        let root = PathBuf::from("/workspace");
        let rules = Ignore(Rc::new(vec![(
            root.clone(),
            Rc::new(
                "*.log\n!keep.log\n/builds/\n**/snap/*.png\n\\#literal\n"
                    .lines()
                    .filter_map(IgnoreRule::parse)
                    .collect(),
            ),
        )]));
        assert!(rules.hides(&root.join("nested/a.log"), false, false));
        assert!(!rules.hides(&root.join("nested/keep.log"), false, false));
        assert!(rules.hides(&root.join("builds"), true, false));
        assert!(!rules.hides(&root.join("nested/builds"), true, false));
        assert!(rules.hides(&root.join("nested/snap/a.png"), false, false));
        assert!(rules.hides(&root.join("#literal"), false, false));
        assert!(!rules.hides(&root.join("nested/a.log"), false, true));
        assert!(rules.hides(&root.join(".git"), true, true));
    }
}
