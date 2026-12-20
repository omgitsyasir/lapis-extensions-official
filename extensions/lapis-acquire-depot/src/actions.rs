//! Launch-action discovery: prefers Steam PICS launch metadata from `AppInfo` and falls back to a
//! heuristic scan of the staging dir. Port of Go `internal/actions/actions.go`.

use std::path::Path;

use crate::steaminfo::{AppInfo, LaunchEntry};

/// One launch action, matching lapis-core's `result.content.actions[]` entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub name: String,
    pub executable: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub working_dir: String,
    #[serde(skip_serializing_if = "is_false")]
    pub is_primary: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub os: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub arch: String,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Lowercase directory names (space-separated) the fallback scan never descends into.
const SKIPPED_DIRS: &str = ".depotdownloader _commonredist redist directx support __installer";
/// Lowercase substrings (space-separated) that disqualify an exe from fallback candidacy.
const EXCLUDED_EXE_SUBSTRINGS: &str = "crashhandler crashreporter unins setup redist vcredist dxsetup ueprereq easyanticheat battleye dotnet updater cefprocess crashpad vc_redist";

/// Finds valid launch actions inside `staging_dir`, preferring Steam PICS launch metadata from
/// `app_info` and falling back to a heuristic scan for executable candidates.
pub fn discover(
    staging_dir: &Path,
    title: &str,
    app_info: Option<&AppInfo>,
    target_os: &str,
) -> Vec<Action> {
    if staging_dir.as_os_str().to_string_lossy().trim().is_empty() {
        return Vec::new();
    }
    if let Some(info) = app_info.filter(|info| !info.launches.is_empty()) {
        let from_info = discover_from_app_info(staging_dir, title, &info.launches, target_os);
        if !from_info.is_empty() {
            return from_info;
        }
    }
    discover_fallback(staging_dir, title)
}

fn discover_from_app_info(
    staging_dir: &Path,
    title: &str,
    launches: &[LaunchEntry],
    target_os: &str,
) -> Vec<Action> {
    let target_os = target_os.trim();
    let mut out: Vec<Action> = Vec::new();
    let mut primary_assigned = false;

    for launch in launches {
        if !launch.os_list.is_empty()
            && !target_os.is_empty()
            && !target_os.eq_ignore_ascii_case("all")
            && !matches_os_list(&launch.os_list, target_os)
        {
            continue;
        }

        let Some(exe_rel) = normalize_rel_path(&launch.executable) else {
            continue;
        };
        if exe_rel.is_empty() {
            continue;
        }
        let Some(work_rel) = normalize_rel_path(&launch.working_dir) else {
            continue;
        };
        if !is_regular_file_in_staging(staging_dir, &exe_rel) {
            continue;
        }

        let kind = map_launch_kind(&launch.kind);
        let arch = map_os_arch(&launch.os_arch);
        let mut is_primary = false;
        if kind == "game" && !primary_assigned {
            is_primary = true;
            primary_assigned = true;
        }

        let mut name = launch.description.trim().to_owned();
        if name.is_empty() {
            if is_primary && !title.trim().is_empty() {
                name = title.trim().to_owned();
            } else {
                let base = exe_rel
                    .rsplit_once('/')
                    .map_or(exe_rel.as_str(), |(_, last)| last);
                name = strip_extension(base);
            }
        }

        let os_list: Vec<String> = launch
            .os_list
            .iter()
            .map(|o| o.trim().to_lowercase())
            .filter(|o| !o.is_empty())
            .collect();

        out.push(Action {
            id: format!("launch-{}", out.len() + 1),
            name,
            executable: exe_rel,
            arguments: split_args(&launch.arguments),
            working_dir: work_rel,
            is_primary,
            os: os_list,
            kind: kind.to_owned(),
            arch: arch.to_owned(),
        });
    }

    out
}

/// Heuristic scan of `staging_dir` (depth <= 3): score candidates by depth, title words and
/// size; keep the best at most four.
fn discover_fallback(staging_dir: &Path, title: &str) -> Vec<Action> {
    let title_words = tokenize_title(title);
    let mut candidates: Vec<ExeCandidate> = Vec::new();
    collect_candidates(staging_dir, "", 0, &title_words, &mut candidates);
    if candidates.is_empty() {
        return Vec::new();
    }

    candidates.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.depth.cmp(&b.depth))
            .then_with(|| b.size.cmp(&a.size))
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });

    let mut out: Vec<Action> = Vec::with_capacity(candidates.len().min(4));
    for (i, candidate) in candidates.iter().take(4).enumerate() {
        let mut name = candidate.name.clone();
        if i == 0 && !title.trim().is_empty() {
            name = title.trim().to_owned();
        }
        out.push(Action {
            id: format!("detected-{}", i + 1),
            name,
            executable: candidate.rel_path.clone(),
            arguments: Vec::new(),
            working_dir: String::new(),
            is_primary: i == 0,
            os: vec![host_os_label().to_owned()],
            kind: "game".to_owned(),
            arch: String::new(),
        });
    }
    out
}

struct ExeCandidate {
    rel_path: String,
    name: String,
    depth: usize,
    size: u64,
    score: f64,
}

/// Walks `dir` like `filepath.WalkDir` (symlinks never followed); entries directly inside `dir`
/// are at `depth`, and `rel_prefix` builds their staging-relative slash path.
fn collect_candidates(
    dir: &Path,
    rel_prefix: &str,
    depth: usize,
    title_words: &[String],
    out: &mut Vec<ExeCandidate>,
) {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(md) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let lower_name = name_str.to_lowercase();
        if md.is_dir() {
            if SKIPPED_DIRS.split(' ').any(|dir| dir == lower_name) || depth >= 3 {
                continue;
            }
            let mut child_prefix = String::with_capacity(rel_prefix.len() + name_str.len() + 1);
            child_prefix.push_str(rel_prefix);
            child_prefix.push_str(&name_str);
            child_prefix.push('/');
            collect_candidates(&path, &child_prefix, depth + 1, title_words, out);
        } else if depth <= 3 {
            if is_excluded_exe(&lower_name) || !candidate_file_ok(&lower_name, &md) || !md.is_file()
            {
                continue;
            }
            let display_name = name_str.into_owned();
            let stem = strip_extension(&display_name);
            let size = md.len();
            let score = score_candidate(&stem, depth, size, title_words);
            out.push(ExeCandidate {
                rel_path: format!("{rel_prefix}{display_name}"),
                name: stem,
                depth,
                size,
                score,
            });
        }
    }
}

/// Candidate-file rules: Windows wants a `.exe` suffix; Unix wants an executable bit (`0o111`).
#[cfg(windows)]
fn candidate_file_ok(lower_name: &str, _md: &std::fs::Metadata) -> bool {
    lower_name.ends_with(".exe")
}

#[cfg(unix)]
fn candidate_file_ok(_lower_name: &str, md: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    md.permissions().mode() & 0o111 != 0
}

#[cfg(not(any(windows, unix)))]
fn candidate_file_ok(_lower_name: &str, _md: &std::fs::Metadata) -> bool {
    true
}

fn is_excluded_exe(lower_name: &str) -> bool {
    EXCLUDED_EXE_SUBSTRINGS
        .split(' ')
        .any(|sub| lower_name.contains(sub))
}

fn host_os_label() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// Normalizes a relative launch path: rejects `:` anywhere, UNC/absolute paths and `..` segments;
/// converts `\` to `/`, strips leading `./` and `/`, then collapses `.` and duplicate separators.
/// Blank input normalizes to an empty path.
fn normalize_rel_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Some(String::new());
    }
    if trimmed.contains(':')
        || trimmed.starts_with('/')
        || trimmed.starts_with("//")
        || trimmed.starts_with("\\\\")
    {
        return None;
    }
    let mut s = trimmed.replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_owned();
    }
    let s = s.trim_start_matches('/');
    if s.is_empty() {
        return Some(String::new());
    }
    if s.split('/').any(|seg| seg == "..") {
        return None;
    }
    let cleaned = clean_rel(s);
    if cleaned.is_empty() || cleaned == "." {
        return Some(String::new());
    }
    if cleaned == ".."
        || cleaned.starts_with("../")
        || cleaned.starts_with('/')
        || cleaned.contains(':')
    {
        return None;
    }
    Some(cleaned)
}

/// Collapses duplicate separators and `.` segments; `..` cannot appear here (rejected earlier).
fn clean_rel(s: &str) -> String {
    s.split('/')
        .filter(|seg| !seg.is_empty() && *seg != ".")
        .collect::<Vec<&str>>()
        .join("/")
}

fn is_regular_file_in_staging(staging_dir: &Path, rel_slash: &str) -> bool {
    let full = staging_dir.join(rel_slash.replace('/', std::path::MAIN_SEPARATOR_STR));
    let Ok(md) = std::fs::symlink_metadata(&full) else {
        return false;
    };
    md.is_file()
}

fn matches_os_list(os_list: &[String], target_os: &str) -> bool {
    os_list
        .iter()
        .any(|o| o.trim().eq_ignore_ascii_case(target_os))
}

fn map_launch_kind(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "" | "default" | "option1" => "game",
        "config" => "config",
        "editor" => "editor",
        "server" => "server",
        "tool" => "tool",
        _ => "other",
    }
}

fn map_os_arch(raw: &str) -> &'static str {
    match raw.trim() {
        "64" => "x64",
        "32" => "x86",
        _ => "",
    }
}

/// Splits a command line into arguments: whitespace separates, double and single quotes group,
/// and backslash escapes (`\"`, `\\`) apply inside double quotes only. Port of Go `splitArgs`.
fn split_args(raw: &str) -> Vec<String> {
    let s = raw.trim();
    if s.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut args: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut in_token = false;
    let mut i = 0;
    while i < chars.len() {
        let r = chars[i];
        if let Some(q) = quote {
            if r == '\\'
                && q == '"'
                && i + 1 < chars.len()
                && (chars[i + 1] == '"' || chars[i + 1] == '\\')
            {
                i += 1;
                cur.push(chars[i]);
            } else if r == q {
                quote = None;
            } else {
                cur.push(r);
            }
        } else if r.is_whitespace() {
            if in_token {
                args.push(std::mem::take(&mut cur));
                in_token = false;
            }
        } else if r == '"' || r == '\'' {
            quote = Some(r);
            in_token = true;
        } else {
            cur.push(r);
            in_token = true;
        }
        i += 1;
    }
    if in_token {
        args.push(cur);
    }
    args
}

fn tokenize_title(title: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    for r in title.to_lowercase().chars() {
        if r.is_alphanumeric() {
            cur.push(r);
        } else if cur.chars().count() >= 2 {
            words.push(std::mem::take(&mut cur));
        } else {
            cur.clear();
        }
    }
    if cur.chars().count() >= 2 {
        words.push(cur);
    }
    words
}

fn score_candidate(stem: &str, depth: usize, size: u64, title_words: &[String]) -> f64 {
    // Callers only pass depth <= 3, so `4 - depth` never underflows.
    let mut score = (4 - depth) as f64 * 25.0;
    let lower_stem = stem.to_lowercase();
    let matched = title_words
        .iter()
        .filter(|w| lower_stem.contains(w.as_str()))
        .count();
    score += matched as f64 * 40.0;
    if size > 0 {
        score += f64::log10(size as f64 + 1.0) * 8.0;
    }
    score
}

/// `strings.TrimSuffix(name, path.Ext(name))`: the file name without its extension.
fn strip_extension(name: &str) -> String {
    match name.rfind('.') {
        Some(idx) => name[..idx].to_owned(),
        None => name.to_owned(),
    }
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
