//! The controls over a YouTube video (yt-rs), as youtube.com has them: playing, the volume
//! and the time on the left of a bar under the seek line, and on its right autoplay,
//! subtitles, the video's settings and how large it shows. The watch page and full screen
//! have the same one.

use std::time::{Duration, Instant};

use egui::{Color32, Pos2, Rect, Response, Sense, Ui, pos2, vec2};

use super::widgets::{self, named};
use super::{Action, App, Sleep, pointer_hide};
use crate::model::Track;
use crate::theme::{self, icon};
use crate::tube::{Chapter, Quality};

/// How much of the video's bottom the controls take: subtitles stay above it.
pub(super) const HEIGHT: f32 = 76.0;
/// The bar's distance from the video's edges, its height, and a button's width on its right.
const EDGE: f32 = 12.0;
const TALL: f32 = 40.0;
const CELL: f32 = 44.0;
/// How far the volume's plate opens for its slider.
const VOLUME: f32 = 84.0;
const MENU_W: f32 = 304.0;
const ROW: f32 = 42.0;
/// How far it has played, and the mark on what plays in high definition: red on any video,
/// where the app's accent may follow the picture's colours.
const RED: Color32 = Color32::from_rgb(255, 0, 51);

// Lucide's (ISC), which the icon font's subset hasn't got.
const CAPTIONS: &str = "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM7 15h4M15 15h2M7 11h2M13 11h4";
const AUDIO_LINES: &str = "M2 10v3M6 6v11M10 3v18M14 8v7M18 5v13M22 10v3";
const MOON: &str = "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9z";
const GAUGE: &str = "M12 14l4-4M3.34 19a10 10 0 1 1 17.32 0";
// Drawn for this: a screen with arrows out to its sides, and in from them.
const WIDEN: &str = "M4 5h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM9 9.5L6.5 12L9 14.5M15 9.5L17.5 12L15 14.5";
const NARROW: &str = "M4 5h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM6.5 9.5L9 12L6.5 14.5M17.5 9.5L15 12L17.5 14.5";

/// How much of the bar shows, 0 to 1: all of it while the pointer moves over the video,
/// rests on the bar or has a menu open, and while the video is paused.
pub(super) fn shown(app: &App, ui: &Ui, stage: Rect) -> f32 {
    let ctx = ui.ctx();
    let id = egui::Id::unique("video-bar-moved");
    let now = ui.input(|i| i.time);
    let over = ui.rect_contains_pointer(stage);
    if over && pointer_hide::stirred(ctx) {
        ctx.data_mut(|d| d.insert_temp(id, now));
    }
    let still = now - ctx.data(|d| d.get_temp::<f64>(id)).unwrap_or(f64::NEG_INFINITY);
    let on_bar = over && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| p.y >= stage.bottom() - HEIGHT);
    let held = on_bar || app.seek_drag.is_some() || egui::Popup::is_any_open(ctx) || !(app.playing() || app.buffering);
    let fresh = over && still < pointer_hide::STILL_SECS;
    if fresh && !held {
        ctx.request_repaint_after(Duration::from_secs_f64(pointer_hide::STILL_SECS - still + 0.02));
    }
    theme::anim_bool(ctx, "video-bar", held || fresh, 0.16)
}

/// Over the video's middle for a moment once it's paused or played: which of the two.
pub(super) fn flash(ui: &Ui, center: Pos2, video: &str, playing: bool) {
    const SECS: f64 = 0.5;
    let id = egui::Id::unique("video-bar-flash");
    let now = ui.input(|i| i.time);
    let was = ui.data(|d| d.get_temp::<(String, bool, f64)>(id));
    let since = match &was {
        Some((v, p, since)) if v == video && *p == playing => *since,
        // Another video's start is no news.
        _ => {
            let since = if was.is_some_and(|(v, ..)| v == video) { now } else { f64::NEG_INFINITY };
            ui.data_mut(|d| d.insert_temp(id, (video.to_owned(), playing, since)));
            since
        }
    };
    let t = ((now - since) / SECS) as f32;
    if t < 1.0 {
        let grown = 1.0 + 0.35 * theme::ease_out(t);
        ui.painter().circle_filled(center, 34.0 * grown, theme::shade(0.55 * (1.0 - t)));
        widgets::play_pause_glyph(ui, center, 12.0 * grown, theme::with_alpha(Color32::WHITE, 1.0 - t), !playing);
        ui.ctx().request_repaint();
    }
}

/// The buttons on the bar's right, from the left.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cell {
    Autoplay,
    Captions,
    Settings,
    Pip,
    /// Full screen only: the video cut to fill it.
    Fill,
    /// The watch page only: the video as wide as the page.
    Theater,
    Full,
}

/// All but those of no use here (`idle`), as far as there's `room`: the ones with a key, or
/// another way to them, go first.
fn cells(room: usize, idle: &[Cell]) -> Vec<Cell> {
    let mut cells = vec![Cell::Autoplay, Cell::Captions, Cell::Settings, Cell::Pip, Cell::Fill, Cell::Theater, Cell::Full];
    cells.retain(|c| !idle.contains(c));
    for spare in [Cell::Pip, Cell::Autoplay, Cell::Theater, Cell::Fill, Cell::Captions] {
        if cells.len() > room {
            cells.retain(|c| *c != spare);
        }
    }
    cells
}

/// The bar along the bottom of `stage`, `shown` as far as it has come. True when the button
/// into full screen, or with `full` out of it, was clicked.
pub(super) fn show(app: &mut App, ui: &mut Ui, stage: Rect, track: &Track, chapters: &[Chapter], shown: f32, full: bool) -> bool {
    let ctx = ui.ctx().clone();
    // Dark over the video, whatever the pages are.
    let was = theme::set_mode(&ctx, false);
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(stage));
    bar.multiply_opacity(shown);
    let clicked = bar_contents(app, &mut bar, stage, track, chapters, full);
    theme::set_mode(&ctx, was);
    clicked
}

fn bar_contents(app: &mut App, ui: &mut Ui, stage: Rect, track: &Track, chapters: &[Chapter], full: bool) -> bool {
    let row = Rect::from_min_max(pos2(stage.left() + EDGE, stage.bottom() - EDGE - TALL), pos2(stage.right() - EDGE, stage.bottom() - EDGE));
    let (pos, total) = super::nowplaying::song_times(app, track);
    let mut x = row.left();
    let mut take = |w: f32| {
        let r = Rect::from_min_size(pos2(x, row.top()), vec2(w, TALL));
        x += w + 8.0;
        r
    };

    let playing = app.playing() || app.buffering;
    let name = if playing { crate::tr!("ui-pause") } else { crate::tr!("ui-play") };
    // Full screen has no player bar under it, so the videos before and after are here.
    let at = take(if full { TALL * 3.0 } else { TALL });
    plate(ui, at, "video-bar-play");
    let third = |i: f32| if full { Rect::from_min_size(at.min + vec2(TALL * i, 0.0), egui::Vec2::splat(TALL)) } else { at };
    if full {
        if glyph_button(ui, third(0.0), "video-bar-prev", icon::SKIP_BACK, crate::tr!("ui-previous")).clicked() {
            app.prev();
        }
        if glyph_button(ui, third(2.0), "video-bar-next", icon::SKIP_FORWARD, crate::tr!("ui-next")).clicked() {
            app.next();
        }
    }
    if button(ui, third(1.0), "video-bar-toggle", &with_key(name, "K")).clicked() {
        app.actions.push(Action::TogglePlay);
    }
    widgets::play_pause_glyph(ui, third(1.0).center(), 8.5, Color32::WHITE, playing);

    volume(app, ui, &mut take);

    if total > 0.0 {
        let font = theme::semibold(13.5);
        let g = widgets::time_galley(ui, &super::fmt_running(pos, total, app.time_left), font.clone(), Color32::WHITE);
        // As wide as it gets, with all the time left, so nothing moves as it runs.
        let w = widgets::time_galley(ui, &super::fmt_running(0.0, total, true), font, Color32::WHITE).size().x;
        let at = take(w + 28.0);
        plate(ui, at, "video-bar-time");
        widgets::time_toggle(ui, at, pos2(at.left() + 14.0, at.center().y - g.size().y / 2.0), g, [Color32::WHITE; 2], &mut app.time_left);
    }

    let ours = super::tube::is_ours(app, &track.id);
    let mut idle = vec![if full { Cell::Theater } else { Cell::Fill }];
    if !ours {
        idle.push(Cell::Captions);
    }
    if !app.tube.roomy {
        idle.push(Cell::Theater);
    }
    let cells = cells(((row.right() - x - 8.0) / CELL).max(0.0) as usize, &idle);
    let at = Rect::from_min_max(pos2(row.right() - CELL * cells.len() as f32 - 8.0, row.top()), row.max);
    plate(ui, at, "video-bar-right");
    let mut clicked = false;
    for (i, cell) in cells.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(at.left() + 4.0 + CELL * i as f32, at.top()), vec2(CELL, TALL));
        match cell {
            Cell::Autoplay => autoplay(app, ui, r),
            Cell::Captions => {
                // Faint once it's known there are none.
                let none = !app.tube.captions.failed && super::tube::choices(app).is_some_and(|c| c.captions.is_empty());
                let on = app.tube.captions.on && !none;
                if path_button(ui, r, "video-bar-captions", CAPTIONS, if none { 0.45 } else { 1.0 }, &with_key(crate::tr!("tube-captions"), "C")).clicked() {
                    super::tube::toggle_captions(app);
                }
                if on {
                    let line = Rect::from_center_size(pos2(r.center().x, r.bottom() - 5.0), vec2(20.0, 2.5));
                    ui.painter().rect_filled(line, 1.25, RED);
                }
            }
            Cell::Settings => settings(app, ui, r, row, stage, ours),
            Cell::Pip => {
                if glyph_button(ui, r, "video-bar-pip", icon::PICTURE_IN_PICTURE, &with_key(crate::tr!("player-pip"), "Ctrl+M")).clicked() {
                    app.actions.push(Action::Mini(true));
                }
            }
            Cell::Fill => {
                let name = if app.video_fill { crate::tr!("player-fit-video") } else { crate::tr!("player-fill-video") };
                if path_button(ui, r, "video-bar-fill", if app.video_fill { NARROW } else { WIDEN }, 1.0, &with_key(name, "Z")).clicked() {
                    super::nowplaying::set_video_fill(app, !app.video_fill);
                }
            }
            Cell::Theater => {
                let (d, name) = if app.tube.theater { (NARROW, crate::tr!("tube-default-view")) } else { (WIDEN, crate::tr!("tube-theater")) };
                if path_button(ui, r, "video-bar-theater", d, 1.0, &with_key(name, "T")).clicked() {
                    app.tube.theater = !app.tube.theater;
                }
            }
            Cell::Full => {
                let (glyph, name) = if full { (icon::SHRINK, crate::tr!("player-exit-full-screen")) } else { (icon::EXPAND, crate::tr!("player-full-screen")) };
                clicked = glyph_button(ui, r, "video-bar-full", glyph, &with_key(name, "F")).clicked();
            }
        }
    }

    // Last, so its times and chapters show over the rest.
    let line_y = row.top() - 11.0;
    let hit = Rect::from_x_y_ranges(row.x_range(), line_y - 8.0..=line_y + 8.0);
    super::nowplaying::seek_line(app, ui, hit, ui.scope_id().with("video-bar-seek"), (pos, total), RED, chapters);
    clicked
}

fn with_key(action: &str, key: &str) -> String {
    crate::tr!("player-with-shortcut", action = action, key = key)
}

/// The dark plate under some of the controls. It takes the clicks between them, which
/// would pause the video.
fn plate(ui: &Ui, rect: Rect, salt: &str) {
    ui.interact(rect, ui.scope_id().with(salt), Sense::click());
    ui.painter().rect_filled(rect, TALL / 2.0, theme::shade(0.5));
}

fn button(ui: &Ui, rect: Rect, salt: &str, name: &str) -> Response {
    let resp = named(ui.interact(rect, ui.scope_id().with(salt), Sense::click()), name).on_hover_cursor(egui::CursorIcon::PointingHand);
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let lit = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered() || open, 0.12);
    let inner = rect.shrink(4.0);
    ui.painter().rect_filled(inner, inner.height() / 2.0, theme::with_alpha(Color32::WHITE, 0.14 * lit));
    widgets::focus_ring(ui, &resp, inner, inner.height() / 2.0);
    // Its name would lie over its own menu.
    if open { resp } else { resp.on_hover_text(name) }
}

fn glyph_button(ui: &Ui, rect: Rect, salt: &str, glyph: char, name: &str) -> Response {
    let resp = button(ui, rect, salt, name);
    widgets::icon_at(ui, rect.center(), glyph, 20.0, Color32::WHITE);
    resp
}

fn path_button(ui: &Ui, rect: Rect, salt: &str, d: &'static str, strength: f32, name: &str) -> Response {
    let resp = button(ui, rect, salt, name);
    super::vector::lucide(ui, d, rect.center(), 21.0, theme::with_alpha(Color32::WHITE, strength));
    resp
}

/// The speaker, its plate opening for a slider while the pointer's on it.
fn volume(app: &mut App, ui: &mut Ui, take: &mut impl FnMut(f32) -> Rect) {
    let id = egui::Id::unique("video-bar-volume");
    let was = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let t = theme::anim_bool(ui.ctx(), id.with("t"), was, 0.16);
    let at = take(TALL + VOLUME * t);
    // A slider being dragged keeps it open off the plate.
    let open = ui.rect_contains_pointer(at) || was && ui.input(|i| i.pointer.any_down());
    if open != was {
        ui.data_mut(|d| d.insert_temp(id, open));
        ui.ctx().request_repaint();
    }
    plate(ui, at, "video-bar-volume");
    let vol = app.audio.volume();
    let glyph = if vol == 0.0 { icon::VOLUME_X } else if vol < 0.5 { icon::VOLUME_1 } else { icon::VOLUME_2 };
    let name = if vol > 0.0 { crate::tr!("ui-mute") } else { crate::tr!("ui-unmute") };
    if glyph_button(ui, at.with_max_x(at.left() + TALL), "video-bar-mute", glyph, &with_key(name, "M")).clicked() {
        super::mini::toggle_mute(app, ui.ctx());
    }
    if t > 0.4 {
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(at));
        inside.multiply_opacity(t);
        let slider = Rect::from_min_size(pos2(at.left() + TALL + 2.0, at.center().y - 10.0), vec2((VOLUME * t - 18.0).max(8.0), 20.0));
        super::shell::volume_slider(app, &mut inside, slider, "video-bar-slider");
    }
}

/// The switch for what plays next, its knob showing play while it's on.
fn autoplay(app: &mut App, ui: &Ui, rect: Rect) {
    let name = if app.autoplay { crate::tr!("tube-autoplay-on") } else { crate::tr!("tube-autoplay-off") };
    let resp = button(ui, rect, "video-bar-autoplay", name);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, app.autoplay, name));
    let t = theme::anim_bool(ui.ctx(), resp.id.with("on"), app.autoplay, 0.15);
    let track = Rect::from_center_size(rect.center(), vec2(30.0, 12.0));
    ui.painter().rect_filled(track, 6.0, theme::with_alpha(Color32::WHITE, 0.3 + 0.25 * t));
    let knob = pos2(egui::lerp(track.left() + 7.0..=track.right() - 7.0, t), track.center().y);
    ui.painter().circle_filled(knob, 9.0, Color32::WHITE);
    widgets::play_pause_glyph(ui, knob, 4.0, Color32::from_gray(20), !app.autoplay);
    if resp.clicked() {
        app.autoplay = !app.autoplay;
    }
}

// ---------------------------------------------------------------------------- settings

/// What the gear's menu shows: its rows, or one of the lists they open.
#[derive(Clone, Copy, Default, PartialEq)]
enum Panel {
    #[default]
    Rows,
    Audio,
    Captions,
    Sleep,
    Speed,
    Quality,
}

/// The gear, and the menu above it.
fn settings(app: &mut App, ui: &Ui, rect: Rect, row: Rect, stage: Rect, ours: bool) {
    let gear = glyph_button(ui, rect, "video-bar-settings", icon::SETTINGS, crate::tr!("settings-title"));
    let ctx = ui.ctx();
    if gear.clicked() {
        super::tube::ask_again(app);
    }
    if let Some(p) = playing_at(app).filter(|&p| p >= 1080) {
        let mark = Rect::from_center_size(rect.center() + vec2(11.0, -8.0), vec2(17.0, 11.0));
        ui.painter().rect_filled(mark, 2.5, RED);
        let g = widgets::galley(ui, if p >= 2160 { "4K" } else { "HD" }, theme::bold(8.0), Color32::WHITE, 20.0);
        ui.painter().galley(mark.center() - g.size() / 2.0, g, Color32::WHITE);
    }
    let id = egui::Id::unique("video-bar-panel");
    let open = egui::Popup::is_id_open(ctx, egui::Popup::default_response_id(&gear));
    // What the video has is asked for by then (`tube::follow_captions`).
    app.tube.captions.listed = open;
    if !open {
        ctx.data_mut(|d| d.remove::<Panel>(id));
    }
    let tallest = (row.top() - stage.top() - 42.0).max(150.0);
    let frame = egui::Frame::new().fill(Color32::from_rgba_unmultiplied(20, 20, 22, 240)).corner_radius(12).inner_margin(egui::Margin::symmetric(0, 6));
    widgets::menu_popup(&gear)
        .anchor(row)
        .align(egui::RectAlign::TOP_END)
        .align_alternatives(&[])
        .gap(18.0)
        .frame(frame)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(MENU_W);
            ui.spacing_mut().item_spacing.y = 0.0;
            let panel = ui.data(|d| d.get_temp::<Panel>(id)).unwrap_or_default();
            let title = match panel {
                Panel::Rows => None,
                Panel::Audio => Some(crate::tr!("tube-audio-track")),
                Panel::Captions => Some(crate::tr!("tube-captions")),
                Panel::Sleep => Some(crate::tr!("tube-sleep")),
                Panel::Speed => Some(crate::tr!("tube-speed")),
                Panel::Quality => Some(crate::tr!("tube-quality")),
            };
            let mut to = panel;
            if title.is_some_and(|t| heading(ui, t)) {
                to = Panel::Rows;
            }
            let tallest = tallest - if title.is_some() { ROW + 7.0 } else { 0.0 };
            egui::ScrollArea::vertical().id_salt(("video-bar-panel", panel as u8)).max_height(tallest).min_scrolled_height(tallest).show(ui, |ui| {
                let done = match panel {
                    Panel::Rows => {
                        if let Some(p) = rows(app, ui, ours) {
                            to = p;
                        }
                        false
                    }
                    Panel::Audio => audio(app, ui),
                    Panel::Captions => captions(app, ui),
                    Panel::Sleep => sleep(app, ui),
                    Panel::Speed => {
                        speed(app, ui);
                        false
                    }
                    Panel::Quality => quality(app, ui),
                };
                if done {
                    to = Panel::Rows;
                }
            });
            if to != panel {
                ui.data_mut(|d| d.insert_temp(id, to));
                ui.ctx().request_repaint();
            }
        });
}

/// The height the video plays at, by the name YouTube has for it.
fn playing_at(app: &App) -> Option<u32> {
    let height = app.video.as_ref().and_then(|(_, p, _)| p.as_ref()).map(crate::video::Player::height).filter(|&h| h > 0)?;
    let listed = super::tube::choices(app).and_then(|c| c.qualities.iter().find(|q| q.height == height));
    Some(listed.map_or(height, |q| q.p))
}

/// The one of `qualities`, the tallest first, that plays with at most `most` asked for.
fn chosen(qualities: &[Quality], most: u32) -> Option<&Quality> {
    qualities.iter().find(|q| q.p <= most).or(qualities.last())
}

fn quality_name(q: &Quality) -> String {
    if q.fps > 30 { format!("{}p{}", q.p, q.fps) } else { format!("{}p", q.p) }
}

/// The heights to pick from: the video's, or before they're known (and for a song's video,
/// which isn't asked about) all there are.
fn qualities(app: &App) -> Vec<Quality> {
    match super::tube::choices(app) {
        Some(c) if !c.qualities.is_empty() => c.qualities.clone(),
        _ => super::video_qualities().map(|p| Quality { p, fps: 0, height: p }).collect(),
    }
}

/// The speed the video plays at.
fn speed_now(app: &App) -> f32 {
    if app.tempo_in_use() { app.speed } else { 1.0 }
}

fn speed_name(speed: f32) -> String {
    if (speed - 1.0).abs() < 0.001 { crate::tr!("tube-speed-normal").to_owned() } else { super::pages::times(speed) }
}

fn minutes(m: u64) -> String {
    crate::tr!("player-sleep-minutes", minutes = m)
}

/// The menu's first page: each setting and what it's at. The one clicked.
fn rows(app: &App, ui: &mut Ui, ours: bool) -> Option<Panel> {
    let mut to = None;
    let known = super::tube::choices(app);
    if let Some(c) = known.filter(|c| !c.audio.is_empty()) {
        let picked = app.current_id().and_then(|id| app.backend.audio_track(id));
        let name = c.audio.iter().find(|a| picked.as_ref().map_or(a.own, |p| *p == a.id)).map_or("", |a| a.name.as_str());
        if menu_row(ui, Mark::Path(AUDIO_LINES), crate::tr!("tube-audio-track"), Some(name)) {
            to = Some(Panel::Audio);
        }
    }
    if ours {
        let c = &app.tube.captions;
        let track = known.filter(|_| c.on).and_then(|k| crate::tube::pick_track(&k.captions, &c.lang));
        if menu_row(ui, Mark::Path(CAPTIONS), crate::tr!("tube-captions"), Some(track.map_or(crate::tr!("tube-captions-off"), |t| t.name.as_str()))) {
            to = Some(Panel::Captions);
        }
    }
    let left = match app.sleep {
        None => crate::tr!("player-sleep-off").to_owned(),
        Some(Sleep::SongEnd) => crate::tr!("tube-sleep-end").to_owned(),
        Some(Sleep::At(at)) => minutes(at.saturating_duration_since(Instant::now()).as_secs().div_ceil(60)),
    };
    if menu_row(ui, Mark::Path(MOON), crate::tr!("tube-sleep"), Some(&left)) {
        to = Some(Panel::Sleep);
    }
    if menu_row(ui, Mark::Path(GAUGE), crate::tr!("tube-speed"), Some(&speed_name(speed_now(app)))) {
        to = Some(Panel::Speed);
    }
    let all = qualities(app);
    let name = chosen(&all, app.video_quality).map(quality_name).unwrap_or_default();
    if menu_row(ui, Mark::Path(super::vector::SLIDERS_HORIZONTAL), crate::tr!("tube-quality"), Some(&name)) {
        to = Some(Panel::Quality);
    }
    to
}

/// The video's own sound, or a dub. True once one is picked.
fn audio(app: &mut App, ui: &mut Ui) -> bool {
    let Some(id) = app.current_id().map(str::to_owned) else { return true };
    let tracks = super::tube::choices(app).map(|c| c.audio.clone()).unwrap_or_default();
    let now = app.backend.audio_track(&id);
    let mut picked = None;
    for t in tracks {
        let on = now.as_ref().map_or(t.own, |n| *n == t.id);
        if menu_row(ui, Mark::Check(on), &t.name, None) {
            picked = Some((!on, (!t.own).then_some(t.id)));
        }
    }
    let Some((another, track)) = picked else { return false };
    if another {
        app.backend.set_audio_track(&id, track);
        app.reopen();
    }
    true
}

/// Off, each language the video has, and a second language under it. True once the first
/// is picked.
fn captions(app: &mut App, ui: &mut Ui) -> bool {
    let known = super::tube::choices(app).map(|c| c.captions.clone());
    let none = super::tube::no_captions(app);
    let c = &mut app.tube.captions;
    if menu_row(ui, Mark::Check(!c.on), crate::tr!("tube-captions-off"), None) {
        c.on = false;
        return true;
    }
    let Some(tracks) = known else {
        note(ui, crate::tr!("ui-loading"));
        ui.ctx().request_repaint_after(Duration::from_millis(100));
        return false;
    };
    if tracks.is_empty() {
        note(ui, none);
        return false;
    }
    let first = crate::tube::pick_track(&tracks, &c.lang).cloned();
    let shown = first.as_ref().filter(|_| c.on).map(super::tube::caption_key);
    let mut picked = false;
    for t in &tracks {
        if menu_row(ui, Mark::Check(shown.as_deref() == Some(super::tube::caption_key(t).as_str())), &t.name, None) {
            (c.on, c.lang, picked) = (true, t.lang.clone(), true);
        }
    }
    let others: Vec<_> = tracks.iter().filter(|t| first.as_ref().is_some_and(|f| f.lang != t.lang)).collect();
    if c.on && !others.is_empty() {
        divider(ui);
        super::nowplaying::menu_caption(ui, crate::tr!("tube-captions-second"));
        if menu_row(ui, Mark::Check(!others.iter().any(|t| t.lang == c.into)), crate::tr!("tube-captions-off"), None) {
            c.into.clear();
        }
        for t in others {
            if menu_row(ui, Mark::Check(c.into == t.lang), &t.name, None) {
                c.into = t.lang.clone();
            }
        }
    }
    picked
}

/// When it pauses by itself. True once that's picked.
fn sleep(app: &mut App, ui: &mut Ui) -> bool {
    let mut pick = None;
    if menu_row(ui, Mark::Check(app.sleep.is_none()), crate::tr!("player-sleep-off"), None) {
        pick = Some(None);
    }
    for m in [10, 15, 20, 30, 45, 60] {
        if menu_row(ui, Mark::Check(false), &minutes(m), None) {
            pick = Some(Some(Sleep::At(Instant::now() + Duration::from_secs(m * 60))));
        }
    }
    if menu_row(ui, Mark::Check(app.sleep == Some(Sleep::SongEnd)), crate::tr!("tube-sleep-end"), None) {
        pick = Some(Some(Sleep::SongEnd));
    }
    let Some(sleep) = pick else { return false };
    app.set_sleep(sleep);
    true
}

/// `speed` a step of 0.05 up or down (`by`), within what the player goes to.
fn stepped(speed: f32, by: f32) -> f32 {
    use crate::audio::tempo::{MAX_SPEED, MIN_SPEED};
    (((speed / 0.05).round() + by) * 0.05).clamp(MIN_SPEED, MAX_SPEED)
}

/// The speed: a slider with a step at each end, and the usual ones under it.
fn speed(app: &mut App, ui: &mut Ui) {
    use crate::audio::tempo::{MAX_SPEED, MIN_SPEED};
    let now = speed_now(app);
    let mut speed = now;
    let (r, _) = ui.allocate_exact_size(vec2(MENU_W, 48.0), Sense::hover());
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, format!("{now:.2}×"), theme::bold(20.0), Color32::WHITE);
    let (r, _) = ui.allocate_exact_size(vec2(MENU_W, TALL), Sense::hover());
    for (x, sign, by) in [(r.left() + 30.0, "\u{2212}", -1.0), (r.right() - 30.0, "+", 1.0)] {
        let at = Rect::from_center_size(pos2(x, r.center().y), egui::Vec2::splat(34.0));
        if chip(ui, at, sign, 17.0, false).clicked() {
            speed = stepped(now, by);
        }
    }
    let mut middle = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(54.0, 7.0))));
    // White, as the rest of the bar: the slider is drawn in the accent kept here.
    let accent = egui::Id::unique("accent");
    let was = ui.data(|d| d.get_temp::<Color32>(accent));
    ui.data_mut(|d| d.insert_temp(accent, Color32::WHITE));
    super::pages::slider_track(&mut middle, &mut speed, (MIN_SPEED, MAX_SPEED, 0.05), Some(1.0), r.width() - 108.0, crate::tr!("tube-speed"));
    if let Some(was) = was {
        ui.data_mut(|d| d.insert_temp(accent, was));
    }
    let (r, _) = ui.allocate_exact_size(vec2(MENU_W, 52.0), Sense::hover());
    let usual = [1.0, 1.25, 1.5, 1.75, 2.0];
    let w = (MENU_W - 32.0 - 8.0 * (usual.len() - 1) as f32) / usual.len() as f32;
    for (i, v) in usual.into_iter().enumerate() {
        let at = Rect::from_min_size(pos2(r.left() + 16.0 + (w + 8.0) * i as f32, r.top() + 10.0), vec2(w, 32.0));
        if chip(ui, at, &super::pages::times(v), 13.0, (now - v).abs() < 0.001).clicked() {
            speed = v;
        }
    }
    if speed != now {
        app.speed = speed;
        app.tempo_on = true;
    }
}

/// The heights the video comes in. True once one is picked.
fn quality(app: &mut App, ui: &mut Ui) -> bool {
    let all = qualities(app);
    let now = chosen(&all, app.video_quality).map(|q| q.p);
    let mut picked = None;
    for q in &all {
        if menu_row(ui, Mark::Check(now == Some(q.p)), &quality_name(q), None) {
            picked = Some(q.p);
        }
    }
    let Some(p) = picked else { return false };
    super::nowplaying::set_video_quality(app, p);
    true
}

/// What stands before a row's name.
enum Mark {
    Path(&'static str),
    /// A tick on the one that's on.
    Check(bool),
}

/// A row of the menu. With a `value`, what it's at, and an arrow: it opens a list.
fn menu_row(ui: &mut Ui, mark: Mark, name: &str, value: Option<&str>) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(MENU_W, ROW), Sense::click());
    let resp = named(resp, name).on_hover_cursor(egui::CursorIcon::PointingHand);
    let lit = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.1);
    ui.painter().rect_filled(r, 0.0, theme::with_alpha(Color32::WHITE, 0.1 * lit));
    let at = pos2(r.left() + 25.0, r.center().y);
    match mark {
        Mark::Path(d) => super::vector::lucide(ui, d, at, 20.0, Color32::WHITE),
        Mark::Check(on) => {
            if on {
                widgets::icon_at(ui, at, icon::CHECK, 18.0, Color32::WHITE);
            }
        }
    }
    let mut right = r.right() - 16.0;
    if let Some(value) = value {
        widgets::icon_at(ui, pos2(right - 5.0, r.center().y), icon::CHEVRON_RIGHT, 16.0, theme::text_dim());
        let g = widgets::galley(ui, value, theme::regular(13.0), theme::text_dim(), 130.0);
        right -= 18.0 + g.size().x;
        ui.painter().galley(pos2(right, r.center().y - g.size().y / 2.0), g, theme::text_dim());
        right -= 10.0;
    }
    let g = widgets::galley(ui, name, theme::regular(14.0), Color32::WHITE, right - r.left() - 48.0);
    ui.painter().galley(pos2(r.left() + 48.0, r.center().y - g.size().y / 2.0), g, Color32::WHITE);
    widgets::focus_ring(ui, &resp, r.shrink(3.0), 6.0);
    resp.clicked()
}

/// The top of a list: its name, and back to the rows when clicked.
fn heading(ui: &mut Ui, name: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(MENU_W, ROW), Sense::click());
    let resp = named(resp, crate::tr!("nav-back")).on_hover_cursor(egui::CursorIcon::PointingHand);
    let strength = if resp.hovered() { 1.0 } else { 0.8 };
    widgets::icon_at(ui, pos2(r.left() + 25.0, r.center().y), icon::CHEVRON_LEFT, 20.0, theme::with_alpha(Color32::WHITE, strength));
    let g = widgets::galley(ui, name, theme::semibold(14.0), Color32::WHITE, MENU_W - 64.0);
    ui.painter().galley(pos2(r.left() + 48.0, r.center().y - g.size().y / 2.0), g, Color32::WHITE);
    divider(ui);
    resp.clicked()
}

fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(MENU_W, 7.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.top() + 1.0, egui::Stroke::new(1.0, theme::with_alpha(Color32::WHITE, 0.14)));
}

fn note(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(MENU_W, ROW), Sense::hover());
    let g = widgets::galley(ui, text, theme::regular(13.0), theme::text_dim(), MENU_W - 64.0);
    ui.painter().galley(pos2(r.left() + 48.0, r.center().y - g.size().y / 2.0), g, theme::text_dim());
}

fn chip(ui: &Ui, rect: Rect, text: &str, px: f32, on: bool) -> Response {
    let resp = named(ui.interact(rect, ui.scope_id().with(("video-bar-chip", text)), Sense::click()), text).on_hover_cursor(egui::CursorIcon::PointingHand);
    let strength = if on { 1.0 } else if resp.hovered() { 0.22 } else { 0.12 };
    ui.painter().rect_filled(rect, rect.height() / 2.0, theme::with_alpha(Color32::WHITE, strength));
    let color = if on { Color32::BLACK } else { Color32::WHITE };
    let g = widgets::galley(ui, text, theme::semibold(px), color, rect.width());
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_bar_keeps_what_has_no_other_way_to_it() {
        use Cell::*;
        assert_eq!(cells(9, &[Fill]), [Autoplay, Captions, Settings, Pip, Theater, Full]);
        assert_eq!(cells(6, &[Theater]), [Autoplay, Captions, Settings, Pip, Fill, Full]);
        assert_eq!(cells(4, &[Fill]), [Captions, Settings, Theater, Full]);
        assert_eq!(cells(1, &[Fill]), [Settings, Full]);
        assert_eq!(cells(9, &[Fill, Captions, Theater]), [Autoplay, Settings, Pip, Full]);
    }

    #[test]
    fn a_step_lands_on_the_grid_and_stops_at_the_ends() {
        assert!((stepped(1.0, 1.0) - 1.05).abs() < 1e-5);
        assert!((stepped(1.13, -1.0) - 1.1).abs() < 1e-5);
        assert_eq!(stepped(2.0, 1.0), crate::audio::tempo::MAX_SPEED);
        assert_eq!(stepped(0.5, -1.0), crate::audio::tempo::MIN_SPEED);
    }

    #[test]
    fn the_quality_named_is_the_one_that_plays() {
        let has = [Quality { p: 720, fps: 60, height: 720 }, Quality { p: 480, fps: 30, height: 480 }];
        assert_eq!(chosen(&has, 1080).map(quality_name).as_deref(), Some("720p60"));
        assert_eq!(chosen(&has, 480).map(quality_name).as_deref(), Some("480p"));
        assert_eq!(chosen(&has, 144).map(|q| q.p), Some(480));
        assert_eq!(chosen(&[], 1080), None);
    }
}
