//! User theme discovery and validation (T5).
//!
//! A user theme is a JSON file in the themes folder: `{id, name, kind, colors}`. Only known
//! color tokens and plain CSS color values are accepted, so a theme file can never inject
//! arbitrary CSS into the webview. Invalid files are skipped and logged.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::{CoreError, CoreResult};
use crate::model::ThemeDef;
use crate::paths::AppPaths;
use crate::Core;

/// Color tokens a theme may set (without the leading "--"). Mirrors docs/ARCHITECTURE.md
/// plus the surface/border helpers the UI shell adds.
pub const COLOR_TOKENS: &[&str] = &[
    "bg",
    "bg-elevated",
    "bg-sunken",
    "bg-hover",
    "bg-active",
    "fg",
    "fg-muted",
    "fg-subtle",
    "border",
    "border-strong",
    "accent",
    "accent-fg",
    "accent-soft",
    "danger",
    "warning",
    "success",
    "selection",
    "grid-stripe",
    "grid-header",
    "syn-keyword",
    "syn-string",
    "syn-number",
    "syn-comment",
    "syn-function",
    "syn-operator",
    "syn-type",
];

pub struct ThemeService {
    pub themes_dir: PathBuf,
}

impl ThemeService {
    pub fn new(paths: &AppPaths) -> Self {
        ThemeService {
            themes_dir: paths.themes_dir.clone(),
        }
    }

    /// Reads every `*.json` file (sorted by name) and keeps the valid, unique themes.
    pub fn load_all(&self) -> CoreResult<Vec<ThemeDef>> {
        let entries = match std::fs::read_dir(&self.themes_dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();

        let mut themes: Vec<ThemeDef> = Vec::new();
        for path in files {
            match read_theme(&path) {
                Ok(theme) if themes.iter().any(|t| t.id == theme.id) => {
                    tracing::warn!(file = %path.display(), id = %theme.id, "duplicate theme id, skipped");
                }
                Ok(theme) => themes.push(theme),
                Err(reason) => {
                    tracing::warn!(file = %path.display(), %reason, "invalid theme file, skipped");
                }
            }
        }
        Ok(themes)
    }
}

fn read_theme(path: &Path) -> Result<ThemeDef, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let raw: ThemeDef = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    validate(raw)
}

/// Checks id, name, kind and colors; returns the theme with color keys normalized to "--name".
fn validate(raw: ThemeDef) -> Result<ThemeDef, String> {
    let id_ok = !raw.id.is_empty()
        && raw.id.len() <= 64
        && raw
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !id_ok {
        return Err(format!("invalid id {:?}", raw.id));
    }
    if raw.name.trim().is_empty() || raw.name.len() > 80 {
        return Err("name must be 1-80 characters".into());
    }
    if raw.kind != "dark" && raw.kind != "light" {
        return Err(format!("kind must be dark or light, got {:?}", raw.kind));
    }
    let mut colors = BTreeMap::new();
    for (key, value) in &raw.colors {
        let token = key.strip_prefix("--").unwrap_or(key);
        if !COLOR_TOKENS.contains(&token) {
            return Err(format!("unknown color token {key:?}"));
        }
        if !looks_like_css_color(value) {
            return Err(format!("value of {key:?} is not a CSS color: {value:?}"));
        }
        colors.insert(format!("--{token}"), value.trim().to_string());
    }
    Ok(ThemeDef { colors, ..raw })
}

/// Accepts #hex (3, 4, 6, 8 digits), rgb/hsl/oklch functions with plain arguments and "transparent".
fn looks_like_css_color(value: &str) -> bool {
    let v = value.trim();
    if v.eq_ignore_ascii_case("transparent") {
        return true;
    }
    if let Some(hex) = v.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    let lower = v.to_ascii_lowercase();
    ["rgb(", "rgba(", "hsl(", "hsla(", "oklch(", "oklab("]
        .iter()
        .any(|f| lower.starts_with(f))
        && lower.ends_with(')')
        && lower.matches('(').count() == 1
        && lower.matches(')').count() == 1
        && lower
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " .,%/+-()".contains(c))
}

impl Core {
    pub async fn list_user_themes(&self) -> CoreResult<Vec<ThemeDef>> {
        let service = ThemeService {
            themes_dir: self.themes.themes_dir.clone(),
        };
        tokio::task::spawn_blocking(move || service.load_all())
            .await
            .map_err(|e| CoreError::Other(e.to_string()))?
    }

    pub fn themes_dir(&self) -> String {
        self.themes.themes_dir.to_string_lossy().into_owned()
    }
}
