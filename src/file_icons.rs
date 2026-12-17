//! Qoder's AIcoding Seti file icon theme, rendered as native font glyphs.
use egui::{Color32, FontFamily, FontId, Rect};
use serde::Deserialize;
use std::{collections::HashMap, sync::OnceLock};

pub(crate) const FONT_FAMILY: &str = "file-icons";
const THEME_JSON: &str = include_str!("../assets/file-icons/aicoding-seti-icon-theme.json");
const LANGUAGES_JSON: &str = include_str!("../assets/file-icons/language-associations.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileIcon {
    pub name: &'static str,
    pub color: Color32,
    glyph: char,
}

impl FileIcon {
    pub fn paint(self, ui: &egui::Ui, rect: Rect) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let (family, scale) = if self == BINARY {
            ("codicons", 1.0)
        } else {
            (FONT_FAMILY, theme().scale)
        };
        let font = FontId::new(rect.width() * scale, FontFamily::Name(family.into()));
        let galley = ui
            .painter()
            .layout_no_wrap(self.glyph.to_string(), font, self.color);
        let pos = rect.center() - galley.mesh_bounds.center().to_vec2();
        ui.painter().galley(pos, galley, self.color);
    }

    pub fn show(self, ui: &mut egui::Ui, size: f32) -> egui::Response {
        let (rect, response) =
            ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
        self.paint(ui, rect);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Image, ui.is_enabled(), self.name)
        });
        response
    }
}

const BINARY: FileIcon = FileIcon {
    name: "file-binary",
    color: crate::chrome::SECONDARY,
    glyph: '\u{eae8}',
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThemeSource {
    file: String,
    file_names: HashMap<String, String>,
    file_extensions: HashMap<String, String>,
    icon_definitions: HashMap<String, GlyphSource>,
    language_ids: HashMap<String, String>,
    fonts: Vec<FontSource>,
}

#[derive(Deserialize)]
struct FontSource {
    size: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GlyphSource {
    font_character: String,
    font_color: Option<String>,
}

#[derive(Deserialize)]
struct LanguageSource {
    languages: std::collections::BTreeMap<String, LanguageFiles>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LanguageFiles {
    filenames: Vec<String>,
    extensions: Vec<String>,
    filename_patterns: Vec<String>,
}

struct Theme {
    definitions: HashMap<String, (char, Color32)>,
    file_names: HashMap<String, String>,
    extensions: HashMap<String, String>,
    language_names: HashMap<String, String>,
    language_extensions: HashMap<String, String>,
    language_patterns: Vec<(String, String)>,
    default: String,
    scale: f32,
}

fn theme() -> &'static Theme {
    static THEME: OnceLock<Theme> = OnceLock::new();
    THEME.get_or_init(|| {
        let source: ThemeSource =
            serde_json::from_str(THEME_JSON).expect("embedded AIcoding Seti theme");
        let languages: LanguageSource =
            serde_json::from_str(LANGUAGES_JSON).expect("embedded Qoder language associations");
        let mut language_names = HashMap::new();
        let mut language_extensions = HashMap::new();
        let mut language_patterns = Vec::new();
        for (language, files) in languages.languages {
            let icon = &source.language_ids[&language];
            language_names.extend(
                files
                    .filenames
                    .into_iter()
                    .map(|name| (name.to_ascii_lowercase(), icon.clone())),
            );
            language_extensions.extend(files.extensions.into_iter().map(|ext| {
                (
                    ext.trim_start_matches('.').to_ascii_lowercase(),
                    icon.clone(),
                )
            }));
            language_patterns.extend(
                files
                    .filename_patterns
                    .into_iter()
                    .map(|pattern| (pattern.to_ascii_lowercase(), icon.clone())),
            );
        }
        language_patterns.sort_by_key(|(pattern, _)| std::cmp::Reverse(pattern.len()));
        Theme {
            definitions: source
                .icon_definitions
                .into_iter()
                .map(|(name, glyph)| {
                    let code =
                        u32::from_str_radix(glyph.font_character.trim_start_matches('\\'), 16)
                            .expect("Seti code point");
                    let color = glyph.font_color.map_or(crate::chrome::TEXT, |color| {
                        Color32::from_hex(&color).expect("Seti color")
                    });
                    (name, (char::from_u32(code).expect("Seti character"), color))
                })
                .collect(),
            file_names: source.file_names,
            extensions: source.file_extensions,
            language_names,
            language_extensions,
            language_patterns,
            default: source.file,
            scale: source.fonts[0]
                .size
                .trim_end_matches('%')
                .parse::<f32>()
                .expect("Seti font size")
                / 100.0,
        }
    })
}

// The pinned upstream filename patterns use only literals, * and ** path segments.
fn name_matches(pattern: &str, name: &str) -> bool {
    let Some((prefix, tail)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let Some(name) = name.strip_prefix(prefix) else {
        return false;
    };
    let Some((middle, suffix)) = tail.rsplit_once('*') else {
        return name.ends_with(tail);
    };
    let Some(mut name) = name.strip_suffix(suffix) else {
        return false;
    };
    for part in middle.split('*').filter(|part| !part.is_empty()) {
        let Some((_, rest)) = name.split_once(part) else {
            return false;
        };
        name = rest;
    }
    true
}

fn path_matches(pattern: &str, path: &str) -> bool {
    if let Some(rest) = pattern.strip_prefix("**/") {
        return path_matches(rest, path)
            || path
                .match_indices('/')
                .any(|(index, _)| path_matches(rest, &path[index + 1..]));
    }
    match (pattern.split_once('/'), path.split_once('/')) {
        (Some((p, ps)), Some((part, rest))) => name_matches(p, part) && path_matches(ps, rest),
        (None, None) => name_matches(pattern, path),
        _ => false,
    }
}

pub fn icon(path: &str, binary: bool) -> FileIcon {
    let theme = theme();
    let path = path.replace('\\', "/").to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    let extensions = |map: &'static HashMap<String, String>| {
        name.match_indices('.')
            .find_map(|(index, _)| map.get(&name[index + 1..]))
    };
    // Name and extension overrides in the icon theme precede its language IDs.
    let selected = theme
        .file_names
        .get(name)
        .or_else(|| extensions(&theme.extensions))
        .or_else(|| theme.language_names.get(name))
        .or_else(|| {
            theme
                .language_patterns
                .iter()
                .find(|(pattern, _)| {
                    if pattern.contains('/') {
                        path_matches(pattern, &path)
                    } else {
                        name_matches(pattern, name)
                    }
                })
                .map(|(_, icon)| icon)
        })
        .or_else(|| extensions(&theme.language_extensions));
    if selected.is_none() && binary {
        return BINARY;
    }
    let (name, &(glyph, color)) = theme
        .definitions
        .get_key_value(selected.unwrap_or(&theme.default))
        .expect("Seti association");
    FileIcon { name, color, glyph }
}
