//! Triage: tasks an intake agent filed for someone, waiting on a yes or a no.
//!
//! The Inbox lists them; the task page draws the source card and Accept /
//! Dismiss, and every row's right-click menu offers them too (see
//! `menus::task_items`). The requests themselves go through `menus::Tasks`,
//! like every other task action, so the toast and the invalidation are one.

use egui::{RichText, Sense, Vec2};
use serde_json::Value;

use super::menus::{Pick, Viewer};
use super::projects::{PROJECTS_KEY, PROSE_W};
use crate::desktop::design::agent as face;
use crate::desktop::design::{
    cards as c, colour, glyph, motion, radius, shell, size, space, text, theme, viz, widgets as w,
};
use crate::desktop::net::Net;

pub(super) const NOT_YOURS: &str = "Only the person it was filed for, or an admin, can triage it.";


/// The categories an intake agent files under, wire value first.
pub(super) const CATEGORIES: [(&str, &str); 5] = [
    ("bug", "Bug"),
    ("feature", "Feature"),
    ("feedback", "Feedback"),
    ("question", "Question"),
    ("chore", "Chore"),
];

pub(super) fn category_label(value: &str) -> &str {
    CATEGORIES
        .iter()
        .find(|(v, _)| *v == value)
        .map_or(value, |(_, l)| l)
}

/// One tinted chip per category, from the chip tones: every one of them
/// clears 4.5:1 on its own fill.
pub(super) fn category_tone(value: &str) -> c::Tone {
    match value {
        "bug" => c::Tone::Blocked,
        "feature" => c::Tone::Agent,
        "feedback" => c::Tone::Info,
        _ => c::Tone::Quiet,
    }
}

/// The projects a triaged task can be accepted into, from the list the
/// Projects page keeps: (id, name), live ones only.
pub(super) fn projects(net: &Net) -> Vec<(String, String)> {
    net.data(PROJECTS_KEY)
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter(|p| !super::board::archived(p))
                .filter_map(|p| Some((str_of(p, "id")?.to_owned(), str_of(p, "name")?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

/// Ask for that list, on a page that has triage on it.
pub(super) fn want_projects(net: &mut Net) {
    net.get_once(PROJECTS_KEY, "/api/user/projects");
}

/// Whether the viewer may decide on `t`.
pub(super) fn decides(t: &Value, viewer: &Viewer) -> bool {
    viewer.admin
        || (!viewer.me.is_empty() && str_of(t, "assigneePersonId") == Some(viewer.me.as_str()))
}

// ------------------------------------------------------------------ the source

fn source_of(t: &Value) -> Option<&Value> {
    t.get("source").filter(|s| s.is_object())
}

/// The project the filing agent suggested, (id, name): what Accept files it
/// into. None once that project is gone or archived.
pub(super) fn suggested(t: &Value) -> Option<(String, String)> {
    let src = source_of(t)?;
    Some((str_of(src, "suggestedProjectId")?.to_owned(), str_of(src, "suggestedProjectName")?.to_owned()))
}

/// A DM: the request said so, or the channel is a Slack DM id.
fn private(src: &Value) -> bool {
    src.get("private").and_then(Value::as_bool).unwrap_or(false)
        || str_of(src, "channel").is_some_and(|c| c.starts_with('D'))
}

/// "#issues-and-feedback", "Direct message", or nothing for a bare channel id
/// that has no name to show.
fn channel(src: &Value) -> Option<String> {
    if private(src) {
        return Some("Direct message".to_owned());
    }
    let raw = str_of(src, "channelName")
        .or_else(|| str_of(src, "channel"))?
        .trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with('#') {
        return Some(raw.to_owned());
    }
    // "C04AB12CD": an id, not a name. Better nothing than a code.
    let id_like = raw.len() >= 9
        && raw
            .chars()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit());
    (!id_like).then(|| format!("#{raw}"))
}

fn kind_word(kind: &str) -> String {
    match kind {
        "slack" => "Slack".to_owned(),
        "github" => "GitHub".to_owned(),
        "claude" => "Claude Code".to_owned(),
        other => {
            let mut ch = other.chars();
            ch.next()
                .map(|f| f.to_uppercase().chain(ch).collect())
                .unwrap_or_else(|| "Intake".to_owned())
        }
    }
}

/// The source's mark, at `side`.
fn mark(ui: &mut egui::Ui, src: &Value, side: f32, ink: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    glyph::source(
        ui.painter(),
        rect.center(),
        side,
        str_of(src, "kind").unwrap_or("slack"),
        ink,
    );
}

/// The source, as a card under the description: who said it, where and
/// when, the message itself rendered from Slack's mrkdwn as a quote, the
/// images that came with it, and why the agent filed it.
///
/// A teammate reading a task filed from someone's DM gets the fact that it
/// came from one and nothing of what was said — the server withholds the
/// text, the author and the files; this only declines to invent them.
pub(super) fn source_card(ui: &mut egui::Ui, net: &mut Net, t: &Value) {
    let Some(src) = source_of(t) else { return };
    // A DM read by a teammate: the server sends a stand-in for the text and
    // no author. The stand-in is not the message, so it is not quoted.
    let withheld = private(src) && str_of(src, "author").is_none();
    let said = str_of(src, "text")
        .map(str::trim)
        .filter(|s| !s.is_empty() && !withheld);
    let files: &[Value] = src
        .get("files")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let readable = said.is_some() || !files.is_empty();
    let owner = str_of(t, "assigneeName")
        .and_then(|n| n.split_whitespace().next())
        .unwrap_or("its owner");

    shell::section(ui, "Source");
    ui.scope(|ui| {
        ui.set_max_width(PROSE_W.min(ui.available_width()));
        w::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = space::SM;
            header(ui, src, readable);
            if readable {
                thread(ui, t, src);
                quote(ui, net, said, files);
            } else if private(src) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::XS;
                    let (r, _) =
                        ui.allocate_exact_size(Vec2::splat(text::SMALL + 1.0), Sense::hover());
                    glyph::lock(ui.painter(), r.center(), r.width(), colour::TEXT_MUTED());
                    w::muted(
                        ui,
                        &format!("From a direct message \u{2014} only {owner} can read it."),
                    );
                });
            }
            filed_by(ui, src);
        });
    });
    lightbox(ui.ctx(), net);
    open_pending(ui.ctx(), net);
}

/// Who said it, then where and when; "Open in Slack" at the far end.
fn header(ui: &mut egui::Ui, src: &Value, readable: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::XS;
        mark(ui, src, text::BODY, colour::TEXT_MUTED());
        let url = str_of(src, "url").filter(|u| u.starts_with("http"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(url) = url.filter(|_| readable) {
                let label = match str_of(src, "kind") {
                    Some("slack") | None => "Open in Slack".to_owned(),
                    Some(k) => format!("Open in {}", kind_word(k)),
                };
                if w::link(ui, &label).on_hover_text(url).clicked() {
                    super::mrkdwn::open(ui.ctx(), url);
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = space::XS;
                let author = str_of(src, "author")
                    .map(str::trim)
                    .is_some_and(|a| !a.is_empty());
                if let Some(a) = str_of(src, "author")
                    .map(str::trim)
                    .filter(|a| !a.is_empty())
                {
                    ui.add(
                        egui::Label::new(
                            RichText::new(a)
                                .size(text::BODY)
                                .family(egui::FontFamily::Name(theme::SEMIBOLD.into()))
                                .color(colour::TEXT()),
                        )
                        .selectable(false),
                    );
                }
                let mut rest: Vec<String> = author.then(String::new).into_iter().collect();
                rest.extend(channel(src));
                let at = str_of(src, "receivedAt");
                if let Some(age) = at.map(super::task::ago).filter(|a| !a.is_empty()) {
                    rest.push(age);
                }
                if rest.len() <= usize::from(author) {
                    rest.push(kind_word(str_of(src, "kind").unwrap_or("slack")));
                }
                let r = ui.add(
                    egui::Label::new(
                        RichText::new(rest.join(" \u{00B7} ").trim_start())
                            .size(text::SMALL)
                            .color(colour::TEXT_MUTED()),
                    )
                    .truncate(),
                );
                if let Some(at) = at {
                    r.on_hover_text(super::task::exact(at));
                }
            });
        });
    });
}

/// The earlier messages in the thread, behind a quiet "Earlier in the
/// thread (N)", closed by default: the message that was filed stays the
/// first thing read, the conversation it came out of a click away.
fn thread(ui: &mut egui::Ui, t: &Value, src: &Value) {
    let earlier: &[Value] = src
        .get("thread")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    if earlier.is_empty() {
        return;
    }
    let id = egui::Id::new(("source:thread", str_of(t, "id").unwrap_or_default()));
    let mut open: bool = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(false);
    let label = format!("Earlier in the thread ({})", earlier.len());
    face::disclosure(ui, id, &label, None, &mut open);
    ui.ctx().data_mut(|d| d.insert_temp(id, open));
    if !open {
        return;
    }
    quoted(ui, colour::LINE(), |ui| {
        ui.spacing_mut().item_spacing.y = space::MD;
        for m in earlier {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::XXS;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::XS;
                    let author = str_of(m, "author")
                        .map(str::trim)
                        .filter(|a| !a.is_empty())
                        .unwrap_or("Someone");
                    ui.add(
                        egui::Label::new(
                            RichText::new(author)
                                .size(text::SMALL)
                                .family(egui::FontFamily::Name(theme::SEMIBOLD.into()))
                                .color(colour::TEXT_2()),
                        )
                        .selectable(false),
                    );
                    if let Some(at) = str_of(m, "receivedAt") {
                        let age = super::task::ago(at);
                        if !age.is_empty() {
                            ui.label(
                                RichText::new(age)
                                    .size(text::SMALL)
                                    .color(colour::TEXT_MUTED()),
                            )
                            .on_hover_text(super::task::exact(at));
                        }
                    }
                });
                if let Some(said) = str_of(m, "text").map(str::trim).filter(|s| !s.is_empty()) {
                    super::mrkdwn::show(ui, said, colour::TEXT_MUTED());
                }
            });
        }
    });
}

/// The original words, as a quote: a rule down the left and the message
/// beside it, its images underneath. Not a bubble — this is a record of what
/// was said, not a conversation.
fn quote(ui: &mut egui::Ui, net: &mut Net, said: Option<&str>, files: &[Value]) {
    quoted(ui, colour::LINE_STRONG(), |ui| {
        if let Some(said) = said {
            super::mrkdwn::show(ui, said, colour::TEXT_2());
        }
        if !files.is_empty() {
            attachments(ui, net, files);
        }
    });
}

/// A quote block: `add` beside a `rule`-coloured bar down the left.
fn quoted(ui: &mut egui::Ui, rule: egui::Color32, add: impl FnOnce(&mut egui::Ui)) {
    let out = egui::Frame::new()
        .inner_margin(egui::Margin {
            left: space::MD as i8,
            right: 0,
            top: space::XXS as i8,
            bottom: space::XXS as i8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = space::SM;
            add(ui);
        });
    let r = out.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_size(r.min, Vec2::new(space::XXS, r.height())),
        radius::SM as f32,
        rule,
    );
}

// ------------------------------------------------------------------ files

/// A thumbnail's bounds: wide enough to read a screenshot's shape, small
/// enough that three sit in a row of the prose column.
const THUMB_W: f32 = 240.0;
const THUMB_H: f32 = 180.0;
pub(super) const THUMB: Vec2 = Vec2::new(THUMB_W, THUMB_H);
/// The side a texture is kept at, past which it is scaled down on decode.
const MAX_TEXTURE: u32 = 4096;
const LIGHTBOX: &str = "source:lightbox";
const OPENING: &str = "source:opening";

pub(super) fn file_key(id: &str) -> String {
    format!("file:{id}")
}

pub(super) fn want(net: &mut Net, id: &str) {
    net.get_bytes_once(&file_key(id), &format!("/api/user/files/{id}"));
}

/// A file's texture, decoded once and kept in the temp store. The lookup and
/// the load are separate statements: `load_texture` takes the context lock
/// `data_mut` holds (see `shell::mark_texture`).
fn texture(
    ctx: &egui::Context,
    net: &Net,
    id: &str,
) -> Option<Result<egui::TextureHandle, String>> {
    let tid = egui::Id::new(("source:texture", id));
    if let Some(held) = ctx.data(|d| d.get_temp::<Result<egui::TextureHandle, String>>(tid)) {
        return Some(held);
    }
    let decoded = match net.bytes(&file_key(id))? {
        Err(e) => Err(e.clone()),
        Ok(bytes) => match image::load_from_memory(bytes) {
            Err(e) => Err(format!("This image could not be read ({e}).")),
            Ok(img) => {
                let img = if img.width().max(img.height()) > MAX_TEXTURE {
                    img.thumbnail(MAX_TEXTURE, MAX_TEXTURE)
                } else {
                    img
                };
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                Ok(ctx.load_texture(
                    file_key(id),
                    egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
                    egui::TextureOptions::LINEAR,
                ))
            }
        },
    };
    ctx.data_mut(|d| d.insert_temp(tid, decoded.clone()));
    Some(decoded)
}

/// "120 KB", "2.4 MB".
pub(super) fn file_size(bytes: i64) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{} KB", b / 1024),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// Images as a grid of thumbnails, anything else as a file chip under them.
fn attachments(ui: &mut egui::Ui, net: &mut Net, files: &[Value]) {
    let (images, others): (Vec<&Value>, Vec<&Value>) = files
        .iter()
        .partition(|f| str_of(f, "mime").is_some_and(|m| m.starts_with("image/")));
    if !images.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(space::SM);
            for f in images {
                thumbnail(ui, net, f);
            }
        });
    }
    if !others.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(space::SM);
            for f in others {
                file_chip(ui, net, f);
            }
        });
    }
}

pub(super) fn thumbnail(ui: &mut egui::Ui, net: &mut Net, f: &Value) {
    let (Some(id), name) = (str_of(f, "id"), str_of(f, "name").unwrap_or("image")) else {
        return;
    };
    want(net, id);
    let tex = texture(ui.ctx(), net, id);
    if let Some(Err(e)) = &tex {
        // Unreadable here: still a file, still openable where it can be read.
        file_chip(ui, net, f).on_hover_text(e.as_str());
        return;
    }
    let natural = match &tex {
        Some(Ok(t)) => t.size_vec2(),
        _ => {
            let dim = |k: &str| {
                f.get(k)
                    .and_then(Value::as_f64)
                    .filter(|v| *v > 0.0)
                    .map(|v| v as f32)
            };
            dim("width")
                .zip(dim("height"))
                .map_or(Vec2::new(THUMB_W, THUMB_H * 0.75), |(w, h)| Vec2::new(w, h))
        }
    };
    let scale = (THUMB_W / natural.x).min(THUMB_H / natural.y).min(1.0);
    let shown = (natural * scale).max(Vec2::splat(space::XXL));
    let (rect, response) = ui.allocate_exact_size(shown, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Open image {name}"))
    });
    let response = motion::operable(ui, response, radius::MD as f32);
    let p = ui.painter();
    match &tex {
        Some(Ok(t)) => egui::Image::new((t.id(), shown))
            .corner_radius(radius::MD)
            .paint_at(ui, rect),
        _ => {
            p.rect_filled(rect, radius::MD as f32, colour::INSET());
            glyph::evidence(p, rect.center(), text::HEADING, "doc", colour::TEXT_FAINT());
        }
    }
    let hot = response.hovered() || response.has_focus();
    p.rect_stroke(
        rect,
        radius::MD as f32,
        egui::Stroke::new(
            1.0,
            if hot {
                colour::LINE_STRONG()
            } else {
                colour::LINE_SOFT()
            },
        ),
        egui::StrokeKind::Inside,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let response = response.on_hover_text(name);
    if response.clicked() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(LIGHTBOX), (id.to_owned(), name.to_owned())));
    }
}

/// A file that is not an image: a page mark, its name and size. A click
/// opens it with the Mac's own viewer, once its bytes are here.
fn file_chip(ui: &mut egui::Ui, net: &mut Net, f: &Value) -> egui::Response {
    let id = str_of(f, "id").unwrap_or_default().to_owned();
    let name = str_of(f, "name").unwrap_or("file");
    let size = f
        .get("size")
        .and_then(Value::as_i64)
        .map(file_size)
        .unwrap_or_default();
    let words = if size.is_empty() {
        name.to_owned()
    } else {
        format!("{name} \u{00B7} {size}")
    };
    let galley = ui.painter().layout_no_wrap(
        words.clone(),
        egui::FontId::proportional(text::SMALL),
        colour::TEXT_2(),
    );
    let height = size::CONTROL;
    let width = (galley.size().x + text::BODY + space::SM * 2.0 + space::XS).min(THUMB_W * 1.5);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Open {name}"))
    });
    let response = motion::operable_sm(ui, response);
    let hot = response.hovered() || response.has_focus();
    let p = ui.painter();
    p.rect_filled(
        rect,
        radius::SM as f32,
        if hot {
            colour::GLASS_HOVER()
        } else {
            colour::GLASS()
        },
    );
    p.rect_stroke(
        rect,
        radius::SM as f32,
        egui::Stroke::new(
            1.0,
            if hot {
                colour::EDGE_HI_HOVER()
            } else {
                colour::EDGE_MID()
            },
        ),
        egui::StrokeKind::Inside,
    );
    let icon = egui::pos2(rect.left() + space::SM + text::BODY / 2.0, rect.center().y);
    glyph::evidence(p, icon, text::BODY, "doc", colour::TEXT_MUTED());
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(icon.x + text::BODY / 2.0 + space::XS, rect.top()),
        rect.max - Vec2::new(space::SM, 0.0),
    );
    let shown = w::truncated(
        ui,
        &words,
        egui::FontId::proportional(text::SMALL),
        colour::TEXT_2(),
        text_rect.width(),
    );
    p.galley(
        egui::pos2(text_rect.left(), rect.center().y - shown.size().y / 2.0),
        shown,
        colour::TEXT_2(),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() && !id.is_empty() {
        want(net, &id);
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(OPENING), (id, name.to_owned())));
    }
    response
}

/// A file chip clicked: once its bytes land, write them where the Mac can
/// open them and hand the file over.
pub(super) fn open_pending(ctx: &egui::Context, net: &Net) {
    let key = egui::Id::new(OPENING);
    let Some((id, name)) = ctx.data(|d| d.get_temp::<(String, String)>(key)) else {
        return;
    };
    let Some(got) = net.bytes(&file_key(&id)) else {
        return;
    };
    ctx.data_mut(|d| d.remove::<(String, String)>(key));
    let written = got.clone().and_then(|bytes| {
        let dir = std::env::temp_dir().join("loop-files");
        let safe: String = name
            .chars()
            .map(|c| if c == '/' || c == '\\' { '-' } else { c })
            .collect();
        let path = dir.join(format!("{}-{safe}", &id[..8.min(id.len())]));
        std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(&path, bytes.as_slice()))
            .map_err(|e| e.to_string())?;
        Ok(path)
    });
    match written {
        Ok(path) => super::mrkdwn::open(ctx, &path.display().to_string()),
        Err(e) => w::toast(ctx, format!("Could not open {name}: {e}"), true),
    }
}

/// The full image over the page, with a close button; Escape or a click
/// outside closes it too.
pub(super) fn lightbox(ctx: &egui::Context, net: &Net) {
    let key = egui::Id::new(LIGHTBOX);
    let Some((id, name)) = ctx.data(|d| d.get_temp::<(String, String)>(key)) else {
        return;
    };
    let tex = texture(ctx, net, &id);
    let screen = ctx.content_rect();
    let room = Vec2::new(screen.width() * 0.8, screen.height() * 0.72);
    let natural = match &tex {
        Some(Ok(t)) => t.size_vec2(),
        _ => Vec2::new(THUMB_W * 2.0, THUMB_H * 2.0),
    };
    let shown = natural * (room.x / natural.x).min(room.y / natural.y).min(1.0);
    let mut close = false;
    let modal = super::agents::dialog(
        ctx,
        LIGHTBOX,
        shown.x.max(super::agents::DIALOG_W * 0.8),
        |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = w::ghost(ui, "Close").clicked();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&name)
                                    .size(text::HEADING)
                                    .family(egui::FontFamily::Name(theme::SEMIBOLD.into()))
                                    .color(colour::TEXT()),
                            )
                            .truncate(),
                        );
                    });
                });
            });
            ui.add_space(space::MD);
            match &tex {
                Some(Ok(t)) => {
                    ui.vertical_centered(|ui| {
                        let r = ui.add(egui::Image::new((t.id(), shown)).corner_radius(radius::MD));
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Image, true, name.as_str())
                        });
                    });
                }
                Some(Err(e)) => w::error(ui, e),
                None => w::loading(ui, "Loading image"),
            }
        },
    );
    if close || modal.should_close() {
        ctx.data_mut(|d| d.remove::<(String, String)>(key));
    }
}

/// "Filed by Slack Agent — looks like a bug: … · 0.86".
fn filed_by(ui: &mut egui::Ui, src: &Value) {
    let agent = str_of(src, "agentName")
        .or_else(|| src.get("agent").and_then(|a| str_of(a, "name")))
        .unwrap_or("an intake agent");
    let mut line = format!("Filed by {agent}");
    if let Some(reason) = str_of(src, "reason")
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        line += &format!(" \u{2014} {reason}");
    }
    let confidence = src.get("confidence").and_then(Value::as_f64);
    if let Some(c) = confidence {
        line += &format!(" \u{00B7} {c:.2}");
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::XS;
        w::agent_mark(ui, text::BODY);
        // Wraps: an agent's reason can run long, and an unwrapped line in a
        // horizontal row widens the whole column and pushes the rail off-screen.
        let r = ui.add(
            egui::Label::new(
                RichText::new(line)
                    .size(text::SMALL)
                    .color(colour::TEXT_MUTED()),
            )
            .wrap(),
        );
        if confidence.is_some() {
            r.on_hover_text("The last figure is how sure the agent was, from 0 to 1.");
        }
    });
}

// ------------------------------------------------------------------ category

/// The category chip, and — for someone who may edit it — a menu that sets
/// it. Returns the category picked this frame. Without a category, an
/// editor gets a quiet "Category" chip to set one; a reader gets nothing.
pub(super) fn category_chip(
    ui: &mut egui::Ui,
    current: Option<&str>,
    editable: bool,
) -> Option<String> {
    let chip = match current {
        Some(v) => c::chip(ui, category_label(v), category_tone(v), false),
        None if editable => c::chip(ui, "Category", c::Tone::Neutral, false),
        None => return None,
    };
    if !editable {
        return None;
    }
    let id = chip.id.with("pick");
    let r = ui.interact(chip.rect, id, Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::ComboBox,
            true,
            format!("Category: {}", current.map_or("none", category_label)),
        )
    });
    let r = motion::operable_sm(ui, r);
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_stroke(
            chip.rect,
            radius::SM as f32,
            egui::Stroke::new(1.0, colour::LINE_STRONG()),
            egui::StrokeKind::Inside,
        );
    }
    let mut picked = None;
    viz::click_menu(&r, |ui| {
        for (value, label) in CATEGORIES {
            if viz::menu_choice(ui, label, current == Some(value)) && current != Some(value) {
                picked = Some(value.to_owned());
            }
        }
    });
    picked
}

// ------------------------------------------------------------------ decisions

/// The task page's decision: Accept as a secondary button, Dismiss as a ghost
/// beside it. Accept into another project lives in the page's ⋯ menu, which
/// draws the same items as a row's right-click. Right to left: call from a
/// right-to-left layout.
pub(super) fn page_actions(ui: &mut egui::Ui, t: &Value) -> Option<Pick> {
    let into = suggested(t);
    let hover = match into.as_ref().map(|(_, n)| n.as_str()).or(str_of(t, "projectName").filter(|n| !n.is_empty())) {
        Some(p) => format!("Make it an open task in {p}"),
        None => "Make it an open task, in no project".to_owned(),
    };
    let mut pick = None;
    if w::keyed(ui, "Accept", "A", w::Emphasis::Primary, true)
        .on_hover_text(hover)
        .clicked()
    {
        pick = Some(Pick::Accept(into));
    }
    if w::keyed(ui, "Dismiss", "D", w::Emphasis::Ghost, true)
        .on_hover_text("Drop it, with an optional reason")
        .clicked()
    {
        pick = Some(Pick::Dismiss);
    }
    pick
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}
