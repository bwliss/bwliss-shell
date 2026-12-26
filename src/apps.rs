// SPDX-License-Identifier: MPL-2.0
//! Native application discovery, parsing and search for Bwliss.

use std::collections::HashMap;
use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Largest `.desktop` file we will read. Anything bigger is skipped.
pub const MAX_DESKTOP_BYTES: usize = 256 * 1024;
/// Longest desktop ID we accept.
const MAX_ID_LEN: usize = 256;

/// One launchable application parsed from a `.desktop` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    /// Desktop ID, i.e. the file name (`org.example.App.desktop`).
    pub id: String,
    /// Localized display name, falling back to the ID when absent.
    pub name: String,
    /// Localized comment.
    pub comment: String,
    /// Icon name or path, used for the `%i` field code.
    pub icon: String,
    /// Tokenized `Exec` value, field codes still intact.
    pub exec: Vec<String>,
    /// Value of `Terminal`.
    pub terminal: bool,
    /// Absolute path of the source file, used for the `%k` field code.
    pub path: PathBuf,
    /// Raw `TryExec` value, when present.
    pub try_exec: Option<String>,
    /// Value of `Categories`, split on `;`.
    pub categories: Vec<String>,
    /// Value of `Keywords`, split on `;`, used as search hints.
    pub keywords: Vec<String>,
}

impl DesktopEntry {
    /// Resolve this entry's field codes into a spawn-ready argument vector.
    ///
    /// Convenience wrapper around [`launch_argv`].
    pub fn launch_argv(&self) -> io::Result<Vec<String>> {
        launch_argv(self)
    }
}

/// An ordered, deduplicated collection of applications.
#[derive(Debug, Clone, Default)]
pub struct AppIndex {
    pub entries: Vec<DesktopEntry>,
}

impl AppIndex {
    /// Build an index from already-parsed entries.
    pub fn from_entries(mut entries: Vec<DesktopEntry>) -> Self {
        sort_entries(&mut entries);
        Self { entries }
    }

    /// Discover applications using the real XDG environment.
    ///
    /// `XDG_DATA_HOME` must be absolute and non-empty; otherwise
    /// `$HOME/.local/share` is used. `XDG_DATA_DIRS` is split on `:`, ignoring
    /// empty and relative components, and defaults to
    /// `/usr/local/share:/usr/share`.
    pub fn discover() -> io::Result<Self> {
        let data_home = data_home()?;
        let data_dirs = data_dirs();
        Self::discover_from(&data_home, &data_dirs)
    }

    /// Discover applications from explicit base directories.
    ///
    /// `data_home` is searched first, then each of `data_dirs` in order; the
    /// first occurrence of a desktop ID wins. Environment (`PATH`, `LANG`) is
    /// still read here — use [`AppIndex::discover_from_with_env`] to supply it
    /// explicitly.
    pub fn discover_from(data_home: &Path, data_dirs: &[PathBuf]) -> io::Result<Self> {
        Self::discover_from_with_env(
            data_home,
            data_dirs,
            env::var_os("PATH").as_deref(),
            &locale_candidates_from_env(),
        )
    }

    /// Fully explicit discovery core, used by tests to avoid environment leak.
    pub fn discover_from_with_env(
        data_home: &Path,
        data_dirs: &[PathBuf],
        path_env: Option<&OsStr>,
        locales: &[String],
    ) -> io::Result<Self> {
        let mut entries = Vec::new();
        let mut seen: HashMap<String, ()> = HashMap::new();

        let mut bases = Vec::with_capacity(data_dirs.len() + 1);
        bases.push(data_home.to_path_buf());
        bases.extend_from_slice(data_dirs);

        for (index, base) in bases.iter().enumerate() {
            if let Err(err) = scan_applications(base, path_env, locales, &mut seen, &mut entries) {
                if index == 0 {
                    return Err(err);
                }
                atomical::log_warn_i!(
                    "Bwliss: skipping unreadable application directory under {}: {err}",
                    base.display()
                );
            }
        }
        sort_entries(&mut entries);
        Ok(Self { entries })
    }

    /// Case-insensitive, token-based search returning indices into
    /// [`Self::entries`], best match first. An empty query returns every index.
    ///
    /// Every query token must match somewhere (AND semantics). Ranking favours
    /// name matches over comment/ID matches, then breaks ties alphabetically so
    /// results are deterministic. The query is only ever compared as text — it
    /// is never passed to a shell or an executor.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return (0..self.entries.len()).collect();
        }

        let tokens: Vec<String> = trimmed
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .collect();
        if tokens.is_empty() {
            return (0..self.entries.len()).collect();
        }

        let full = tokens.join(" ");
        let mut scored: Vec<(i32, usize)> = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            if let Some(score) = entry_score(entry, &tokens, &full) {
                scored.push((score, index));
            }
        }
        scored.sort_by(|(sa, ia), (sb, ib)| {
            sb.cmp(sa)
                .then_with(|| self.entries[*ia].name.cmp(&self.entries[*ib].name))
                .then_with(|| self.entries[*ia].id.cmp(&self.entries[*ib].id))
                .then_with(|| ia.cmp(ib))
        });
        scored.into_iter().map(|(_, index)| index).collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&DesktopEntry> {
        self.entries.get(index)
    }
}

/// Parse one `.desktop` file's text into an entry.
///
/// Uses `LANG` for localized `Name`/`Comment` lookup. Hidden, `NoDisplay`,
/// non-Application and invalid files return `None`. `TryExec` is stored but
/// not checked here — availability is checked during discovery.
pub fn parse_entry(id: &str, text: &str) -> Option<DesktopEntry> {
    parse_entry_with_locale(id, text, &locale_candidates_from_env())
}

/// Explicit-locale parse core used by tests.
///
/// `locales` is an ordered list of locale tags to try (most specific first),
/// e.g. `["de_DE", "de"]`. An empty list selects the unlocalized values.
pub fn parse_entry_with_locale(id: &str, text: &str, locales: &[String]) -> Option<DesktopEntry> {
    if !valid_desktop_id(id) {
        return None;
    }

    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut name_default = String::new();
    let mut comment_default = String::new();
    let mut icon = String::new();
    let mut exec_raw = String::new();
    let mut terminal = false;
    let mut try_exec = None;
    let mut categories_raw = String::new();
    let mut keywords_raw = String::new();
    let mut type_seen = false;
    let mut type_value = String::new();
    let mut hidden = false;
    let mut no_display = false;
    let mut localized_names: HashMap<String, String> = HashMap::new();
    let mut localized_comments: HashMap<String, String> = HashMap::new();
    let mut in_desktop_entry = false;
    let mut saw_desktop_entry = false;

    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_desktop_entry = trimmed == "[Desktop Entry]";
            if in_desktop_entry {
                saw_desktop_entry = true;
            }
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((key, raw_value)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = unescape(raw_value.trim());

        match key {
            "Type" => {
                type_seen = true;
                type_value = value;
            }
            "Name" => name_default = value,
            "Comment" => comment_default = value,
            "Icon" => icon = value,
            // Exec keeps its raw escapes: they are decoded by the tokenizer,
            // which must distinguish escaped whitespace from token separators.
            "Exec" => exec_raw = raw_value.trim().to_owned(),
            "Terminal" => terminal = parse_bool(&value),
            "TryExec" => try_exec = Some(value),
            "Categories" => categories_raw = value,
            "Keywords" => keywords_raw = value,
            "Hidden" => hidden = parse_bool(&value),
            "NoDisplay" => no_display = parse_bool(&value),
            _ => {
                if let Some(locale) = localized_key(key, "Name") {
                    localized_names.insert(locale.to_owned(), value);
                } else if let Some(locale) = localized_key(key, "Comment") {
                    localized_comments.insert(locale.to_owned(), value);
                }
            }
        }
    }

    if !saw_desktop_entry || hidden || no_display {
        return None;
    }
    // A missing Type is treated as Application for compatibility with files
    // in the wild; an explicit non-Application type is skipped.
    if type_seen && !type_value.eq_ignore_ascii_case("Application") {
        return None;
    }

    let name = pick_localized(&localized_names, &name_default, locales);
    let comment = pick_localized(&localized_comments, &comment_default, locales);
    let name = if name.is_empty() { id.to_owned() } else { name };

    Some(DesktopEntry {
        id: id.to_owned(),
        name,
        comment,
        icon,
        exec: parse_exec_tokens(&exec_raw),
        terminal,
        path: PathBuf::new(),
        try_exec,
        categories: split_list(&categories_raw),
        keywords: split_list(&keywords_raw),
    })
}

/// Resolve field codes of a parsed entry into a spawn-ready argument vector.
///
/// `%%` becomes a literal `%`; file/URL codes (`%f %F %u %U`) become empty;
/// `%i` becomes `--icon <icon>` (omitted when there is no icon); `%c` becomes
/// the name; `%k` becomes the desktop file path. Unsupported codes are removed
/// along with their `%`, as required by the spec. No shell is involved.
pub fn launch_argv(entry: &DesktopEntry) -> io::Result<Vec<String>> {
    if entry.exec.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "desktop entry has no Exec value",
        ));
    }
    let mut argv = Vec::with_capacity(entry.exec.len());
    for token in &entry.exec {
        expand_field_codes(token, entry, &mut argv);
    }
    if argv.first().is_none_or(String::is_empty) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "desktop entry has no executable",
        ));
    }
    Ok(argv)
}

// ---------------------------------------------------------------------------
// Environment wrappers
// ---------------------------------------------------------------------------

fn data_home() -> io::Result<PathBuf> {
    if let Some(value) = env::var_os("XDG_DATA_HOME") {
        let path = PathBuf::from(value);
        if !path.as_os_str().is_empty() && path.is_absolute() {
            return Ok(path);
        }
    }
    let home = env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "neither XDG_DATA_HOME nor HOME is usable",
            )
        })?;
    let home = PathBuf::from(home);
    if !home.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "HOME must be an absolute path",
        ));
    }
    Ok(home.join(".local").join("share"))
}

fn data_dirs() -> Vec<PathBuf> {
    const DEFAULT: [&str; 2] = ["/usr/local/share", "/usr/share"];
    match env::var_os("XDG_DATA_DIRS") {
        Some(value) => env::split_paths(&value)
            .filter(|path| path.is_absolute() && !path.as_os_str().is_empty())
            .collect(),
        None => DEFAULT.iter().map(PathBuf::from).collect(),
    }
}

fn locale_candidates_from_env() -> Vec<String> {
    match env::var("LANG") {
        Ok(lang) => locale_candidates(&lang),
        Err(_) => Vec::new(),
    }
}

/// Normalize a locale tag and build the fallback chain (full tag, language).
fn locale_candidates(raw: &str) -> Vec<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw == "C" || raw == "POSIX" {
        return Vec::new();
    }
    let mut tag = raw;
    if let Some(index) = tag.find('@') {
        tag = &tag[..index];
    }
    if let Some(index) = tag.find('.') {
        tag = &tag[..index];
    }
    if tag.is_empty() || tag == "C" || tag == "POSIX" {
        return Vec::new();
    }
    let mut out = vec![tag.to_owned()];
    if let Some((language, _)) = tag.split_once(['_', '-']) {
        if !language.is_empty() && language != tag {
            out.push(language.to_owned());
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Discovery internals
// ---------------------------------------------------------------------------

fn scan_applications(
    base: &Path,
    path_env: Option<&OsStr>,
    locales: &[String],
    seen: &mut HashMap<String, ()>,
    entries: &mut Vec<DesktopEntry>,
) -> io::Result<()> {
    let apps = base.join("applications");
    let read_dir = match fs::read_dir(&apps) {
        Ok(dir) => dir,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };

    let mut paths: Vec<PathBuf> = read_dir
        .filter_map(|item| item.ok().map(|e| e.path()))
        .collect();
    paths.sort();

    for path in paths {
        // Only direct regular files: no recursion and no symlink following,
        // so a symlink cannot escape the applications directory.
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let Some(id) = path.file_name().and_then(OsStr::to_str) else {
            continue;
        };
        if !valid_desktop_id(id) || seen.contains_key(id) {
            continue;
        }
        let bytes = match read_bounded_regular(&path) {
            Ok(Some(bytes)) => bytes,
            _ => continue,
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        if entry_is_masked(&text) {
            seen.insert(id.to_owned(), ());
            continue;
        }
        let Some(mut entry) = parse_entry_with_locale(id, &text, locales) else {
            continue;
        };
        if let Some(value) = entry.try_exec.as_deref() {
            if !try_exec_available(value, path_env) {
                continue;
            }
        }
        seen.insert(id.to_owned(), ());
        entry.path = path;
        entries.push(entry);
    }
    Ok(())
}

fn entry_is_masked(text: &str) -> bool {
    let mut in_desktop_entry = false;
    let mut hidden = false;
    let mut no_display = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_desktop_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Hidden" => hidden = parse_bool(value.trim()),
            "NoDisplay" => no_display = parse_bool(value.trim()),
            _ => {}
        }
    }
    hidden || no_display
}

fn read_bounded_regular(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_DESKTOP_BYTES as u64 {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize + 1);
    file.take(MAX_DESKTOP_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_DESKTOP_BYTES {
        return Ok(None);
    }
    Ok(Some(bytes))
}

fn try_exec_available(value: &str, path_env: Option<&OsStr>) -> bool {
    let value = value.trim();
    if value.is_empty() {
        return true;
    }
    if value.starts_with('/') {
        return executable_file(Path::new(value));
    }
    let Some(path_env) = path_env else {
        return false;
    };
    env::split_paths(path_env).any(|dir| executable_file(&dir.join(value)))
}

fn executable_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && meta.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

fn sort_entries(entries: &mut [DesktopEntry]) {
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn valid_desktop_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains('\0')
        && id != "."
        && id != ".."
        && !id.starts_with('.')
}

fn parse_bool(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("true")
}

fn localized_key<'a>(key: &'a str, base: &str) -> Option<&'a str> {
    let prefix = format!("{base}[");
    key.strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix(']'))
        .filter(|locale| !locale.is_empty())
}

fn pick_localized(
    localized: &HashMap<String, String>,
    default: &str,
    locales: &[String],
) -> String {
    for locale in locales {
        if let Some(value) = localized.get(locale) {
            return value.clone();
        }
    }
    default.to_owned()
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split(';')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Decode freedesktop escapes: `\s \n \t \r \\` and `\xHH`.
fn unescape(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b's' => {
                    out.push(b' ');
                    i += 2;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                }
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                }
                b'x' if i + 3 < bytes.len()
                    && bytes[i + 2].is_ascii_hexdigit()
                    && bytes[i + 3].is_ascii_hexdigit() =>
                {
                    let high = hex_value(bytes[i + 2]);
                    let low = hex_value(bytes[i + 3]);
                    out.push((high << 4) | low);
                    i += 4;
                }
                other => {
                    // Unknown escape: drop the backslash, keep the character.
                    out.push(other);
                    i += 2;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => 0,
    }
}

/// Split an `Exec` value into argv tokens, honoring double quotes and
/// backslash escapes. Field codes remain in the tokens for [`launch_argv`].
///
/// Escape decoding happens here rather than in the generic value decoder so
/// that `\s` and `\ ` become literal spaces inside a token instead of token
/// separators.
fn parse_exec_tokens(value: &str) -> Vec<String> {
    let bytes = value.as_bytes();
    let mut tokens = Vec::new();
    let mut current: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut started = false;
    let mut in_quote = false;
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'\\' if i + 1 < bytes.len() => {
                started = true;
                match bytes[i + 1] {
                    b's' => {
                        current.push(b' ');
                        i += 2;
                    }
                    b'n' => {
                        current.push(b'\n');
                        i += 2;
                    }
                    b't' => {
                        current.push(b'\t');
                        i += 2;
                    }
                    b'r' => {
                        current.push(b'\r');
                        i += 2;
                    }
                    b'\\' => {
                        current.push(b'\\');
                        i += 2;
                    }
                    b'x' if i + 3 < bytes.len()
                        && bytes[i + 2].is_ascii_hexdigit()
                        && bytes[i + 3].is_ascii_hexdigit() =>
                    {
                        let high = hex_value(bytes[i + 2]);
                        let low = hex_value(bytes[i + 3]);
                        current.push((high << 4) | low);
                        i += 4;
                    }
                    other => {
                        // Includes `\ ` (escaped space) and unknown escapes:
                        // drop the backslash and keep the literal character.
                        current.push(other);
                        i += 2;
                    }
                }
            }
            b'"' => {
                started = true;
                in_quote = !in_quote;
                i += 1;
            }
            b if b.is_ascii_whitespace() && !in_quote => {
                if started {
                    tokens.push(String::from_utf8_lossy(&current).into_owned());
                    current.clear();
                    started = false;
                }
                i += 1;
            }
            b => {
                started = true;
                current.push(b);
                i += 1;
            }
        }
    }
    if started {
        tokens.push(String::from_utf8_lossy(&current).into_owned());
    }
    tokens
}

fn expand_field_codes(token: &str, entry: &DesktopEntry, out: &mut Vec<String>) {
    let mut current = String::new();
    let mut chars = token.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            current.push(c);
            continue;
        }
        match chars.next() {
            Some('%') => current.push('%'),
            Some('f') | Some('F') | Some('u') | Some('U') => {}
            Some('i') => {
                if !entry.icon.is_empty() {
                    if !current.is_empty() {
                        out.push(std::mem::take(&mut current));
                    }
                    out.push("--icon".to_owned());
                    out.push(entry.icon.clone());
                }
            }
            Some('c') => current.push_str(&entry.name),
            Some('k') => current.push_str(&entry.path.to_string_lossy()),
            Some(_) => {} // unsupported field code and its '%' are dropped
            None => {}    // dangling '%' is dropped
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
}

// ---------------------------------------------------------------------------
// Search scoring
// ---------------------------------------------------------------------------

fn entry_score(entry: &DesktopEntry, tokens: &[String], full: &str) -> Option<i32> {
    let name = entry.name.to_lowercase();
    let words: Vec<&str> = name.split_whitespace().collect();
    let comment = entry.comment.to_lowercase();
    let id = entry.id.to_lowercase();
    let keywords: Vec<String> = entry.keywords.iter().map(|k| k.to_lowercase()).collect();
    let categories: Vec<String> = entry.categories.iter().map(|c| c.to_lowercase()).collect();

    let mut total = 0;
    for token in tokens {
        let score = if name == *token {
            100
        } else if name.starts_with(token) {
            80
        } else if words.iter().any(|word| word == token) {
            70
        } else if words.iter().any(|word| word.starts_with(token)) {
            60
        } else if name.contains(token) {
            50
        } else if keywords.iter().any(|k| k == token) {
            40
        } else if keywords.iter().any(|k| k.starts_with(token)) {
            30
        } else if comment.contains(token) {
            20
        } else if categories.iter().any(|c| c == token) {
            15
        } else if id.contains(token) {
            10
        } else {
            return None;
        };
        total += score;
    }
    if !full.is_empty() && name.contains(full) {
        total += 200;
    }
    Some(total)
}

// ---------------------------------------------------------------------------
// Tests (fixtures only; no real user files, no env mutation, no spawning)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new(label: &str) -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let root =
                env::temp_dir().join(format!("bwliss-apps-{label}-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("create fixture root");
            Self { root }
        }

        fn base(&self, name: &str) -> PathBuf {
            let path = self.root.join(name);
            fs::create_dir_all(path.join("applications")).expect("create applications dir");
            path
        }

        fn write(&self, base: &Path, name: &str, contents: &[u8]) -> PathBuf {
            let path = base.join("applications").join(name);
            fs::write(&path, contents).expect("write desktop file");
            path
        }

        fn text(&self, base: &Path, name: &str, text: &str) -> PathBuf {
            self.write(base, name, text.as_bytes())
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn entry_text(name: &str, exec: &str) -> String {
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\nIcon=demo\n")
    }

    fn no_locales() -> Vec<String> {
        Vec::new()
    }

    fn de_locales() -> Vec<String> {
        locale_candidates("de_DE.UTF-8")
    }

    fn index_of(index: &AppIndex, id: &str) -> usize {
        index
            .entries
            .iter()
            .position(|entry| entry.id == id)
            .expect("entry present")
    }

    #[test]
    fn parses_basic_fields_and_escapes() {
        let text = concat!(
            "[Desktop Entry]\n",
            "Type=Application\n",
            "Name=My\\sApp\n",
            "Comment=Line\\none\\ttwo\n",
            "Icon=my-icon\n",
            "Exec=/usr/bin/demo --flag\n",
            "Terminal=true\n",
            "TryExec=/usr/bin/demo\n",
            "Categories=Utility;Development;\n",
            "Keywords=browser;web;\n",
        );
        let entry = parse_entry_with_locale("demo.desktop", text, &no_locales()).unwrap();
        assert_eq!(entry.name, "My App");
        assert_eq!(entry.comment, "Line\none\ttwo");
        assert_eq!(entry.icon, "my-icon");
        assert_eq!(entry.exec, ["/usr/bin/demo", "--flag"]);
        assert!(entry.terminal);
        assert_eq!(entry.try_exec.as_deref(), Some("/usr/bin/demo"));
        assert_eq!(entry.categories, ["Utility", "Development"]);
        assert_eq!(entry.keywords, ["browser", "web"]);
    }

    #[test]
    fn localized_name_and_comment_use_fallback_chain() {
        let text = concat!(
            "[Desktop Entry]\n",
            "Type=Application\n",
            "Name=Reader\n",
            "Name[de]=Leser\n",
            "Name[de_DE]=Leser (DE)\n",
            "Comment=Read files\n",
            "Comment[de]=Dateien lesen\n",
            "Exec=reader\n",
        );
        let specific = parse_entry_with_locale("reader.desktop", text, &de_locales()).unwrap();
        assert_eq!(specific.name, "Leser (DE)");
        assert_eq!(specific.comment, "Dateien lesen");

        let language_only =
            parse_entry_with_locale("reader.desktop", text, &locale_candidates("de_FR")).unwrap();
        assert_eq!(language_only.name, "Leser");
        assert_eq!(language_only.comment, "Dateien lesen");

        let unlocalized = parse_entry_with_locale("reader.desktop", text, &no_locales()).unwrap();
        assert_eq!(unlocalized.name, "Reader");
        assert_eq!(unlocalized.comment, "Read files");

        let c_locale =
            parse_entry_with_locale("reader.desktop", text, &locale_candidates("C.UTF-8")).unwrap();
        assert_eq!(c_locale.name, "Reader");
    }

    #[test]
    fn hidden_no_display_and_non_application_are_ignored() {
        assert!(parse_entry_with_locale(
            "hidden.desktop",
            "[Desktop Entry]\nType=Application\nName=X\nHidden=true\nExec=x\n",
            &no_locales(),
        )
        .is_none());
        assert!(parse_entry_with_locale(
            "nodisplay.desktop",
            "[Desktop Entry]\nType=Application\nName=X\nNoDisplay=TRUE\nExec=x\n",
            &no_locales(),
        )
        .is_none());
        assert!(parse_entry_with_locale(
            "link.desktop",
            "[Desktop Entry]\nType=Link\nName=X\nURL=http://example\n",
            &no_locales(),
        )
        .is_none());
        assert!(
            parse_entry_with_locale("junk.desktop", "not a desktop file\n", &no_locales())
                .is_none()
        );
        assert!(
            parse_entry_with_locale("../escape.desktop", &entry_text("X", "x"), &no_locales())
                .is_none()
        );
    }

    #[test]
    fn discovery_precedence_and_deduplication() {
        let fixture = Fixture::new("precedence");
        let home = fixture.base("home");
        let system = fixture.base("system");
        fixture.text(&home, "dup.desktop", &entry_text("From Home", "home-app"));
        fixture.text(
            &system,
            "dup.desktop",
            &entry_text("From System", "system-app"),
        );
        fixture.text(
            &system,
            "unique.desktop",
            &entry_text("Unique", "unique-app"),
        );
        fs::create_dir_all(home.join("applications").join("nested.desktop"))
            .expect("create decoy directory");

        let index =
            AppIndex::discover_from_with_env(&home, &[system], None, &no_locales()).unwrap();

        assert_eq!(index.len(), 2);
        assert_eq!(
            index.get(index_of(&index, "dup.desktop")).unwrap().name,
            "From Home"
        );
        let ids: Vec<&str> = index.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["dup.desktop", "unique.desktop"]);
    }

    #[test]
    fn hidden_home_entry_masks_lower_precedence_system_entry() {
        let fixture = Fixture::new("masking");
        let home = fixture.base("home");
        let system = fixture.base("system");
        fixture.text(
            &home,
            "dup.desktop",
            "[Desktop Entry]\nType=Application\nName=Hidden Local\nExec=x\nNoDisplay=true\n",
        );
        fixture.text(
            &system,
            "dup.desktop",
            &entry_text("From System", "system-app"),
        );

        let index =
            AppIndex::discover_from_with_env(&home, &[system], None, &no_locales()).unwrap();
        assert!(index.is_empty(), "hidden local entry must mask system copy");
    }

    #[test]
    fn invalid_utf8_giant_and_unsafe_files_are_skipped() {
        let fixture = Fixture::new("invalid");
        let home = fixture.base("home");
        fixture.write(&home, "bad.desktop", &[0xff, 0xfe, 0x00, b'X']);
        fixture.write(&home, "giant.desktop", &vec![b'x'; MAX_DESKTOP_BYTES + 1]);
        fixture.text(&home, "good.desktop", &entry_text("Good", "good"));
        let outside = fixture.root.join("outside.desktop");
        fs::write(&outside, entry_text("Outside", "outside")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, home.join("applications/link.desktop")).unwrap();

        let index = AppIndex::discover_from_with_env(&home, &[], None, &no_locales()).unwrap();
        assert_eq!(index.len(), 1);
        assert_eq!(index.entries[0].id, "good.desktop");
    }

    #[test]
    fn exec_quotes_backslashes_and_field_codes() {
        let text = concat!(
            "[Desktop Entry]\n",
            "Type=Application\n",
            "Name=Foo App\n",
            "Icon=foo-icon\n",
            "Exec=app --title=\"A B\" --path=/tmp/a\\ b %i %c %f %F %u %U %% %z\n",
        );
        let entry = parse_entry_with_locale("foo.desktop", text, &no_locales()).unwrap();
        assert_eq!(
            entry.exec,
            vec![
                "app",
                "--title=A B",
                "--path=/tmp/a b",
                "%i",
                "%c",
                "%f",
                "%F",
                "%u",
                "%U",
                "%%",
                "%z",
            ]
        );

        let mut entry = entry;
        entry.path = PathBuf::from("/share/applications/foo.desktop");
        let argv = launch_argv(&entry).unwrap();
        assert_eq!(
            argv,
            vec![
                "app",
                "--title=A B",
                "--path=/tmp/a b",
                "--icon",
                "foo-icon",
                "Foo App",
                "%",
            ]
        );
    }

    #[test]
    fn try_exec_checks_absolute_path_and_path_lookup() {
        let fixture = Fixture::new("tryexec");
        let home = fixture.base("home");
        let bin = fixture.base("bin");
        let tool = bin.join("tool");
        fs::write(&tool, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        let non_exec = bin.join("not-exec");
        fs::write(&non_exec, b"data").unwrap();

        let available_abs = format!(
            "[Desktop Entry]\nType=Application\nName=Abs\nExec=abs\nTryExec={}\n",
            tool.display()
        );
        fixture.text(&home, "abs.desktop", &available_abs);
        fixture.text(
            &home,
            "path.desktop",
            "[Desktop Entry]\nType=Application\nName=Path\nExec=path\nTryExec=tool\n",
        );
        fixture.text(
            &home,
            "missing.desktop",
            "[Desktop Entry]\nType=Application\nName=Missing\nExec=missing\nTryExec=missing-tool\n",
        );
        fixture.text(
            &home,
            "nonexec.desktop",
            "[Desktop Entry]\nType=Application\nName=NoExec\nExec=nonexec\nTryExec=not-exec\n",
        );

        let path_value = env::join_paths([bin.as_path()]).unwrap();
        let index = AppIndex::discover_from_with_env(
            &home,
            &[],
            Some(path_value.as_os_str()),
            &no_locales(),
        )
        .unwrap();
        let ids: Vec<&str> = index.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["abs.desktop", "path.desktop"]);
    }

    #[test]
    fn search_ranks_names_and_is_deterministic() {
        let fixture = Fixture::new("search");
        let home = fixture.base("home");
        fixture.text(
            &home,
            "z.desktop",
            &entry_text("Firefox Browser", "firefox"),
        );
        fixture.text(&home, "a.desktop", &entry_text("Browser", "browser"));
        fixture.text(&home, "b.desktop", &entry_text("FireFox", "firefox"));
        fixture.text(
            &home,
            "c.desktop",
            "[Desktop Entry]\nType=Application\nName=Notes\nComment=Browser history\nExec=notes\n",
        );
        let index = AppIndex::discover_from_with_env(&home, &[], None, &no_locales()).unwrap();

        assert_eq!(index.search("").len(), 4);
        assert_eq!(index.search("   ").len(), 4);

        let ids: Vec<&str> = index
            .search("FIREFOX")
            .iter()
            .map(|&i| index.entries[i].id.as_str())
            .collect();
        assert_eq!(ids, ["b.desktop", "z.desktop"]);

        let ids: Vec<&str> = index
            .search("browser")
            .iter()
            .map(|&i| index.entries[i].id.as_str())
            .collect();
        assert_eq!(ids, ["a.desktop", "z.desktop", "c.desktop"]);

        assert!(index
            .search("browser firefox")
            .contains(&index_of(&index, "z.desktop")));
        assert!(index.search("does-not-exist").is_empty());
    }

    #[test]
    fn query_is_never_shell_parsed() {
        let fixture = Fixture::new("injection");
        let home = fixture.base("home");
        fixture.text(&home, "safe.desktop", &entry_text("Calculator", "calc"));
        let index = AppIndex::discover_from_with_env(&home, &[], None, &no_locales()).unwrap();
        for query in ["; rm -rf /", "$(id)", "`id`", "calc && id", "']"] {
            assert!(index.search(query).is_empty(), "query matched: {query}");
        }
    }
}
