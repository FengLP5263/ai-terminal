//! Standard egui shaping/input, with native color emoji painted over transparent cluster slots.
use egui::{Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, Ui, Vec2};
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) fn is_emoji(cluster: &str) -> bool {
    // An explicit text-presentation selector must keep the source font and color.
    if cluster.contains('\u{fe0e}') {
        return false;
    }
    cluster.chars().any(|c| {
        matches!(c as u32,
        0x1f000..=0x1faff | 0x2600..=0x27bf | 0xfe0f | 0x20e3 |
        0x00a9 | 0x00ae | 0x203c | 0x2049 | 0x2122 | 0x2139 |
        0x2194..=0x21ff | 0x2300..=0x23ff | 0x2b00..=0x2bff | 0x3030 | 0x303d | 0x3297 | 0x3299)
    })
}

pub fn layout(ui: &Ui, text: &str, size: f32, color: Color32, width: f32) -> Arc<Galley> {
    layout_rows(ui.ctx(), text, size, color, width, 1)
}

pub(crate) fn layout_rows(
    ctx: &egui::Context,
    text: &str,
    size: f32,
    color: Color32,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    layout_font_rows(ctx, text, FontId::proportional(size), color, width, rows)
}

pub(crate) fn layout_font_rows(
    ctx: &egui::Context,
    text: &str,
    font_id: FontId,
    color: Color32,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    layout_styled_rows(ctx, text, font_id, color, width, rows, false)
}

pub(crate) fn layout_styled_rows(
    ctx: &egui::Context,
    text: &str,
    font_id: FontId,
    color: Color32,
    width: f32,
    rows: usize,
    italics: bool,
) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = true;
    let emoji_face = ctx.fonts(|fonts| {
        fonts
            .families()
            .contains(&FontFamily::Name("ui-emoji".into()))
    });
    let mut has_emoji = false;
    for cluster in text.graphemes(true) {
        let emoji = is_emoji(cluster);
        has_emoji |= emoji;
        let font = if emoji && emoji_face {
            FontId::new(font_id.size, FontFamily::Name("ui-emoji".into()))
        } else {
            font_id.clone()
        };
        job.append(
            cluster,
            0.0,
            egui::TextFormat {
                font_id: font,
                color: if emoji { Color32::TRANSPARENT } else { color },
                italics: italics && !emoji,
                ..Default::default()
            },
        );
    }
    let galley = finish_layout(ctx, job, has_emoji);
    if has_emoji && rows == 1 && galley.elided {
        // An ellipsis may inherit a transparent emoji section. End the title
        // on a complete grapheme and shape the ellipsis in the regular face.
        let mut remaining = galley.end().index.0.saturating_sub(1);
        let mut short = egui::text::LayoutJob::default();
        for (offset, cluster) in text.grapheme_indices(true) {
            let len = cluster.chars().count();
            if len > remaining || cluster.contains('\n') {
                break;
            }
            remaining -= len;
            let format = galley.job.format_at_byte(egui::text::ByteIndex(offset));
            short.append(cluster, 0.0, format.clone());
        }
        short.append(
            "…",
            0.0,
            egui::TextFormat {
                font_id,
                color,
                ..Default::default()
            },
        );
        let mut result = finish_layout(ctx, short, true);
        // Preserve the full source for accessibility, selection and tooltips.
        let shaped = Arc::make_mut(&mut result);
        shaped.elided = true;
        shaped.job = galley.job.clone();
        return result;
    }
    galley
}

/// Preserve styled source text while reserving complete grapheme slots for color emoji.
/// Syntax spans may split a ZWJ/variation sequence, so reshape by grapheme before layout.
pub fn layout_job(ctx: &egui::Context, mut job: egui::text::LayoutJob) -> Arc<Galley> {
    if !job.text.graphemes(true).any(is_emoji) {
        return ctx.fonts_mut(|fonts| fonts.layout_job(job));
    }
    let emoji_face = ctx.fonts(|fonts| {
        fonts
            .families()
            .contains(&FontFamily::Name("ui-emoji".into()))
    });
    let original = std::mem::take(&mut job.sections);
    let mut section_index = 0;
    for (start, cluster) in job.text.grapheme_indices(true) {
        let end = egui::text::ByteIndex(start + cluster.len());
        let start = egui::text::ByteIndex(start);
        while section_index < original.len() && original[section_index].byte_range.end <= start {
            section_index += 1;
        }
        let Some(section) = original.get(section_index) else {
            break;
        };
        if is_emoji(cluster) {
            let mut format = section.format.clone();
            format.color = Color32::TRANSPARENT;
            if emoji_face {
                format.font_id.family = FontFamily::Name("ui-emoji".into());
            }
            push_section(
                &mut job.sections,
                egui::text::LayoutSection {
                    leading_space: if start == section.byte_range.start {
                        section.leading_space
                    } else {
                        0.0
                    },
                    byte_range: start..end,
                    format,
                },
            );
        } else {
            let mut cursor = start;
            while cursor < end {
                let section = &original[section_index];
                let mut part = section.clone();
                part.byte_range = cursor..end.min(section.byte_range.end);
                if cursor != section.byte_range.start {
                    part.leading_space = 0.0;
                }
                cursor = part.byte_range.end;
                push_section(&mut job.sections, part);
                if cursor < end {
                    section_index += 1;
                }
            }
        }
    }
    finish_layout(ctx, job, true)
}

fn push_section(sections: &mut Vec<egui::text::LayoutSection>, next: egui::text::LayoutSection) {
    if let Some(previous) = sections.last_mut()
        && previous.byte_range.end == next.byte_range.start
        && next.leading_space == 0.0
        && previous.format == next.format
    {
        previous.byte_range.end = next.byte_range.end;
    } else {
        sections.push(next);
    }
}

fn finish_layout(ctx: &egui::Context, job: egui::text::LayoutJob, has_emoji: bool) -> Arc<Galley> {
    let mut galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
    if has_emoji {
        // TextEdit recolors selected glyph vertices. Degenerate only the transparent
        // outline geometry so selection cannot bring back monochrome emoji ghosts.
        // Keep shaped glyph/cursor positions and selection backgrounds untouched.
        for placed in &mut Arc::make_mut(&mut galley).rows {
            if !placed
                .visuals
                .mesh
                .vertices
                .iter()
                .any(|v| v.color == Color32::TRANSPARENT)
            {
                continue;
            }
            for vertex in &mut Arc::make_mut(&mut placed.row).visuals.mesh.vertices {
                if vertex.color == Color32::TRANSPARENT {
                    vertex.pos = Pos2::ZERO;
                }
            }
        }
    }
    galley
}

// Center the capital height in the line box. The system code face can have a
// large gap below its baseline, which puts letters above centered emoji.
fn capital(ctx: &egui::Context, font: FontId) -> Arc<Galley> {
    ctx.fonts_mut(|fonts| fonts.layout_no_wrap("H".into(), font, Color32::WHITE))
}

pub(crate) fn baseline_from_center(ctx: &egui::Context, font: FontId) -> f32 {
    let sample = capital(ctx, font);
    sample.rows[0].glyphs[0].pos.y - sample.mesh_bounds.center().y
}

/// Gutter labels use Painter::text with its natural top, outside the source galley.
pub(crate) fn code_text_inset(ctx: &egui::Context) -> f32 {
    let sample = capital(ctx, crate::appearance::code_font());
    let inset = crate::appearance::code_line_height() * 0.5 - sample.mesh_bounds.center().y;
    (inset * sample.pixels_per_point).round() / sample.pixels_per_point
}

pub(crate) fn layout_code(ctx: &egui::Context, mut job: egui::text::LayoutJob) -> Arc<Galley> {
    let line_height = crate::appearance::code_line_height();
    for section in &mut job.sections {
        section.format.line_height = Some(line_height);
    }
    let mut galley = layout_job(ctx, job);
    // The editor requests the entire galley again on caret blinks. Keep only
    // the last multiline result, tied to egui's cached job (including font atlas).
    struct SourceLayout(Arc<Galley>);
    type Recent = egui::cache::FramePublisher<(), SourceLayout>;
    let multiline = galley.rows.len() > 1;
    if multiline
        && let Some(hit) = ctx.memory_mut(|memory| {
            let recent = memory.caches.cache::<Recent>();
            let cached = &recent.get(&())?.0;
            if !Arc::ptr_eq(&cached.job, &galley.job) {
                return None;
            }
            let result = cached.clone();
            recent.set((), SourceLayout(result.clone()));
            Some(result)
        })
    {
        return hit;
    }
    // Keep the 19-point rhythm at fractional display scales. Snapping each
    // line's height independently would add half a pixel per row at 150% DPI.
    let ppp = galley.pixels_per_point;
    let step = line_height * ppp;
    if multiline && (step - step.round()).abs() > 0.001 {
        let view = Arc::make_mut(&mut galley);
        let mut top = 0.0;
        view.mesh_bounds = Rect::NOTHING;
        for (i, placed) in view.rows.iter_mut().enumerate() {
            let bottom = ((i + 1) as f32 * step).round() / ppp;
            placed.pos.y = top;
            if (placed.size.y - (bottom - top)).abs() > 0.001 {
                Arc::make_mut(&mut placed.row).size.y = bottom - top;
            }
            view.mesh_bounds |= placed.visuals.mesh_bounds.translate(placed.pos.to_vec2());
            top = bottom;
        }
        view.rect.max.y = top;
    }
    let offset = baseline_from_center(ctx, crate::appearance::code_font());
    align_baselines(&mut galley, line_height * 0.5 + offset);
    if multiline {
        ctx.memory_mut(|memory| {
            memory
                .caches
                .cache::<Recent>()
                .set((), SourceLayout(galley.clone()))
        });
    }
    galley
}

/// Move ink to the primary face's baseline without moving line boxes,
/// selection positions or the slots used by native color emoji.
pub(crate) fn align_baselines(galley: &mut Arc<Galley>, target: f32) {
    let density = galley.pixels_per_point;
    let baseline = (target * density).round() / density;
    let needs_alignment = |row: &egui::epaint::text::Row| {
        row.glyphs
            .iter()
            .any(|glyph| (baseline - glyph.pos.y).abs() > 0.01)
    };
    if !galley.rows.iter().any(|row| needs_alignment(row)) {
        return;
    }
    let galley = Arc::make_mut(galley);
    let mut bounds = Rect::NOTHING;
    for placed in &mut galley.rows {
        if needs_alignment(placed) {
            let row = Arc::make_mut(&mut placed.row);
            let last_vertex = row.visuals.glyph_vertex_range.end;
            for index in 0..row.glyphs.len() {
                let end = row
                    .glyphs
                    .get(index + 1)
                    .map_or(last_vertex, |next| next.first_vertex as usize);
                let glyph = &mut row.glyphs[index];
                let vertices = &mut row.visuals.mesh.vertices[glyph.first_vertex as usize..end];
                if vertices
                    .first()
                    .is_none_or(|vertex| vertex.color == Color32::TRANSPARENT)
                {
                    continue;
                }
                let shift = baseline - glyph.pos.y;
                glyph.pos.y = baseline;
                for vertex in vertices {
                    vertex.pos.y += shift;
                }
            }
            row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
        }
        bounds = bounds.union(placed.visuals.mesh_bounds.translate(placed.pos.to_vec2()));
    }
    galley.mesh_bounds = bounds;
}

pub fn paint_emoji(
    painter: &Painter,
    origin: Pos2,
    galley: &Galley,
    size: f32,
    fallback_color: Color32,
) {
    let font = crate::appearance::current_terminal_font(painter.ctx(), size);
    let end = if galley.elided {
        galley.end().index.0.saturating_sub(1)
    } else {
        usize::MAX
    };
    let mut index = 0;
    for cluster in galley.job.text.graphemes(true) {
        let start = index;
        index += cluster.chars().count();
        if index > end {
            break;
        }
        if !is_emoji(cluster) {
            continue;
        }
        let from = galley.pos_from_cursor(egui::text::CCursor {
            index: egui::text::CharIndex(start),
            prefer_next_row: true,
        });
        let to = galley.pos_from_cursor(egui::text::CCursor {
            index: egui::text::CharIndex(index),
            prefer_next_row: false,
        });
        let rect = Rect::from_min_max(
            origin + from.min.to_vec2(),
            origin + egui::vec2(to.left(), from.bottom()),
        );
        if rect.width() <= 0.0 || rect.height() <= 0.0 || !painter.clip_rect().intersects(rect) {
            continue;
        }
        if let Some(shape) = font.emoji_shape(painter.ctx(), size, cluster, rect) {
            painter.add(shape);
        } else {
            let family = if painter
                .ctx()
                .fonts(|f| f.families().contains(&FontFamily::Name("ui-emoji".into())))
            {
                FontFamily::Name("ui-emoji".into())
            } else {
                FontFamily::Proportional
            };
            painter
                .with_clip_rect(rect.intersect(painter.clip_rect()))
                .text(
                    rect.min,
                    egui::Align2::LEFT_TOP,
                    cluster,
                    FontId::new(size, family),
                    fallback_color,
                );
        }
    }
}

pub fn paint(
    ui: &Ui,
    painter: &Painter,
    pos: Pos2,
    text: &str,
    size: f32,
    color: Color32,
    width: f32,
) -> Vec2 {
    let galley = layout(ui, text, size, color, width);
    painter.galley(pos, galley.clone(), color);
    paint_emoji(painter, pos, &galley, size, color);
    galley.size()
}

pub fn label(ui: &mut Ui, text: &str, size: f32, color: Color32) -> egui::Response {
    let width = ui.available_width();
    label_with_width(ui, text, size, color, width)
}

pub fn label_with_width(
    ui: &mut Ui,
    text: &str,
    size: f32,
    color: Color32,
    width: f32,
) -> egui::Response {
    label_with_font(ui, text, FontId::proportional(size), color, width)
}

/// Preserve native text selection and path menus in the single-document header.
pub(crate) fn document_path(ui: &mut Ui, path: &str, font: FontId) -> egui::Response {
    let size = font.size;
    let color = ui.visuals().strong_text_color();
    let galley = layout_font_rows(ui.ctx(), path, font, color, ui.available_width(), 1);
    let response = ui.add(egui::Label::new(galley.clone()).selectable(true).truncate());
    paint_emoji(ui.painter(), response.rect.min, &galley, size, color);
    response
}

pub fn label_with_font(
    ui: &mut Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> egui::Response {
    let size = font.size;
    let galley = layout_font_rows(ui.ctx(), text, font, color, width, 1);
    label_galley(ui, text, galley, size, color)
}

/// Wrapped UI metadata with native color emoji and unchanged accessible source text.
pub fn multiline_label(ui: &mut Ui, text: &str) -> egui::Response {
    let font = ui
        .style()
        .override_font_id
        .clone()
        .unwrap_or_else(|| egui::TextStyle::Body.resolve(ui.style()));
    let color = ui.visuals().text_color();
    let size = font.size;
    let natural = layout_font_rows(
        ui.ctx(),
        text,
        font.clone(),
        color,
        f32::INFINITY,
        usize::MAX,
    );
    let display = wrap_metadata(text, &natural, ui.available_width().max(1.0));
    // Explicit breaks keep egui from splitting a multi-glyph emoji (e.g. a flag).
    let galley = layout_font_rows(ui.ctx(), &display, font, color, f32::INFINITY, usize::MAX);
    label_galley(ui, text, galley, size, color)
}

fn wrap_metadata(text: &str, natural: &Galley, width: f32) -> String {
    let mut display = String::with_capacity(text.len());
    let (mut index, mut used) = (0, 0.0);
    let advance = |start, end| {
        let from = natural.pos_from_cursor(egui::text::CCursor {
            index: egui::text::CharIndex(start),
            prefer_next_row: true,
        });
        let to = natural.pos_from_cursor(egui::text::CCursor {
            index: egui::text::CharIndex(end),
            prefer_next_row: false,
        });
        (to.left() - from.left()).max(0.0)
    };
    for word in text.split_word_bounds() {
        let end = index + word.chars().count();
        let word_width = if word.contains('\n') {
            0.0
        } else {
            advance(index, end)
        };
        if word_width <= width && used > 0.0 && used + word_width > width {
            display.push('\n');
            used = 0.0;
        }
        for cluster in word.graphemes(true) {
            let end = index + cluster.chars().count();
            if cluster.contains('\n') {
                display.push_str(cluster);
                used = 0.0;
            } else {
                let cluster_width = advance(index, end);
                if used > 0.0 && used + cluster_width > width {
                    display.push('\n');
                    used = 0.0;
                }
                display.push_str(cluster);
                used += cluster_width;
            }
            index = end;
        }
    }
    display
}

fn label_galley(
    ui: &mut Ui,
    source: &str,
    galley: Arc<Galley>,
    size: f32,
    color: Color32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), source)
    });
    ui.painter().galley(rect.min, galley.clone(), color);
    paint_emoji(ui.painter(), rect.min, &galley, size, color);
    response
}

pub fn edit(ui: &mut Ui, text: &mut String, id: egui::Id) -> egui::text_edit::TextEditOutput {
    edit_impl(ui, text, id, EditStyle::Plain)
}

pub fn edit_sized(
    ui: &mut Ui,
    text: &mut String,
    id: egui::Id,
    width: f32,
) -> egui::text_edit::TextEditOutput {
    edit_impl(ui, text, id, EditStyle::Sized(width))
}

enum EditStyle<'a> {
    Plain,
    Sized(f32),
    Search { hint: &'a str, limit: usize },
}

/// Keep both icon slots fixed so typing and clearing never reflow the field.
pub(crate) fn search_edit(
    ui: &mut Ui,
    text: &mut String,
    id: egui::Id,
    hint: &str,
    limit: usize,
) -> egui::Response {
    use crate::chrome::{self, ActionIcon};
    let mut response = edit_impl(ui, text, id, EditStyle::Search { hint, limit })
        .response
        .response;
    let rect = response.rect;
    let center = rect.left_center() + egui::vec2(16., 0.);
    chrome::paint_action(
        ui.painter(),
        Rect::from_center_size(center, Vec2::splat(chrome::ACTION_ICON)),
        ActionIcon::Search,
        chrome::SECONDARY,
    );
    if !text.is_empty() {
        let clear =
            Rect::from_center_size(rect.right_center() - egui::vec2(16., 0.), Vec2::splat(24.));
        if chrome::icon_at(
            ui,
            clear,
            id.with("clear"),
            ActionIcon::Close,
            crate::i18n::tr(ui.ctx(), "清除搜索", "Clear search"),
        )
        .clicked()
        {
            text.clear();
            response.mark_changed();
            response.request_focus();
        }
    }
    response
}

fn edit_impl(
    ui: &mut Ui,
    text: &mut String,
    id: egui::Id,
    style: EditStyle<'_>,
) -> egui::text_edit::TextEditOutput {
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    let color = ui.visuals().text_color();
    let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, _: f32| {
        layout(ui, text.as_str(), size, color, f32::INFINITY)
    };
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .layouter(&mut layouter);
    let edit = match style {
        EditStyle::Plain => edit,
        EditStyle::Sized(width) => edit
            .desired_width(width)
            .margin(egui::Margin::symmetric(10, 8)),
        EditStyle::Search { hint, limit } => edit
            .desired_width(f32::INFINITY)
            .font(FontId::proportional(size))
            .hint_text(egui::RichText::new(hint).font(FontId::proportional(size)))
            .char_limit(limit)
            .margin(egui::Margin::symmetric(30, 7)),
    };
    let output = ui
        .scope(|ui| {
            crate::appearance::text_input_style(ui);
            edit.show(ui)
        })
        .inner;
    paint_emoji(
        &ui.painter().with_clip_rect(output.text_clip_rect),
        output.galley_pos,
        &output.galley,
        size,
        color,
    );
    output
}
