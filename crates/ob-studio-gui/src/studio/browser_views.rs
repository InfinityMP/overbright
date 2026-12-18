//! The Browser's detail for the other viewers (docs/modding/studio.md, "Browser"): a menu's preview, a font's glyph
//! sheet and a sample line, an animation's Play in World, a magazine cover's pictures, a movie's rules and a speech
//! line's Play. The lists and the numbers are `ob_studio::browser::views`; this draws them in the viewer.

use egui::{Align2, Color32, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use ob_studio::browser::views::{AnimKind, Data, Item};
use ob_studio::browser::{Hit, Kind};

use super::browser::{Act, Drawn, Page};
use super::changes::{small_button, thumb_image_at};
use super::draw;
use super::words;
use crate::editor::theme::{self, LABEL, font, rgb, tokens};

/// Textures made per frame for a viewer's picture (the rest follow on the next).
const PICS_PER_FRAME: usize = 6;
/// A picture's longest side (pixels) as a texture.
const PIC_PX: u32 = 256;
/// The viewer's picture at most (points).
const PIC_MAX: f32 = 176.0;

impl Page {
    /// The texture of front-end or cover picture `hash`, made when first asked for (None: not readable, or the
    /// frame's share of pictures is used up and it comes next frame).
    fn picture(&mut self, ctx: &egui::Context, hash: u32, budget: &mut usize) -> Option<egui::TextureId> {
        if let Some(t) = self.fe_tex.get(&hash) {
            return t.as_ref().map(|t| t.id());
        }
        if *budget == 0 {
            ctx.request_repaint();
            return None;
        }
        *budget -= 1;
        let t = self
            .media_ref()
            .and_then(|m| m.picture(hash))
            .and_then(|p| thumb_image_at(p.width, p.height, &p.rgba, PIC_PX))
            .map(|i| ctx.load_texture(format!("brw-fe-{hash:08x}"), i, egui::TextureOptions::LINEAR));
        let id = t.as_ref().map(|t| t.id());
        self.fe_tex.insert(hash, t);
        id
    }

    /// The viewer of an item of the menus, fonts, animations, covers, movies and speech.
    pub(super) fn viewer_item(
        &mut self,
        ui: &mut egui::Ui,
        r: &Rect,
        clip: &egui::Painter,
        (kind, i): (Kind, usize),
        drawn: &mut Drawn,
        act: &mut Option<Act>,
    ) {
        let t = tokens();
        let Some(item) = self.index().and_then(|x| x.item(kind, i)).cloned() else { return };
        let pad = 14.0;
        let ctx = ui.ctx().clone();
        // The picture's box: a menu's 4:3 screen, a font's square sheet; a cover's first picture; none for the rest.
        let side = if r.height() < 260.0 { (r.height() - 2.0 * pad).clamp(64.0, PIC_MAX) } else { PIC_MAX };
        let pic = match &item.data {
            Data::Menu(_) => Some(Rect::from_min_size(r.left_top() + vec2(pad, pad), vec2((side * 4.0 / 3.0).min(r.width() * 0.5), side.min((r.width() * 0.5) * 0.75)))),
            Data::Font(_) | Data::Cover(_) | Data::Engine(_) => Some(Rect::from_min_size(r.left_top() + vec2(pad, pad), vec2(side, side))),
            _ => None,
        };
        let mut budget = PICS_PER_FRAME;
        if let Some(pic) = pic {
            match &item.data {
                Data::Menu(m) => {
                    let mut tex: std::collections::HashMap<u32, Option<egui::TextureId>> = std::collections::HashMap::new();
                    for q in &m.quads {
                        if let Some(h) = q.texture
                            && !tex.contains_key(&h)
                        {
                            let id = self.picture(&ctx, h, &mut budget);
                            tex.insert(h, id);
                        }
                    }
                    menu_preview(clip, pic, m, &tex);
                }
                Data::Font(f) => {
                    let id = f.texture.and_then(|h| self.picture(&ctx, h, &mut budget));
                    font_sheet(clip, pic, f, id);
                }
                Data::Engine(e) => rpm_table(clip, pic, e),
                Data::Cover(c) => {
                    let first = c.layers.iter().find_map(|l| l.1.first()).map(|p| p.0);
                    let id = first.and_then(|h| self.picture(&ctx, h, &mut budget));
                    super::browser::frame_picture(clip, pic, id, false);
                    if id.is_none() {
                        super::browser::no_picture_mark(clip, pic, rgb(t.dim));
                    }
                }
                _ => {}
            }
        }
        let tx = pic.map_or(r.left() + pad, |p| p.right() + 16.0);
        let text_w = (r.right() - pad - tx).max(40.0);
        let mut y = r.top() + pad;
        let g = clip.layout(item.name.clone(), draw::label_font(18.0), rgb(t.lime), text_w);
        let gh = g.size().y;
        clip.galley(pos2(tx, y), g, rgb(t.lime));
        y += gh + 4.0;
        let kind_line = match &item.data {
            Data::Menu(_) => words::MENU,
            Data::Font(_) => words::PREVIEW_FONT,
            Data::Animation(_) => words::PREVIEW_ANIMATION,
            Data::Cover(_) => words::PREVIEW_COVER,
            Data::Movie(_) => words::PREVIEW_MOVIE,
            Data::Speech(_) => words::PREVIEW_SPEECH,
            Data::Engine(_) => words::PREVIEW_ENGINE,
            Data::Media(_) => words::PREVIEW_MEDIA,
        };
        let g = clip.layout(words::t(kind_line).to_string(), font("body", 13.0), rgb(t.dim), text_w);
        let gh = g.size().y;
        clip.galley(pos2(tx, y), g, rgb(t.dim));
        y += gh + 4.0;
        // The facts, one to a line.
        let line = |clip: &egui::Painter, text: String, col: Color32, y: &mut f32| {
            let g = clip.layout(text, font("body", 13.5), col, text_w);
            let gh = g.size().y;
            clip.galley(pos2(tx, *y), g, col);
            *y += gh + 3.0;
        };
        let measured = self.speech_length(&item);
        if let Some(secs) = measured {
            line(clip, format!("{}: {secs:.1} s", words::t(words::SPEECH_LENGTH)), rgb(t.ink), &mut y);
        }
        for (label, value) in &item.facts {
            if matches!(item.data, Data::Movie(_)) && *label == words::LABEL_FILE_SIZE {
                continue;
            }
            line(clip, format!("{}: {value}", words::t(label)), rgb(t.ink), &mut y);
        }
        if let Data::Movie(m) = &item.data {
            for (rule, text) in &m.rules {
                line(clip, format!("{}: {text}", words::t(rule)), rgb(t.dim), &mut y);
            }
        }
        if let Data::Menu(m) = &item.data
            && !m.texts.is_empty()
        {
            let list: Vec<&str> = m.texts.iter().take(8).map(String::as_str).collect();
            line(clip, format!("{}: {}", words::t(words::LABEL_STRINGS), list.join(" · ")), rgb(t.dim), &mut y);
        }
        if let Data::Font(f) = &item.data {
            // A sample line, set as the game sets a string.
            let id = f.texture.and_then(|h| self.picture(&ctx, h, &mut budget));
            let at = pos2(tx, (y + 4.0).min(r.bottom() - 60.0));
            sample_line(clip, at, f, id, words::t(words::SAMPLE_TEXT), r.right() - pad);
        }
        if let Data::Cover(c) = &item.data {
            // Every picture the cover picks from, small, under the words.
            let mut x = tx;
            let row = (y + 6.0).min(r.bottom() - 86.0);
            for h in c.layers.iter().flat_map(|l| l.1.iter().map(|p| p.0)).take(8).collect::<Vec<_>>() {
                let thumb = Rect::from_min_size(pos2(x, row), vec2(40.0, 40.0));
                if thumb.right() > r.right() - pad {
                    break;
                }
                let id = self.picture(&ctx, h, &mut budget);
                super::browser::frame_picture(clip, thumb, id, false);
                x += 46.0;
            }
        }
        // The buttons, under the picture's column.
        let h = Hit::Item(kind, i);
        let br = Rect::from_min_size(pos2(r.left() + pad, r.bottom() - 34.0), vec2(150.0, 24.0));
        match &item.data {
            Data::Animation(a) => {
                let playing = self.playing == Some((a.kind, a.index));
                let label = if playing { words::t(words::STOP_ANIMATION) } else { words::t(words::PLAY_IN_WORLD) };
                if ui.put(br, small_button(label, playing)).clicked() {
                    *act = self.act_for_item(h);
                }
                drawn.buttons.push(br);
                if playing {
                    clip.text(br.right_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, words::t(words::PLAYING_ANIMATION), font("body", 13.0), rgb(t.dim));
                }
            }
            Data::Speech(_) => {
                if ui.put(br, small_button(words::t(words::PLAY), false)).clicked() {
                    *act = self.act_for_item(h);
                }
                drawn.buttons.push(br);
            }
            Data::Engine(e) => {
                // The sound bench: Play sweep, Export WAV, and the recording given to the Bench's car.
                if ui.put(br, small_button(words::t(words::PLAY_SWEEP), false)).clicked() {
                    *act = self.act_for_item(h);
                }
                drawn.buttons.push(br);
                let er = Rect::from_min_size(br.right_top() + vec2(8.0, 0.0), vec2(120.0, 24.0));
                if er.right() <= r.right() - 4.0 {
                    if ui.put(er, small_button(words::t(words::EXPORT_WAV), false)).clicked() {
                        *act = Some(Act::ExportEngine { name: e.name.clone() });
                    }
                    drawn.buttons.push(er);
                }
                let ar = Rect::from_min_size(er.right_top() + vec2(8.0, 0.0), vec2(190.0, 24.0));
                if ar.right() <= r.right() - 4.0 {
                    if ui.put(ar, small_button(words::t(words::USE_FOR_BENCH_CAR), false)).clicked() {
                        *act = Some(Act::AssignEngine { name: e.name.clone() });
                    }
                    drawn.buttons.push(ar);
                }
                // The second row: any car, and a recording of your own.
                let ur = Rect::from_min_size(br.left_top() - vec2(0.0, 30.0), vec2(150.0, 24.0));
                if ur.top() > r.top() + 120.0 {
                    if ui.put(ur, small_button(words::t(words::ENGINE_USE_FOR_CAR), false)).clicked() {
                        *act = Some(Act::UseEngine { name: e.name.clone() });
                    }
                    drawn.buttons.push(ur);
                    let nr = Rect::from_min_size(ur.right_top() + vec2(8.0, 0.0), vec2(150.0, 24.0));
                    if nr.right() <= r.right() - 4.0 {
                        if ui.put(nr, small_button(words::t(words::ENGINE_ADD), false)).clicked() {
                            *act = Some(Act::AddEngine);
                        }
                        drawn.buttons.push(nr);
                    }
                }
            }
            Data::Media(m) => {
                // Take the file out, put the last one back, add another.
                let mut x = br.left();
                for (label, what) in [
                    (words::t(words::MEDIA_REMOVE), Act::RemoveMedia { rel: m.rel.clone() }),
                    (words::t(words::MEDIA_UNDO), Act::RestoreMedia),
                    (words::t(words::MEDIA_ADD), Act::AddMedia),
                ] {
                    let w = clip.layout_no_wrap(label.to_string(), draw::label_font(14.0), rgb(t.ink)).size().x + 28.0;
                    let b = Rect::from_min_size(pos2(x, br.top()), vec2(w, 24.0));
                    if b.right() > r.right() - 4.0 {
                        break;
                    }
                    if ui.put(b, small_button(label, false)).clicked() {
                        *act = Some(what);
                    }
                    drawn.buttons.push(b);
                    x = b.right() + 8.0;
                }
            }
            _ => {}
        }
        let _ = (LABEL, theme::dim());
    }

    /// The length of a speech line (s), measured when it is first looked at; none for the other items.
    fn speech_length(&mut self, item: &Item) -> Option<f32> {
        let Data::Speech(s) = &item.data else { return None };
        let key = (s.bank.clone(), s.entry, s.record);
        if self.speech_len.as_ref().is_none_or(|l| l.0 != key) {
            let secs = self
                .media_ref()
                .and_then(|m| m.speech_pcm(&s.bank, s.entry, s.record))
                .map(|p| p.samples.len() as f32 / p.rate.max(1) as f32);
            self.speech_len = Some((key, secs));
        }
        self.speech_len.as_ref().and_then(|l| l.1)
    }

    pub(super) fn act_for_item(&self, h: Hit) -> Option<Act> {
        self.act_for_hit(h)
    }
}

/// A menu's quads in `area`, a 4:3 screen: the canvas (640 × 480) scaled into it, back to front, each its colour
/// over its texture; a texture not made yet leaves its quad flat.
fn menu_preview(p: &egui::Painter, area: Rect, m: &ob_studio::browser::views::Menu, tex: &std::collections::HashMap<u32, Option<egui::TextureId>>) {
    let t = tokens();
    p.rect_filled(area, 4.0, Color32::BLACK);
    let mut clip = p.clone();
    clip.set_clip_rect(area);
    let k = (area.width() / 640.0).min(area.height() / 480.0);
    let origin = area.center() - vec2(640.0, 480.0) * k * 0.5;
    let at = |x: f32, y: f32| pos2(origin.x + x * k, origin.y + y * k);
    for q in &m.quads {
        let rect = Rect::from_two_pos(at(q.rect[0], q.rect[1]), at(q.rect[2], q.rect[3]));
        if rect.width() <= 0.0 || rect.height() <= 0.0 || q.color[3] <= 0.0 {
            continue;
        }
        let c = Color32::from_rgba_unmultiplied(
            (q.color[0].clamp(0.0, 1.0) * 255.0) as u8,
            (q.color[1].clamp(0.0, 1.0) * 255.0) as u8,
            (q.color[2].clamp(0.0, 1.0) * 255.0) as u8,
            (q.color[3].clamp(0.0, 1.0) * 255.0) as u8,
        );
        let mut mesh = match q.texture {
            Some(h) => match tex.get(&h).copied().flatten() {
                Some(id) => egui::Mesh::with_texture(id),
                // Its picture is not there (yet): a faint flat quad keeps its place.
                None => {
                    let mut m = egui::Mesh::default();
                    m.add_colored_rect(rect, c.gamma_multiply(0.15));
                    clip.add(egui::Shape::mesh(m));
                    continue;
                }
            },
            None => egui::Mesh::default(),
        };
        let uv = Rect::from_two_pos(pos2(q.uv[0], q.uv[1]), pos2(q.uv[2], q.uv[3]));
        if q.texture.is_some() {
            mesh.add_rect_with_uv(rect, uv, c);
        } else {
            mesh.add_colored_rect(rect, c);
        }
        if q.angle != 0.0 {
            mesh.rotate(egui::emath::Rot2::from_angle(q.angle), rect.center());
        }
        clip.add(egui::Shape::mesh(mesh));
    }
    p.rect_stroke(area, 4.0, Stroke::new(1.0, rgb(t.outline)), StrokeKind::Inside);
}

/// An engine recording's rpm table in `area`: the sample position the granular player reads at each rpm step
/// (lowest rpm left, highest right; the recording's start at the bottom), the curve the bench sweeps along.
fn rpm_table(p: &egui::Painter, area: Rect, e: &ob_studio::browser::views::Engine) {
    let t = tokens();
    p.rect_filled(area, 4.0, draw::page_fill());
    let inner = area.shrink(10.0);
    let n = e.positions.len().max(2) - 1;
    let pts: Vec<Pos2> = e
        .positions
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let x = inner.left() + inner.width() * i as f32 / n as f32;
            let y = inner.bottom() - inner.height() * (s as f32 / e.frames.max(1) as f32);
            pos2(x, y)
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.5, rgb(t.lime))));
    p.text(inner.left_top(), Align2::LEFT_TOP, words::t(words::RPM_TABLE), font("body", 12.0), rgb(t.dim));
    p.text(inner.left_bottom(), Align2::LEFT_BOTTOM, format!("{:.0}", e.min_rpm), font("body", 12.0), rgb(t.dim));
    p.text(inner.right_bottom(), Align2::RIGHT_BOTTOM, format!("{:.0}", e.max_rpm), font("body", 12.0), rgb(t.dim));
    p.rect_stroke(area, 4.0, Stroke::new(1.0, rgb(t.outline)), StrokeKind::Inside);
}

/// A font's glyph sheet in `area` with each glyph's cell outlined.
fn font_sheet(p: &egui::Painter, area: Rect, f: &ob_studio::browser::views::FontSheet, tex: Option<egui::TextureId>) {
    let t = tokens();
    p.rect_filled(area, 4.0, Color32::from_gray(24));
    let [sw, sh] = f.font.texture_size;
    let k = (area.width() / sw.max(1.0)).min(area.height() / sh.max(1.0));
    let sheet = Rect::from_min_size(area.min, vec2(sw * k, sh * k));
    match tex {
        Some(id) => {
            p.image(id, sheet, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => super::browser::no_picture_mark(p, area, rgb(t.dim)),
    }
    let mut clip = p.clone();
    clip.set_clip_rect(area);
    for g in f.font.glyphs.values() {
        let c = Rect::from_min_size(sheet.min + vec2(g.x, g.y) * k, vec2(g.width, g.height) * k);
        clip.rect_stroke(c, 0.0, Stroke::new(0.5, rgb(t.lime).gamma_multiply(0.5)), StrokeKind::Inside);
    }
    p.rect_stroke(area, 4.0, Stroke::new(1.0, rgb(t.outline)), StrokeKind::Inside);
}

/// `text` set in the font at `at`, one glyph from the sheet each, as far as `right`.
fn sample_line(p: &egui::Painter, at: Pos2, f: &ob_studio::browser::views::FontSheet, tex: Option<egui::TextureId>, text: &str, right: f32) {
    let Some(id) = tex else { return };
    let [sw, sh] = f.font.texture_size;
    let height = f.font.line_height.max(8.0);
    let band = Rect::from_min_max(at, pos2(right, at.y + height + 8.0));
    p.rect_filled(band, 4.0, Color32::from_gray(24));
    let mut clip = p.clone();
    clip.set_clip_rect(band);
    for (c, pen) in f.set(text) {
        let Some(g) = f.font.glyphs.get(&(c as u32)) else { continue };
        let pos = at + vec2(4.0 + pen + g.x_offset, 4.0 + g.y_offset);
        let rect = Rect::from_min_size(pos, vec2(g.width, g.height));
        let uv = Rect::from_min_max(pos2(g.x / sw, g.y / sh), pos2((g.x + g.width) / sw, (g.y + g.height) / sh));
        clip.image(id, rect, uv, Color32::WHITE);
    }
}

#[allow(dead_code)]
fn kinds_for_tests() -> [AnimKind; 2] {
    [AnimKind::Loop, AnimKind::Door]
}
