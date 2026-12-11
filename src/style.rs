//! Style file: a built-in or user theme, with the user's overrides on top.
//!
//! Layers, lowest first: `moss` (has every key) <- chosen theme <- style.toml.
//! Every error names the setting and, when it comes from the user's file,
//! the line, so a person or an AI agent can fix it without guessing.

use std::fs;
use std::path::{Path, PathBuf};

use ratatui::style::Color;
use ratatui::widgets::BorderType;
use serde::Deserialize;
use toml::{Table, Value};

pub const DEFAULT_THEME: &str = "moss";
pub const TEMPLATE: &str = include_str!("../assets/style.toml");

pub const BUILTIN_THEMES: &[(&str, &str)] = &[
    ("moss", include_str!("../themes/moss.toml")),
    ("amber", include_str!("../themes/amber.toml")),
    ("mono", include_str!("../themes/mono.toml")),
    ("gruvbox", include_str!("../themes/gruvbox.toml")),
    ("catppuccin", include_str!("../themes/catppuccin.toml")),
    ("terminal", include_str!("../themes/terminal.toml")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto,
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeMode {
    Remaining,
    Elapsed,
    Both,
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub theme: String,
    pub source: String,
    pub background: Color,
    pub title: Color,
    pub artist: Color,
    pub dim: Color,
    pub bar_done: Color,
    pub bar_left: Color,
    pub cover_empty: Color,
    pub border: Color,
    pub border_focused: Color,
    pub mode: Mode,
    /// None = no border
    pub border_type: Option<BorderType>,
    /// top, right, bottom, left
    pub padding: [u16; 4],
    pub gap: u16,
    pub cover_show: bool,
    pub max_pixels: u16,
    pub dim_paused: bool,
    pub grayscale: bool,
    pub bar_done_char: String,
    pub bar_left_char: String,
    pub time: TimeMode,
    pub playing: String,
    pub paused: String,
}

// Raw shape of a merged style table. Values are checked in `resolve`.
#[derive(Deserialize)]
struct Raw {
    source: String,
    colors: RawColors,
    layout: RawLayout,
    cover: RawCover,
    bar: RawBar,
    symbols: RawSymbols,
}

#[derive(Deserialize)]
struct RawColors {
    background: String,
    title: String,
    artist: String,
    dim: String,
    bar_done: String,
    bar_left: String,
    cover_empty: String,
    border: String,
    border_focused: String,
}

#[derive(Deserialize)]
struct RawLayout {
    mode: String,
    border: String,
    padding: Vec<i64>,
    gap: i64,
}

#[derive(Deserialize)]
struct RawCover {
    show: bool,
    max_pixels: i64,
    dim_paused: bool,
    grayscale: bool,
}

#[derive(Deserialize)]
struct RawBar {
    done: String,
    left: String,
    time: String,
}

#[derive(Deserialize)]
struct RawSymbols {
    playing: String,
    paused: String,
}

/// Where the style file lives unless `--style` says otherwise.
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("nowplay").join("style.toml")
}

/// Folder for the user's own themes, next to the style file.
pub fn user_themes_dir(style_path: &Path) -> PathBuf {
    style_path
        .parent()
        .map(|p| p.join("themes"))
        .unwrap_or_else(|| PathBuf::from("themes"))
}

/// Creates the style file from the template if it does not exist yet.
pub fn ensure_file(path: &Path) -> std::io::Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
        fs::create_dir_all(dir.join("themes"))?;
    }
    fs::write(path, TEMPLATE)?;
    Ok(true)
}

/// Built-in themes first, then the user's own (`themes/*.toml`), sorted.
pub fn theme_names(style_path: &Path) -> Vec<String> {
    let mut names: Vec<String> = BUILTIN_THEMES.iter().map(|(n, _)| n.to_string()).collect();
    let mut own = Vec::new();
    if let Ok(dir) = fs::read_dir(user_themes_dir(style_path)) {
        for e in dir.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "toml") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if !names.iter().any(|n| n == stem) {
                        own.push(stem.to_string());
                    }
                }
            }
        }
    }
    own.sort();
    names.extend(own);
    names
}

fn theme_text(name: &str, style_path: &Path) -> Result<String, String> {
    let own = user_themes_dir(style_path).join(format!("{name}.toml"));
    if own.exists() {
        return fs::read_to_string(&own).map_err(|e| format!("cannot read {}: {e}", own.display()));
    }
    BUILTIN_THEMES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, t)| t.to_string())
        .ok_or_else(|| {
            format!(
                "theme \"{name}\" does not exist (themes: {})",
                theme_names(style_path).join(", ")
            )
        })
}

fn base_table() -> Table {
    BUILTIN_THEMES[0].1.parse::<Table>().expect("moss theme parses")
}

/// Loads the style file. A missing file means the default theme.
pub fn load(path: &Path) -> Result<Style, String> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    from_text(&text, path)
}

/// Builds the style from the text of a style file. `path` is used to find user themes.
pub fn from_text(text: &str, path: &Path) -> Result<Style, String> {
    let file = file_name(path);
    let user = parse_table(text, &file)?;

    let theme = match user.get("theme") {
        None => DEFAULT_THEME.to_string(),
        Some(Value::String(s)) => s.trim().to_string(),
        Some(_) => return Err(at(text, &file, None, "theme", "theme must be text, e.g. theme = \"moss\"")),
    };

    // The theme on its own must be valid, so its mistakes point at the theme file.
    let own = user_themes_dir(path).join(format!("{theme}.toml"));
    let theme_label = if own.exists() { format!("themes\\{theme}.toml") } else { format!("theme \"{theme}\"") };
    let theme_src = theme_text(&theme, path)?;
    let theme_tab = parse_table(&theme_src, &theme_label)?;
    let mut merged = base_table();
    check_keys(&theme_tab, &merged, None, &theme_src, &theme_label)?;
    merge(&mut merged, theme_tab);
    resolve(theme.clone(), merged.clone(), &theme_src, &theme_label)?;

    let mut user_rest = user.clone();
    user_rest.remove("theme");
    check_keys(&user_rest, &merged, None, text, &file)?;
    merge(&mut merged, user_rest);
    resolve(theme, merged, text, &file)
}

fn parse_table(text: &str, label: &str) -> Result<Table, String> {
    text.parse().map_err(|e: toml::de::Error| {
        let line = e
            .span()
            .map(|s| text[..s.start.min(text.len())].lines().count().max(1));
        match line {
            Some(l) => format!("{label} line {l}: {}", e.message().trim()),
            None => format!("{label}: {}", e.message().trim()),
        }
    })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("style.toml")
        .to_string()
}

/// Every key must exist in the base theme with the same kind of value.
fn check_keys(
    t: &Table,
    base: &Table,
    section: Option<&str>,
    text: &str,
    file: &str,
) -> Result<(), String> {
    for (k, v) in t {
        let name = match section {
            Some(s) => format!("{s}.{k}"),
            None => k.clone(),
        };
        let Some(b) = base.get(k) else {
            let msg = format!("{name} is not a known setting (typo?)");
            return Err(at(text, file, section, k, &msg));
        };
        match (v, b) {
            (Value::Table(vt), Value::Table(bt)) => check_keys(vt, bt, Some(k), text, file)?,
            _ if v.type_str() != b.type_str() => {
                let msg = format!(
                    "{name} must be {} like {}, not {}",
                    article(b.type_str()),
                    b,
                    v.type_str()
                );
                return Err(at(text, file, section, k, &msg));
            }
            _ => {}
        }
    }
    Ok(())
}

fn article(kind: &str) -> String {
    match kind {
        "integer" | "array" => format!("an {kind}"),
        "boolean" => "true or false".to_string(),
        other => format!("a {other}"),
    }
}

fn merge(into: &mut Table, from: Table) {
    for (k, v) in from {
        match (into.get_mut(&k), v) {
            (Some(Value::Table(a)), Value::Table(b)) => merge(a, b),
            (_, v) => {
                into.insert(k, v);
            }
        }
    }
}

/// "style.toml line N: message", or just "style.toml: message" when the line is unknown.
fn at(text: &str, file: &str, section: Option<&str>, key: &str, msg: &str) -> String {
    match line_of(text, section, key) {
        Some(l) => format!("{file} line {l}: {msg}"),
        None => format!("{file}: {msg}"),
    }
}

/// 1-based line of `key = ...` inside `[section]` (or before any section).
pub fn line_of(text: &str, section: Option<&str>, key: &str) -> Option<usize> {
    let mut current: Option<String> = None;
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.starts_with('[') {
            current = Some(line.trim_matches(|c| c == '[' || c == ']').trim().to_string());
            continue;
        }
        if current.as_deref() != section {
            continue;
        }
        if let Some(rest) = line.strip_prefix(key) {
            if rest.trim_start().starts_with('=') {
                return Some(i + 1);
            }
        }
    }
    None
}

fn resolve(theme: String, t: Table, text: &str, file: &str) -> Result<Style, String> {
    let raw: Raw = Value::Table(t)
        .try_into()
        .map_err(|e: toml::de::Error| format!("{file}: {}", e.message().trim()))?;
    let err = |section: &str, key: &str, msg: String| at(text, file, Some(section), key, &msg);

    let color = |key: &str, v: &str| -> Result<Color, String> {
        parse_color(v).ok_or_else(|| {
            err(
                "colors",
                key,
                format!("colors.{key}: \"{v}\" is not a color (use \"#rrggbb\", an ANSI name like \"green\", or \"terminal\")"),
            )
        })
    };
    let c = &raw.colors;

    let mode = match raw.layout.mode.as_str() {
        "auto" => Mode::Auto,
        "vertical" => Mode::Vertical,
        "horizontal" => Mode::Horizontal,
        v => return Err(err("layout", "mode", format!("layout.mode: \"{v}\" must be auto, vertical or horizontal"))),
    };
    let border_type = match raw.layout.border.as_str() {
        "none" => None,
        "plain" => Some(BorderType::Plain),
        "rounded" => Some(BorderType::Rounded),
        "double" => Some(BorderType::Double),
        "thick" => Some(BorderType::Thick),
        v => {
            return Err(err(
                "layout",
                "border",
                format!("layout.border: \"{v}\" must be none, plain, rounded, double or thick"),
            ))
        }
    };
    if raw.layout.padding.len() != 4 || raw.layout.padding.iter().any(|&p| !(0..=20).contains(&p)) {
        return Err(err(
            "layout",
            "padding",
            "layout.padding: needs 4 numbers from 0 to 20: [top, right, bottom, left]".into(),
        ));
    }
    let p = &raw.layout.padding;
    if !(0..=10).contains(&raw.layout.gap) {
        return Err(err("layout", "gap", "layout.gap: must be from 0 to 10".into()));
    }
    if !(4..=512).contains(&raw.cover.max_pixels) {
        return Err(err("cover", "max_pixels", "cover.max_pixels: must be from 4 to 512".into()));
    }
    let time = match raw.bar.time.as_str() {
        "remaining" => TimeMode::Remaining,
        "elapsed" => TimeMode::Elapsed,
        "both" => TimeMode::Both,
        "none" => TimeMode::None,
        v => {
            return Err(err(
                "bar",
                "time",
                format!("bar.time: \"{v}\" must be remaining, elapsed, both or none"),
            ))
        }
    };
    for (key, v) in [("done", &raw.bar.done), ("left", &raw.bar.left)] {
        if unicode_width::UnicodeWidthStr::width(v.as_str()) != 1 {
            return Err(err("bar", key, format!("bar.{key}: needs exactly one character, got \"{v}\"")));
        }
    }

    Ok(Style {
        theme,
        source: raw.source.trim().to_string(),
        background: color("background", &c.background)?,
        title: color("title", &c.title)?,
        artist: color("artist", &c.artist)?,
        dim: color("dim", &c.dim)?,
        bar_done: color("bar_done", &c.bar_done)?,
        bar_left: color("bar_left", &c.bar_left)?,
        cover_empty: color("cover_empty", &c.cover_empty)?,
        border: color("border", &c.border)?,
        border_focused: color("border_focused", &c.border_focused)?,
        mode,
        border_type,
        padding: [p[0] as u16, p[1] as u16, p[2] as u16, p[3] as u16],
        gap: raw.layout.gap as u16,
        cover_show: raw.cover.show,
        max_pixels: raw.cover.max_pixels as u16,
        dim_paused: raw.cover.dim_paused,
        grayscale: raw.cover.grayscale,
        bar_done_char: raw.bar.done,
        bar_left_char: raw.bar.left,
        time,
        playing: raw.symbols.playing,
        paused: raw.symbols.paused,
    })
}

/// "#rrggbb", "#rgb", an ANSI color name, or "terminal".
pub fn parse_color(s: &str) -> Option<Color> {
    let s = s.trim().to_ascii_lowercase();
    if let Some(hex) = s.strip_prefix('#') {
        let full = match hex.len() {
            6 => hex.to_string(),
            3 => hex.chars().flat_map(|c| [c, c]).collect(),
            _ => return None,
        };
        let v = u32::from_str_radix(&full, 16).ok()?;
        return Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
    }
    Some(match s.replace('_', "-").as_str() {
        "terminal" | "default" | "none" => Color::Reset,
        "black" => Color::Black,
        "red" => Color::Red,
        "green" => Color::Green,
        "yellow" => Color::Yellow,
        "blue" => Color::Blue,
        "magenta" => Color::Magenta,
        "cyan" => Color::Cyan,
        "white" => Color::Gray,
        "bright-black" | "gray" | "grey" => Color::DarkGray,
        "bright-red" => Color::LightRed,
        "bright-green" => Color::LightGreen,
        "bright-yellow" => Color::LightYellow,
        "bright-blue" => Color::LightBlue,
        "bright-magenta" => Color::LightMagenta,
        "bright-cyan" => Color::LightCyan,
        "bright-white" => Color::White,
        _ => return None,
    })
}

/// Sets `theme = "<name>"` in the style file, keeping everything else as it is.
pub fn set_theme(path: &Path, name: &str) -> Result<(), String> {
    if !theme_names(path).iter().any(|n| n == name) {
        return Err(format!(
            "theme \"{name}\" does not exist (themes: {})",
            theme_names(path).join(", ")
        ));
    }
    ensure_file(path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    let text = fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let new = with_theme(&text, name);
    fs::write(path, new).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The text with its top-level `theme = ...` line replaced (or added at the top).
pub fn with_theme(text: &str, name: &str) -> String {
    let wanted = format!("theme = \"{name}\"");
    let mut out = Vec::new();
    let mut done = false;
    let mut in_section = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = true;
        }
        if !done && !in_section {
            if let Some(rest) = t.strip_prefix("theme") {
                if rest.trim_start().starts_with('=') {
                    out.push(wanted.clone());
                    done = true;
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }
    if !done {
        // after the leading comment block
        let at = out
            .iter()
            .position(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
            .unwrap_or(out.len());
        out.insert(at, wanted);
        if at + 1 < out.len() && !out[at + 1].trim().is_empty() {
            out.insert(at + 1, String::new());
        }
    }
    let mut s = out.join("\n");
    if text.ends_with('\n') || !done {
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> PathBuf {
        PathBuf::from("Z:/nowhere/style.toml")
    }

    #[test]
    fn every_builtin_theme_loads() {
        for (name, _) in BUILTIN_THEMES {
            let s = from_text(&format!("theme = \"{name}\""), &p()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(s.theme, *name);
        }
    }

    #[test]
    fn template_loads_as_moss() {
        let s = from_text(TEMPLATE, &p()).unwrap();
        assert_eq!(s.theme, "moss");
        assert_eq!(s.title, Color::Rgb(0xa6, 0xd4, 0x92));
        assert_eq!(s.source, "auto");
        assert_eq!(s.padding, [0, 1, 0, 1]);
    }

    #[test]
    fn empty_file_is_default() {
        assert_eq!(from_text("", &p()).unwrap().theme, "moss");
    }

    #[test]
    fn theme_then_override() {
        let s = from_text("theme = \"amber\"\n[colors]\ntitle = \"#ff0000\"\n", &p()).unwrap();
        assert_eq!(s.title, Color::Rgb(255, 0, 0));
        assert_eq!(s.artist, Color::Rgb(0xc9, 0x8a, 0x00));
        assert_eq!(s.max_pixels, 40);
        // keys amber does not set come from moss
        assert_eq!(s.gap, 1);
    }

    #[test]
    fn unknown_key_names_line() {
        let e = from_text("theme = \"moss\"\n\n[colors]\ntitel = \"#ffffff\"\n", &p()).unwrap_err();
        assert!(e.contains("line 4"), "{e}");
        assert!(e.contains("colors.titel"), "{e}");
    }

    #[test]
    fn bad_color_names_line() {
        let e = from_text("[colors]\nartist = \"#12g\"\n", &p()).unwrap_err();
        assert!(e.contains("line 2") && e.contains("colors.artist"), "{e}");
    }

    #[test]
    fn wrong_type_names_line() {
        let e = from_text("[layout]\ngap = \"two\"\n", &p()).unwrap_err();
        assert!(e.contains("line 2") && e.contains("integer"), "{e}");
    }

    #[test]
    fn syntax_error_names_line() {
        let e = from_text("theme = \"moss\"\n[colors\n", &p()).unwrap_err();
        assert!(e.contains("line 2"), "{e}");
    }

    #[test]
    fn unknown_theme() {
        let e = from_text("theme = \"nope\"", &p()).unwrap_err();
        assert!(e.contains("does not exist") && e.contains("moss"), "{e}");
    }

    #[test]
    fn bad_enum_and_padding() {
        assert!(from_text("[layout]\nborder = \"fat\"", &p()).unwrap_err().contains("layout.border"));
        assert!(from_text("[layout]\npadding = [1, 2]", &p()).unwrap_err().contains("layout.padding"));
        assert!(from_text("[bar]\ndone = \"==\"", &p()).unwrap_err().contains("bar.done"));
    }

    #[test]
    fn mistakes_in_own_theme_point_at_the_theme() {
        let dir = std::env::temp_dir().join(format!("nowplay-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("themes")).unwrap();
        fs::write(dir.join("themes").join("bad.toml"), "# mine\n[colors]\ntitle = \"#12g\"\n").unwrap();
        let e = from_text("theme = \"bad\"", &dir.join("style.toml")).unwrap_err();
        let _ = fs::remove_dir_all(&dir);
        assert!(e.starts_with("themes\\bad.toml line 3:"), "{e}");
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#abc"), Some(Color::Rgb(0xaa, 0xbb, 0xcc)));
        assert_eq!(parse_color("terminal"), Some(Color::Reset));
        assert_eq!(parse_color("bright-black"), Some(Color::DarkGray));
        assert_eq!(parse_color("Bright_Green"), Some(Color::LightGreen));
        assert_eq!(parse_color("#12345"), None);
        assert_eq!(parse_color("pink"), None);
    }

    #[test]
    fn with_theme_replaces_and_keeps_rest() {
        let t = with_theme(TEMPLATE, "amber");
        assert!(t.contains("theme = \"amber\""));
        assert!(!t.contains("theme = \"moss\""));
        assert_eq!(t.lines().count(), TEMPLATE.lines().count());
        assert_eq!(from_text(&t, &p()).unwrap().theme, "amber");
    }

    #[test]
    fn with_theme_adds_when_missing() {
        let t = with_theme("# my style\n[colors]\ntitle = \"#ffffff\"\n", "mono");
        assert_eq!(from_text(&t, &p()).unwrap().theme, "mono");
        assert!(t.starts_with("# my style\ntheme = \"mono\""), "{t}");
    }

    #[test]
    fn theme_key_in_section_is_not_top_level() {
        let t = with_theme("[symbols]\ntheme = 1\n", "mono");
        assert!(t.starts_with("theme = \"mono\""), "{t}");
    }
}
