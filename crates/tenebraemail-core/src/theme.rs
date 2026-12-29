use crate::config::AppearanceConfig;
use crate::models::ThemeDefinition;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Returns all built-in curated themes (System/KDE native + 7 built-in light/dark palettes).
pub fn builtin_themes() -> Vec<ThemeDefinition> {
    vec![
        ThemeDefinition {
            id: "system".into(),
            name: "System (KDE / OS Native)".into(),
            source: "system".into(),
            is_dark: false,
            follow_system: true,
            window_bg: "#eff0f1".into(),
            view_bg: "#fcfcfc".into(),
            alternate_bg: "#f2f3f5".into(),
            sidebar_bg: "#e7e9ec".into(),
            text: "#232629".into(),
            muted_text: "#6c737a".into(),
            accent: "#3daee9".into(),
            accent_text: "#ffffff".into(),
            border: "#cfd4d9".into(),
            positive: "#27ae60".into(),
            warning: "#f67400".into(),
            negative: "#da4453".into(),
        },
        ThemeDefinition {
            id: "breeze_light".into(),
            name: "Breeze Light".into(),
            source: "builtin".into(),
            is_dark: false,
            follow_system: false,
            window_bg: "#eff0f1".into(),
            view_bg: "#ffffff".into(),
            alternate_bg: "#f5f6f7".into(),
            sidebar_bg: "#e9ebed".into(),
            text: "#232629".into(),
            muted_text: "#616870".into(),
            accent: "#3daee9".into(),
            accent_text: "#ffffff".into(),
            border: "#bdc3c7".into(),
            positive: "#27ae60".into(),
            warning: "#f67400".into(),
            negative: "#da4453".into(),
        },
        ThemeDefinition {
            id: "breeze_dark".into(),
            name: "Breeze Dark".into(),
            source: "builtin".into(),
            is_dark: true,
            follow_system: false,
            window_bg: "#2a2e32".into(),
            view_bg: "#1b1e20".into(),
            alternate_bg: "#232629".into(),
            sidebar_bg: "#202326".into(),
            text: "#fcfcfc".into(),
            muted_text: "#a1a9b1".into(),
            accent: "#3daee9".into(),
            accent_text: "#ffffff".into(),
            border: "#444a50".into(),
            positive: "#27ae60".into(),
            warning: "#f67400".into(),
            negative: "#da4453".into(),
        },
        ThemeDefinition {
            id: "tenebrae_obsidian".into(),
            name: "Tenebrae Obsidian".into(),
            source: "builtin".into(),
            is_dark: true,
            follow_system: false,
            window_bg: "#14131a".into(),
            view_bg: "#0f0e14".into(),
            alternate_bg: "#1b1924".into(),
            sidebar_bg: "#121118".into(),
            text: "#eceaf6".into(),
            muted_text: "#9892b0".into(),
            accent: "#8b6eff".into(),
            accent_text: "#ffffff".into(),
            border: "#2d2a3d".into(),
            positive: "#38c987".into(),
            warning: "#f0a442".into(),
            negative: "#f05c72".into(),
        },
        ThemeDefinition {
            id: "nord".into(),
            name: "Nord".into(),
            source: "builtin".into(),
            is_dark: true,
            follow_system: false,
            window_bg: "#2e3440".into(),
            view_bg: "#242933".into(),
            alternate_bg: "#3b4252".into(),
            sidebar_bg: "#292e39".into(),
            text: "#eceff4".into(),
            muted_text: "#9aa5b8".into(),
            accent: "#88c0d0".into(),
            accent_text: "#1c2028".into(),
            border: "#434c5e".into(),
            positive: "#a3be8c".into(),
            warning: "#ebcb8b".into(),
            negative: "#bf616a".into(),
        },
        ThemeDefinition {
            id: "catppuccin_mocha".into(),
            name: "Catppuccin Mocha".into(),
            source: "builtin".into(),
            is_dark: true,
            follow_system: false,
            window_bg: "#1e1e2e".into(),
            view_bg: "#181825".into(),
            alternate_bg: "#252537".into(),
            sidebar_bg: "#151521".into(),
            text: "#cdd6f4".into(),
            muted_text: "#9399b2".into(),
            accent: "#cba6f7".into(),
            accent_text: "#11111b".into(),
            border: "#313244".into(),
            positive: "#a6e3a1".into(),
            warning: "#fab387".into(),
            negative: "#f38ba8".into(),
        },
        ThemeDefinition {
            id: "solarized_light".into(),
            name: "Solarized Light".into(),
            source: "builtin".into(),
            is_dark: false,
            follow_system: false,
            window_bg: "#eee8d5".into(),
            view_bg: "#fdf6e3".into(),
            alternate_bg: "#f5efdc".into(),
            sidebar_bg: "#e6dfc9".into(),
            text: "#354a50".into(),
            muted_text: "#657b83".into(),
            accent: "#268bd2".into(),
            accent_text: "#ffffff".into(),
            border: "#d3cbb7".into(),
            positive: "#859900".into(),
            warning: "#cb4b16".into(),
            negative: "#dc322f".into(),
        },
        ThemeDefinition {
            id: "high_contrast".into(),
            name: "High Contrast Dark".into(),
            source: "builtin".into(),
            is_dark: true,
            follow_system: false,
            window_bg: "#000000".into(),
            view_bg: "#000000".into(),
            alternate_bg: "#121212".into(),
            sidebar_bg: "#080808".into(),
            text: "#ffffff".into(),
            muted_text: "#d4d4d4".into(),
            accent: "#ffd400".into(),
            accent_text: "#000000".into(),
            border: "#ffffff".into(),
            positive: "#00ff7f".into(),
            warning: "#ffb300".into(),
            negative: "#ff4d6d".into(),
        },
    ]
}

/// Discovers all available themes:
/// 1. Built-in themes (including System / KDE Native)
/// 2. User custom `.toml` / `.json` themes inside `<config_dir>/themes/`
/// 3. Installed KDE Plasma `.colors` color schemes on Linux & Windows (KDE Craft)
pub fn list_all_themes(custom_themes_dir: &Path) -> Vec<ThemeDefinition> {
    let mut themes = builtin_themes();

    // Load user custom themes (.toml / .json)
    if let Ok(entries) = fs::read_dir(custom_themes_dir) {
        let mut custom = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(theme) = load_custom_theme_file(&path) {
                custom.push(theme);
            }
        }
        custom.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        themes.extend(custom);
    }

    // Load system/user KDE Plasma `.colors` color schemes
    let mut kde_schemes = discover_kde_color_schemes();
    kde_schemes.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    let mut seen_ids: std::collections::HashSet<String> =
        themes.iter().map(|t| t.id.clone()).collect();
    for t in kde_schemes {
        if seen_ids.insert(t.id.clone()) {
            themes.push(t);
        }
    }

    themes
}

/// Resolves the active `ThemeDefinition` for `appearance`, applying any custom accent override.
pub fn resolve_active_theme(
    custom_themes_dir: &Path,
    appearance: &AppearanceConfig,
) -> ThemeDefinition {
    let all = list_all_themes(custom_themes_dir);
    let mut theme = all
        .into_iter()
        .find(|t| t.id == appearance.theme_id)
        .unwrap_or_else(|| builtin_themes().remove(0));

    if let Some(ref custom_accent) = appearance.custom_accent_color {
        let trimmed = custom_accent.trim();
        if is_valid_hex_color(trimmed) {
            theme.accent = trimmed.to_string();
            theme.accent_text = contrasting_text_for_hex(trimmed).to_string();
            // If user explicitly picked a custom accent while on system theme, still keep follow_system
            // flag so QML knows whether to override only accent or the full palette.
        }
    }

    theme
}

fn load_custom_theme_file(path: &Path) -> Option<ThemeDefinition> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let content = fs::read_to_string(path).ok()?;
    let stem = path.file_stem()?.to_str()?.to_string();

    let mut theme: ThemeDefinition = match ext.as_str() {
        "toml" => toml::from_str(&content).ok()?,
        "json" => serde_json::from_str(&content).ok()?,
        "colors" => parse_kde_colors_file(&content, &stem)?,
        _ => return None,
    };
    if !theme.id.starts_with("custom:") {
        theme.id = format!("custom:{stem}");
    }
    theme.source = "custom".into();
    theme.follow_system = false;
    Some(theme)
}

fn discover_kde_color_schemes() -> Vec<ThemeDefinition> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".local/share/color-schemes"));
        }
        dirs.push(PathBuf::from("/usr/share/color-schemes"));
        dirs.push(PathBuf::from("/usr/local/share/color-schemes"));
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(appdata).join("color-schemes"));
        }
        dirs.push(PathBuf::from(r"C:\CraftRoot\bin\data\color-schemes"));
    }

    let mut found = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("colors") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Ok(content) = fs::read_to_string(&path) {
                if let Some(theme) = parse_kde_colors_file(&content, stem) {
                    found.push(theme);
                }
            }
        }
    }
    found
}

/// Parses a standard KDE Plasma `.colors` INI file into a `ThemeDefinition`.
pub fn parse_kde_colors_file(content: &str, file_stem: &str) -> Option<ThemeDefinition> {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current_section = String::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            current_section = line[1..line.len() - 1].trim().to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            sections
                .entry(current_section.clone())
                .or_default()
                .insert(k.trim().to_string(), v.trim().to_string());
        }
    }

    let get_color = |sec: &str, key: &str| -> Option<String> {
        sections.get(sec)?.get(key).and_then(|v| kde_rgb_to_hex(v))
    };

    let window_bg = get_color("Colors:Window", "BackgroundNormal")?;
    let view_bg = get_color("Colors:View", "BackgroundNormal").unwrap_or_else(|| window_bg.clone());
    let alternate_bg =
        get_color("Colors:View", "BackgroundAlternate").unwrap_or_else(|| window_bg.clone());
    let sidebar_bg = get_color("Colors:Window", "BackgroundAlternate")
        .unwrap_or_else(|| window_bg.clone());
    let text = get_color("Colors:View", "ForegroundNormal")
        .or_else(|| get_color("Colors:Window", "ForegroundNormal"))?;
    let muted_text = get_color("Colors:View", "ForegroundInactive")
        .or_else(|| get_color("Colors:Window", "ForegroundInactive"))
        .unwrap_or_else(|| text.clone());
    let accent = get_color("Colors:Selection", "BackgroundNormal")
        .unwrap_or_else(|| "#3daee9".to_string());
    let accent_text = get_color("Colors:Selection", "ForegroundNormal")
        .unwrap_or_else(|| contrasting_text_for_hex(&accent).to_string());
    let positive = get_color("Colors:View", "ForegroundPositive")
        .unwrap_or_else(|| "#27ae60".to_string());
    let warning = get_color("Colors:View", "ForegroundNeutral")
        .unwrap_or_else(|| "#f67400".to_string());
    let negative = get_color("Colors:View", "ForegroundNegative")
        .unwrap_or_else(|| "#da4453".to_string());

    let name = sections
        .get("General")
        .and_then(|g| g.get("Name"))
        .cloned()
        .unwrap_or_else(|| file_stem.to_string());

    let is_dark = hex_luminance(&view_bg) < 0.5;
    let border = if is_dark {
        "#484f58".to_string()
    } else {
        "#c8ced4".to_string()
    };

    Some(ThemeDefinition {
        id: format!("kde:{file_stem}"),
        name: format!("{name} (KDE)"),
        source: "kde".into(),
        is_dark,
        follow_system: false,
        window_bg,
        view_bg,
        alternate_bg,
        sidebar_bg,
        text,
        muted_text,
        accent,
        accent_text,
        border,
        positive,
        warning,
        negative,
    })
}

fn kde_rgb_to_hex(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('#') && is_valid_hex_color(trimmed) {
        return Some(trimmed.to_string());
    }
    let parts: Vec<u8> = trimmed
        .split(',')
        .take(3)
        .filter_map(|p| p.trim().parse::<u8>().ok())
        .collect();
    if parts.len() == 3 {
        Some(format!("#{:02x}{:02x}{:02x}", parts[0], parts[1], parts[2]))
    } else {
        None
    }
}

pub fn is_valid_hex_color(s: &str) -> bool {
    let bytes = s.as_bytes();
    (bytes.len() == 7 || bytes.len() == 9)
        && bytes[0] == b'#'
        && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

fn hex_luminance(hex: &str) -> f32 {
    if hex.len() < 7 || !hex.starts_with('#') {
        return 0.5;
    }
    let r = u8::from_str_radix(&hex[1..3], 16).unwrap_or(128) as f32 / 255.0;
    let g = u8::from_str_radix(&hex[3..5], 16).unwrap_or(128) as f32 / 255.0;
    let b = u8::from_str_radix(&hex[5..7], 16).unwrap_or(128) as f32 / 255.0;
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrasting_text_for_hex(hex: &str) -> &'static str {
    if hex_luminance(hex) > 0.58 {
        "#111111"
    } else {
        "#ffffff"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kde_colors_scheme() {
        let sample = r#"
[General]
Name=Breeze Twilight

[Colors:Window]
BackgroundNormal=42,46,50
ForegroundNormal=252,252,252

[Colors:View]
BackgroundNormal=27,30,32
BackgroundAlternate=35,38,41
ForegroundNormal=252,252,252
ForegroundInactive=161,169,177

[Colors:Selection]
BackgroundNormal=61,174,233
ForegroundNormal=255,255,255
"#;
        let parsed = parse_kde_colors_file(sample, "BreezeTwilight").unwrap();
        assert_eq!(parsed.id, "kde:BreezeTwilight");
        assert!(parsed.is_dark);
        assert_eq!(parsed.window_bg, "#2a2e32");
        assert_eq!(parsed.accent, "#3daee9");
    }

    #[test]
    fn custom_toml_theme_loads_and_accent_override_applies() {
        let tmp = tempfile::tempdir().unwrap();
        let toml_theme = r##"
id = "custom:midnight"
name = "Midnight Mint"
source = "custom"
is_dark = true
window_bg = "#101518"
view_bg = "#0c1012"
alternate_bg = "#182024"
sidebar_bg = "#0e1316"
text = "#eef6f6"
muted_text = "#8aa0a6"
accent = "#2de1c2"
accent_text = "#0a1012"
border = "#243238"
positive = "#27ae60"
warning = "#f67400"
negative = "#da4453"
"##;
        fs::write(tmp.path().join("midnight.toml"), toml_theme).unwrap();

        let all = list_all_themes(tmp.path());
        assert!(all.iter().any(|t| t.id == "custom:midnight"));

        let cfg = AppearanceConfig {
            theme_id: "custom:midnight".into(),
            custom_accent_color: Some("#ff5588".into()),
            ..Default::default()
        };
        let active = resolve_active_theme(tmp.path(), &cfg);
        assert_eq!(active.accent, "#ff5588");
    }
}
