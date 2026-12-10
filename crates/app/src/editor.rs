//! Opening a note in the person's Markdown app. `xdg-open` starts an app that runs in a
//! terminal (`Terminal=true`, like `nvim.desktop`) with no terminal at all, so it runs unseen;
//! such an app is started inside a terminal here instead.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The command that runs the system's Markdown app in a terminal, or `None` when that app
/// doesn't need one (or there is no default), so the system opener can take it.
pub fn terminal_command(file: &Path) -> Result<Option<Command>, String> {
    let Some(entry) = default_entry() else {
        return Ok(None);
    };
    let Ok(text) = std::fs::read_to_string(&entry) else {
        return Ok(None);
    };
    if field(&text, "Terminal") != Some("true") {
        return Ok(None);
    }
    let Some(exec) = field(&text, "Exec") else {
        return Ok(None);
    };
    let mut argv: Vec<String> = exec
        .split_whitespace()
        .filter(|word| !word.starts_with('%'))
        .map(str::to_owned)
        .collect();
    argv.push(file.to_string_lossy().into_owned());

    let (terminal, flag) = terminal().ok_or_else(|| {
        format!(
            "{} runs in a terminal, and lode found none. Set $TERMINAL to yours.",
            entry.file_stem().unwrap_or_default().to_string_lossy()
        )
    })?;
    let mut command = Command::new(terminal);
    command.args(flag).args(argv);
    Ok(Some(command))
}

/// The desktop entry `xdg-mime` names for Markdown files.
fn default_entry() -> Option<PathBuf> {
    let out = Command::new("xdg-mime")
        .args(["query", "default", "text/markdown"])
        .output()
        .ok()?;
    let id = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    if id.is_empty() {
        return None;
    }
    data_dirs()
        .into_iter()
        .map(|dir| dir.join("applications").join(&id))
        .find(|path| path.is_file())
}

fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")));
    let rest = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter()
        .chain(rest.split(':').map(PathBuf::from))
        .collect()
}

/// A key's value in the `[Desktop Entry]` group.
fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim());
        }
    }
    None
}

/// `$TERMINAL`, else the first common terminal installed, with the flag that precedes the
/// command it runs.
fn terminal() -> Option<(String, &'static [&'static str])> {
    if let Some(term) = std::env::var("TERMINAL").ok().filter(|t| !t.is_empty()) {
        return Some((term, &["-e"]));
    }
    const KNOWN: [(&str, &[&str]); 7] = [
        ("xdg-terminal-exec", &[]),
        ("ghostty", &["-e"]),
        ("kitty", &[]),
        ("foot", &[]),
        ("alacritty", &["-e"]),
        ("wezterm", &["start", "--"]),
        ("konsole", &["-e"]),
    ];
    KNOWN
        .into_iter()
        .find(|(name, _)| on_path(name))
        .map(|(name, flag)| (name.to_owned(), flag))
}

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
}
