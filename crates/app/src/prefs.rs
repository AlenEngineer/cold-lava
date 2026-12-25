//! App-level preferences stored in `$XDG_CONFIG_HOME/org.lode.desktop/settings.json` (via
//! Tauri's `app_config_dir`), and XDG default folder resolution for new mines.
//!
//! These are personal to this machine and desktop app — mine-specific settings (`inbox`, `date`)
//! live in the mine's own `.lode.toml` instead.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const SETTINGS_FILE: &str = "settings.json";
const MAX_RECENT: usize = 8;

/// One of the values a setting can be: `id` as the settings file holds it, `name` as the UI
/// shows it.
#[derive(Serialize)]
pub struct NamedChoice {
    pub id: &'static str,
    pub name: &'static str,
}

const fn choice(id: &'static str, name: &'static str) -> NamedChoice {
    NamedChoice { id, name }
}

const THEMES: &[NamedChoice] = &[
    choice("system", "System"),
    choice("light", "Light"),
    choice("dark", "Dark"),
];
/// The app's views, in the sidebar's order.
const VIEWS: &[NamedChoice] = &[
    choice("agenda", "Agenda"),
    choice("day", "Day"),
    choice("notes", "Notes"),
    choice("query", "Query"),
    choice("history", "History"),
    choice("map", "Map"),
];

/// Whether `id` is one of `choices`.
fn offered(choices: &[NamedChoice], id: &str) -> bool {
    choices.iter().any(|choice| choice.id == id)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// "system", "light", or "dark".
    pub theme: String,
    /// Landing view when a mine opens.
    pub start_view: String,
    /// Whether Agenda starts with unstarted tasks visible.
    pub show_unstarted: bool,
    /// Default parent folder for new mines; `None` uses the XDG Documents directory.
    pub mines_dir: Option<String>,
    /// Recently opened mines, most recent first.
    pub recent: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            start_view: "agenda".into(),
            show_unstarted: false,
            mines_dir: None,
            recent: Vec::new(),
        }
    }
}

/// What the UI reads and receives after saving app settings.
#[derive(Serialize)]
pub struct AppSettingsView {
    pub settings: AppSettings,
    /// The themes `settings.theme` can be, for Settings to offer.
    pub themes: &'static [NamedChoice],
    /// The app's views, for the sidebar to list and Settings to offer as `settings.start_view`.
    pub views: &'static [NamedChoice],
    /// XDG Documents directory (e.g. `~/Documents`), used when `settings.mines_dir` is unset.
    pub xdg_mines_dir: String,
    /// Where app settings are saved on disk, shortened with `~` when under `$HOME`.
    pub config_path: String,
    /// Why the settings file couldn't be read, when it couldn't: `settings` are then the defaults,
    /// and lode leaves the file as it is until the person saves in Settings.
    pub unreadable: Option<String>,
}

/// The app's settings, or the defaults and why when they can't be read: settings that can't be
/// read never keep the window from opening.
pub fn load(app: &AppHandle) -> AppSettingsView {
    let file = settings_file(app);
    let (settings, unreadable) = match file.as_deref().map_err(String::from).and_then(read) {
        Ok(settings) => (settings, None),
        Err(why) => (AppSettings::default(), Some(why)),
    };
    // No settings folder, which only a machine with no home has, leaves no path to show.
    let config_path = file.map(|file| tilde(app, &file)).unwrap_or_default();
    view(app, settings, config_path, unreadable)
}

/// The settings in `file`, the defaults when there is none yet; else why it can't be read.
fn read(file: &Path) -> Result<AppSettings, String> {
    let mut settings = match fs::read_to_string(file) {
        Ok(text) => serde_json::from_str::<AppSettings>(&text)
            .map_err(|e| format!("{} isn't settings lode can read: {e}", file.display()))?,
        Err(e) if e.kind() == ErrorKind::NotFound => AppSettings::default(),
        Err(e) => return Err(format!("Can't read {}: {e}", file.display())),
    };
    normalize(&mut settings);
    Ok(settings)
}

pub fn save(app: &AppHandle, mut next: AppSettings) -> Result<AppSettingsView, String> {
    if !offered(THEMES, &next.theme) {
        return Err(format!("Unknown theme {:?}.", next.theme));
    }
    if !offered(VIEWS, &next.start_view) {
        return Err(format!("Unknown start view {:?}.", next.start_view));
    }
    next.mines_dir = next
        .mines_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let file = settings_file(app)?;
    // Keep the recent list on disk, so a save from a window that read none never wipes it. A file
    // that can't be read has none to keep: saving from Settings is the person replacing it.
    if next.recent.is_empty()
        && let Ok(existing) = read(&file)
    {
        next.recent = existing.recent;
    }
    write_file(&file, &next)?;
    Ok(view(app, next, tilde(app, &file), None))
}

/// The mine opened last, to open at start: the first of the recent mines, when the settings can
/// be read and list one.
pub fn last_opened(app: &AppHandle) -> Option<String> {
    let file = settings_file(app).ok()?;
    read(&file).ok()?.recent.into_iter().next()
}

/// Records `root` at the top of the recent mines list, the first of which opens at start. `Err`,
/// writing nothing, when the settings file can't be read, so an unreadable one is never replaced
/// behind the person's back; the app then says it won't reopen the mine.
pub fn record_recent(app: &AppHandle, root: &Path) -> Result<(), String> {
    let file = settings_file(app)?;
    let mut settings = read(&file)?;
    let path = tilde(app, root);
    settings.recent.retain(|p| p != &path);
    settings.recent.insert(0, path);
    settings.recent.truncate(MAX_RECENT);
    write_file(&file, &settings)
}

/// XDG Documents directory (reads `XDG_DOCUMENTS_DIR` via Tauri/dirs), falling back to
/// `~/Documents` and then `~`.
pub fn xdg_mines_dir(app: &AppHandle) -> String {
    let dir = app
        .path()
        .document_dir()
        .ok()
        .or_else(|| app.path().home_dir().ok().map(|h| h.join("Documents")))
        .or_else(|| app.path().home_dir().ok());
    match dir {
        Some(path) => tilde(app, &path),
        None => "~/Documents".into(),
    }
}

/// Shortens `path` with `~` when it lies inside the user's home directory.
pub fn tilde(app: &AppHandle, path: &Path) -> String {
    if let Ok(home) = app.path().home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

/// Expands a leading `~` to the user's home directory without requiring the path to exist.
pub fn expand_tilde(app: &AppHandle, typed: &str) -> Result<PathBuf, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err("Type a folder path first.".into());
    }
    match typed.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            let home = app.path().home_dir().map_err(|e| e.to_string())?;
            Ok(home.join(rest.trim_start_matches('/')))
        }
        _ => Ok(PathBuf::from(typed)),
    }
}

/// Puts back the default for a theme or start view lode doesn't have, as a hand-edited file may
/// name.
fn normalize(settings: &mut AppSettings) {
    let defaults = AppSettings::default();
    if !offered(THEMES, &settings.theme) {
        settings.theme = defaults.theme;
    }
    if !offered(VIEWS, &settings.start_view) {
        settings.start_view = defaults.start_view;
    }
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("lode has no settings folder: {e}"))?;
    Ok(dir.join(SETTINGS_FILE))
}

/// Writes `settings` to `file` whole: staged beside it, then renamed over it, so a reader (the
/// amane bar watches this file for the mine to show) never sees it half written.
fn write_file(file: &Path, settings: &AppSettings) -> Result<(), String> {
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Can't encode settings: {e}"))?;
    let staged = file.with_extension("json.tmp");
    file.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&staged, json.as_bytes()))
        .and_then(|()| fs::rename(&staged, file))
        .map_err(|e| format!("Can't save {}: {e}", file.display()))
}

fn view(
    app: &AppHandle,
    settings: AppSettings,
    config_path: String,
    unreadable: Option<String>,
) -> AppSettingsView {
    AppSettingsView {
        settings,
        themes: THEMES,
        views: VIEWS,
        xdg_mines_dir: xdg_mines_dir(app),
        config_path,
        unreadable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The harness answers `app_settings` with harness/app-settings.json, a first start's view, so
    /// the UI it drives must get from it the settings, themes and views this file gives.
    #[test]
    fn the_harness_answers_app_settings_as_a_first_start() {
        let harness: serde_json::Value =
            serde_json::from_str(include_str!("../../../harness/app-settings.json"))
                .expect("harness/app-settings.json is JSON");
        // Where the folders are is the machine's to say, so the harness's own stand.
        let folder = |key: &str| harness[key].as_str().unwrap_or_default().to_owned();
        let first = AppSettingsView {
            settings: AppSettings::default(),
            themes: THEMES,
            views: VIEWS,
            xdg_mines_dir: folder("xdg_mines_dir"),
            config_path: folder("config_path"),
            unreadable: None,
        };
        assert_eq!(
            serde_json::to_value(first).expect("a view is JSON"),
            harness
        );
    }
}
