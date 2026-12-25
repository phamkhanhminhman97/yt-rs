//! YouTube's own pages (`crate::tube`), beside YouTube Music's: the feed, subscriptions
//! and history, a search, a channel, a playlist, and the watch page, with the video that
//! plays, what it's about, what's related to it and its comments.
//!
//! The pages ask for themselves on the backend's runtime and take the answers here each
//! frame (`pump`): they're no part of `Req` and `Resp`. A video plays as any song does
//! (the queue, the audio engine, and `video::Player` for its picture). The watch page is
//! where that picture shows, whatever the Song/Video switch says elsewhere.

use std::collections::HashSet;

use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{Color32, Rect, RichText, Sense, Ui, Vec2, pos2, vec2};

use super::widgets::{self, named};
use super::{Action, App, Page};
use crate::model::{Link, Thumb, Track};
use crate::theme::{self, icon};
use crate::tube::{self, Cue, Feed, Filter, Item, Kind, More, Span, Tab, To, Video, WATCH_LATER};

/// One of YouTube's pages.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum TubePage {
    /// The account's recommendations; signed out, what's popular.
    Home,
    Subscriptions,
    History,
    Search(String, Filter),
    Channel(String, Tab),
    Playlist(String),
    /// The video that plays, with what goes with it.
    Watch,
}

impl TubePage {
    /// A search with no filters.
    fn search(query: String) -> Self {
        Self::Search(query, Filter::default())
    }

    /// A channel, on its videos.
    pub(super) fn channel(id: String) -> Self {
        Self::Channel(id, Tab::default())
    }

    fn watch_later() -> Self {
        Self::Playlist(WATCH_LATER.to_owned())
    }
}

/// The sidebar's rows for these pages: icon, name, page, and whether it's the one shown.
pub(super) fn nav(shown: &Page) -> [(char, &'static str, Page, bool); 4] {
    let on = |p: &TubePage| matches!(shown, Page::Tube(q) if q == p);
    let later = on(&TubePage::watch_later());
    let browsing = !later && matches!(shown, Page::Tube(TubePage::Home | TubePage::Search(..) | TubePage::Channel(..) | TubePage::Playlist(_) | TubePage::Watch));
    [
        (icon::MONITOR_SPEAKER, crate::tr!("tube-nav-home"), Page::Tube(TubePage::Home), browsing),
        (icon::LIST_CHECKS, crate::tr!("tube-nav-subscriptions"), Page::Tube(TubePage::Subscriptions), on(&TubePage::Subscriptions)),
        (icon::HISTORY, crate::tr!("tube-nav-history"), Page::Tube(TubePage::History), on(&TubePage::History)),
        (icon::CLOCK, crate::tr!("tube-nav-later"), Page::Tube(TubePage::watch_later()), later),
    ]
}

#[derive(Default)]
enum Load {
    #[default]
    Loading,
    Ready,
    Failed(String),
}

/// What stands over a list: who a channel is, what a playlist is.
enum Head {
    None,
    Channel(Box<tube::ChannelPage>),
    Playlist(Box<tube::PlaylistPage>),
}

/// A page's list, as far as it's been fetched.
struct Listing {
    load: Load,
    items: Vec<Item>,
    more: Option<More>,
    /// The next page of it on its way, by its token.
    fetching: Option<String>,
    head: Head,
    /// The request it waits for: an answer to an older one isn't its.
    ask: u64,
}

/// The playing video's watch page.
struct Watching {
    id: String,
    load: Load,
    info: tube::Watch,
    fetching: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Side {
    #[default]
    Related,
    Chapters,
    Comments,
}

enum Answer {
    List { page: TubePage, ask: u64, epoch: u64, got: Result<(Head, Feed), String> },
    More { page: TubePage, token: String, epoch: u64, got: Result<Feed, String> },
    Watch { id: String, got: Result<Box<tube::Watch>, String> },
    Related { id: String, token: String, got: Result<Feed, String> },
    Subscribed { channel: String, on: bool, ok: bool },
    /// A video went into Watch later, or didn't.
    Later { ok: bool },
    Captions { id: String, got: Result<Vec<tube::CaptionTrack>, String> },
    /// A track's lines (`second`: its translation), by their `caption_key`.
    Cues { id: String, key: String, second: bool, got: Result<Vec<Cue>, String> },
}

/// What a click asked for, done once the frame's drawing has let go of the lists.
enum Do {
    Play(Video),
    /// A playlist's videos from one of them on, shuffled or not.
    PlayAll(Vec<Video>, usize, bool),
    Go(TubePage),
    /// The same search on YouTube Music.
    Music(String),
    Load(TubePage),
    More(TubePage),
    RelatedMore,
    Subscribe(String, bool),
    Later(String),
    SignIn,
    Seek(u32),
    Url(String),
    CopyLink(String),
    Fullscreen,
}

/// The pages kept: going back to one of the last few shows it as it was.
const KEPT: usize = 12;
const GAP: f32 = 16.0;
const CARD_MIN: f32 = 250.0;
/// A card's text under its picture: two lines of title, the channel, the views.
const CARD_TEXT: f32 = 92.0;
const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// The subtitles over the video.
#[derive(Default)]
struct Captions {
    on: bool,
    /// The language picked last: the next video's show in it when it has it.
    lang: String,
    /// A second language under the first, where the video has it too. Empty: none.
    into: String,
    /// Their menu is open: what the video has is asked for though they're off.
    listed: bool,
    /// The video `tracks` are of.
    video: Option<String>,
    /// `None` while they're asked for.
    tracks: Option<Vec<tube::CaptionTrack>>,
    /// The lines on show and their translation, each with what it is of (`caption_key`).
    lines: Option<(String, Vec<Cue>)>,
    second: Option<(String, Vec<Cue>)>,
    /// What's been asked for of this video: once each, come or not.
    asked: Vec<String>,
}

/// Which lines these are: of what track.
fn caption_key(track: &tube::CaptionTrack) -> String {
    format!("{}|{}", track.lang, track.auto)
}

pub struct State {
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
    asks: u64,
    /// The account and channel the lists were asked as: another one's aren't its.
    epoch: u64,
    /// Most lately shown first.
    lists: Vec<(TubePage, Listing)>,
    watch: Option<Watching>,
    /// The videos played from these pages this run, which are YouTube's to follow up
    /// (what plays next), not YouTube Music's.
    played: HashSet<String>,
    /// The channels those videos are by: their pages here, not YouTube Music's artist pages.
    channels: HashSet<String>,
    /// What another part of the app asked of these pages, done at the next frame's start.
    todo: Vec<Do>,
    side: Side,
    captions: Captions,
    description_open: bool,
    /// Full screen was entered from the watch page: leaving it comes back there.
    full: bool,
    /// The channel a subscribe or unsubscribe is on its way for.
    subscribing: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Self { tx, rx, asks: 0, epoch: 0, lists: Vec::new(), watch: None, played: HashSet::new(), channels: HashSet::new(), todo: Vec::new(), side: Side::default(), captions: Captions::default(), description_open: false, full: false, subscribing: None }
    }
}

impl State {
    /// With what's kept between runs: whether subtitles are on, and their languages.
    pub(super) fn load(get: impl Fn(&str) -> Option<String>) -> Self {
        let mut state = Self::default();
        let c = &mut state.captions;
        (c.on, c.lang, c.into) = (get("tube_captions").is_some_and(|v| v == "1"), get("tube_caption_lang").unwrap_or_default(), get("tube_caption_into").unwrap_or_default());
        state
    }

    pub(super) fn save(&self, storage: &mut dyn eframe::Storage) {
        let c = &self.captions;
        storage.set_string("tube_captions", if c.on { "1" } else { "0" }.to_owned());
        storage.set_string("tube_caption_lang", c.lang.clone());
        storage.set_string("tube_caption_into", c.into.clone());
    }
}

// ---------------------------------------------------------------------------- asking

/// Run `work` on the backend's runtime; its answer is taken by `pump`.
fn send(app: &App, work: impl Future<Output = Answer> + Send + 'static) {
    let (tx, backend) = (app.tube.tx.clone(), app.backend.clone());
    app.backend.spawn(async move {
        let answer = work.await;
        let _ = tx.send(answer);
        backend.wake();
    });
}

fn listing_mut<'a>(app: &'a mut App, page: &TubePage) -> Option<&'a mut Listing> {
    app.tube.lists.iter_mut().find(|(p, _)| p == page).map(|(_, l)| l)
}

/// The account's own pages have nothing to show signed out.
fn needs_account(page: &TubePage) -> bool {
    matches!(page, TubePage::Subscriptions | TubePage::History) || *page == TubePage::watch_later()
}

/// Ask for `page`'s list from its start. What it showed stays until the new one's here.
fn load(app: &mut App, page: &TubePage) {
    if *page == TubePage::Watch || (needs_account(page) && !app.logged_in) {
        return;
    }
    app.tube.asks += 1;
    let ask = app.tube.asks;
    match listing_mut(app, page) {
        Some(l) => {
            l.ask = ask;
            l.fetching = None;
            if !matches!(l.load, Load::Ready) {
                l.load = Load::Loading;
            }
        }
        None => {
            // Another list of a channel that's here already: who it is stays up meanwhile.
            let head = app.tube.lists.iter().find_map(|(p, l)| match (p, page, &l.head) {
                (TubePage::Channel(have, _), TubePage::Channel(id, _), Head::Channel(c)) if have == id => Some(Head::Channel(c.clone())),
                _ => None,
            });
            app.tube.lists.insert(0, (page.clone(), Listing { load: Load::Loading, items: Vec::new(), more: None, fetching: None, head: head.unwrap_or(Head::None), ask }));
            app.tube.lists.truncate(KEPT);
        }
    }
    let (api, me, page) = (app.backend.api(), app.logged_in, page.clone());
    let epoch = api.epoch();
    send(app, async move {
        let got = match &page {
            TubePage::Home => tube::home(&api, me).await.map(|f| (Head::None, f)),
            TubePage::Subscriptions => tube::subscriptions(&api).await.map(|f| (Head::None, f)),
            TubePage::History => tube::history(&api).await.map(|f| (Head::None, f)),
            TubePage::Search(q, filter) => tube::search(&api, q, *filter, me).await.map(|f| (Head::None, f)),
            TubePage::Channel(id, tab) => tube::channel(&api, id, *tab, me).await.map(|mut c| {
                let videos = std::mem::take(&mut c.videos);
                (Head::Channel(Box::new(c)), videos)
            }),
            TubePage::Playlist(id) => tube::playlist(&api, id, me).await.map(|mut p| {
                let videos = std::mem::take(&mut p.videos);
                (Head::Playlist(Box::new(p)), videos)
            }),
            TubePage::Watch => Ok((Head::None, Feed::default())),
        };
        Answer::List { page, ask, epoch, got: got.map_err(|e| format!("{e:#}")) }
    });
}

/// Ask for the next page of `page`'s list, once.
fn more(app: &mut App, page: &TubePage) {
    let me = app.logged_in;
    let Some(l) = listing_mut(app, page) else { return };
    let Some(at) = l.more.clone().filter(|_| l.fetching.is_none()) else { return };
    l.fetching = Some(at.token.clone());
    let (api, page) = (app.backend.api(), page.clone());
    let epoch = api.epoch();
    send(app, async move {
        let got = tube::more(&api, &at, me).await.map_err(|e| format!("{e:#}"));
        Answer::More { page, token: at.token, epoch, got }
    });
}

fn related_more(app: &mut App) {
    let me = app.logged_in;
    let Some(w) = &mut app.tube.watch else { return };
    let Some(at) = w.info.related.more.clone().filter(|_| w.fetching.is_none()) else { return };
    w.fetching = Some(at.token.clone());
    let (api, id) = (app.backend.api(), w.id.clone());
    send(app, async move {
        let got = tube::more(&api, &at, me).await.map_err(|e| format!("{e:#}"));
        Answer::Related { id, token: at.token, got }
    });
}

/// A page was gone to: its list is asked for unless it's here already.
pub(super) fn visit(app: &mut App, page: &TubePage) {
    match app.tube.lists.iter().position(|(p, _)| p == page) {
        Some(at) => {
            let kept = app.tube.lists.remove(at);
            let failed = matches!(kept.1.load, Load::Failed(_));
            app.tube.lists.insert(0, kept);
            if failed {
                load(app, page);
            }
        }
        None => load(app, page),
    }
}

/// The refresh button, F5, or a click on the page's own row in the sidebar.
pub(super) fn reload(app: &mut App, page: &TubePage) {
    if *page == TubePage::Watch {
        // Its details and what's related, again.
        app.tube.watch = None;
        return;
    }
    load(app, page);
}

/// Every frame: the answers that came, the playing video's own page, and the way back
/// from full screen.
pub(super) fn pump(app: &mut App, ctx: &egui::Context) {
    let epoch = app.backend.api().epoch();
    if epoch != app.tube.epoch {
        // Another account, or signed out: its feed, subscriptions and history go.
        app.tube.epoch = epoch;
        app.tube.lists.clear();
        if let Page::Tube(p) = app.page.clone() {
            visit(app, &p);
        }
    }
    while let Ok(answer) = app.tube.rx.try_recv() {
        took(app, answer);
    }
    for what in std::mem::take(&mut app.tube.todo) {
        apply(app, ctx, what);
    }
    follow(app);
    follow_captions(app);
    // Their menu says so again each frame it's open.
    app.tube.captions.listed = false;
    if app.tube.full && !app.fullscreen {
        app.tube.full = false;
        app.np_open = false;
    }
}

fn took(app: &mut App, answer: Answer) {
    let now = app.tube.epoch;
    match answer {
        Answer::List { page, ask, epoch, got } => {
            if epoch != now {
                return;
            }
            let Some(l) = listing_mut(app, &page).filter(|l| l.ask == ask) else { return };
            match got {
                Ok((head, feed)) => {
                    (l.items, l.more, l.head, l.load) = (feed.items, feed.more, head, Load::Ready);
                }
                // A refresh that failed leaves what was there.
                Err(why) => {
                    log::warn!("tube: {page:?}: {why}");
                    if !matches!(l.load, Load::Ready) {
                        l.load = Load::Failed(why);
                    }
                }
            }
        }
        Answer::More { page, token, epoch, got } => {
            if epoch != now {
                return;
            }
            let Some(l) = listing_mut(app, &page).filter(|l| l.fetching.as_deref() == Some(token.as_str())) else { return };
            l.fetching = None;
            match got {
                Ok(feed) => l.more = append(&mut l.items, feed, &token),
                // The list ends where it is, rather than ask again each frame its end is in view.
                Err(why) => {
                    log::warn!("tube: more of {page:?}: {why}");
                    l.more = None;
                }
            }
        }
        Answer::Watch { id, got } => {
            let Some(w) = app.tube.watch.as_mut().filter(|w| w.id == id) else { return };
            match got {
                Ok(info) => {
                    (w.info, w.load) = (*info, Load::Ready);
                    name_tracks(app, &id);
                }
                Err(why) => {
                    log::warn!("tube: watch page of {id}: {why}");
                    w.load = Load::Failed(why);
                }
            }
        }
        Answer::Related { id, token, got } => {
            let Some(w) = app.tube.watch.as_mut().filter(|w| w.id == id && w.fetching.as_deref() == Some(token.as_str())) else { return };
            w.fetching = None;
            w.info.related.more = match got {
                Ok(feed) => append(&mut w.info.related.items, feed, &token),
                Err(_) => None,
            };
        }
        Answer::Subscribed { channel, on, ok } => {
            app.tube.subscribing.take_if(|c| *c == channel);
            if !ok {
                app.toast(crate::tr!("tube-subscribe-failed"));
                return;
            }
            if let Some(w) = app.tube.watch.as_mut().filter(|w| w.info.channel.as_ref().is_some_and(|c| c.id.as_deref() == Some(channel.as_str()))) {
                w.info.subscribed = Some(on);
            }
            for (_, l) in &mut app.tube.lists {
                if let Head::Channel(c) = &mut l.head
                    && c.id == channel
                {
                    c.subscribed = Some(on);
                }
            }
        }
        Answer::Later { ok } => {
            app.toast(if ok { crate::tr!("tube-later-saved") } else { crate::tr!("tube-later-failed") });
            // Its page, if it's kept, is asked for again when it's next gone to.
            if ok {
                app.tube.lists.retain(|(p, _)| *p != TubePage::watch_later());
            }
        }
        Answer::Captions { id, got } => {
            let c = &mut app.tube.captions;
            if c.video.as_deref() == Some(id.as_str()) {
                // None to be had (or none to be read) is none: its menu says so.
                c.tracks = Some(got.inspect_err(|why| log::warn!("tube: subtitles of {id}: {why}")).unwrap_or_default());
            }
        }
        Answer::Cues { id, key, second, got } => {
            let c = &mut app.tube.captions;
            if c.video.as_deref() != Some(id.as_str()) {
                return;
            }
            match got {
                Ok(cues) if second => c.second = Some((key, cues)),
                Ok(cues) => c.lines = Some((key, cues)),
                Err(why) => log::warn!("tube: subtitles of {id} ({key}): {why}"),
            }
        }
    }
}

/// `feed`'s items after `items`, those not there yet, and where the page after it is
/// asked for: nowhere when it brought nothing new, or only the token it was asked by.
fn append(items: &mut Vec<Item>, feed: Feed, asked_by: &str) -> Option<More> {
    let key = |i: &Item| match i {
        Item::Video(v) => v.id.clone(),
        Item::Channel(c) => c.id.clone(),
        Item::Playlist(p) => p.id.clone(),
    };
    let have: HashSet<String> = items.iter().map(key).collect();
    let before = items.len();
    items.extend(feed.items.into_iter().filter(|i| !have.contains(&key(i))));
    feed.more.filter(|m| items.len() > before && m.token != asked_by)
}

/// A video opened by its id alone (a link) has no name yet. Its watch page gives it one,
/// for the player bar and the system's media controls.
fn name_tracks(app: &mut App, id: &str) {
    let Some(info) = app.tube.watch.as_ref().filter(|w| w.id == id).map(|w| &w.info) else { return };
    app.tube.channels.extend(info.channel.as_ref().and_then(|c| c.id.clone()));
    let mut named = None;
    for t in app.queue.entries.iter_mut().map(|e| &mut e.track).filter(|t| t.id == id && (t.title.is_empty() || t.title == t.id)) {
        if !info.title.is_empty() {
            t.title = info.title.clone();
        }
        if t.artists.is_empty() {
            t.artists.extend(info.channel.clone());
        }
        if t.thumbs.is_empty() {
            t.thumbs.push(Thumb { url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"), width: 480, height: 360 });
        }
        named = Some(t.clone());
    }
    if let Some(t) = named.filter(|_| app.current_id() == Some(id)) {
        app.show_in_media(&t);
    }
}

/// The watch page's details go by what plays: asked for when a video of these pages
/// starts, or any song while the watch page is the one shown.
fn follow(app: &mut App) {
    let Some(id) = app.current_id().map(str::to_owned) else { return };
    if app.tube.watch.as_ref().is_some_and(|w| w.id == id) || !(app.tube.played.contains(&id) || watching(app)) {
        return;
    }
    app.tube.watch = Some(Watching { id: id.clone(), load: Load::Loading, info: tube::Watch::default(), fetching: None });
    app.tube.description_open = false;
    let (api, me) = (app.backend.api(), app.logged_in);
    send(app, async move {
        let got = tube::watch(&api, &id, me).await.map(Box::new).map_err(|e| format!("{e:#}"));
        Answer::Watch { id, got }
    });
}

/// The subtitles go by what plays too: what the video has is asked for once they're on
/// (or their menu is open), then the lines of the language picked, and of the second one.
fn follow_captions(app: &mut App) {
    let Some(id) = app.current_id().filter(|id| app.tube.played.contains(*id) || watching(app)).map(str::to_owned) else { return };
    let c = &mut app.tube.captions;
    if !(c.on || c.listed) {
        return;
    }
    if c.video.as_deref() != Some(id.as_str()) {
        (c.video, c.tracks, c.lines, c.second) = (Some(id.clone()), None, None, None);
        c.asked.clear();
        let api = app.backend.api();
        send(app, async move {
            let got = tube::caption_tracks(&api, &id).await.map_err(|e| format!("{e:#}"));
            Answer::Captions { id, got }
        });
        return;
    }
    let Some(track) = c.tracks.as_deref().filter(|_| c.on).and_then(|t| tube::pick_track(t, &c.lang)).cloned() else { return };
    // The second language, where the video has it and it isn't the first.
    let under = c.tracks.as_deref().and_then(|t| t.iter().filter(|t| t.lang == c.into && t.lang != track.lang).min_by_key(|t| t.auto)).cloned();
    if under.is_none() {
        c.second = None;
    }
    let mut wanted = Vec::new();
    for (second, track) in [(false, Some(track)), (true, under)] {
        let Some(track) = track else { continue };
        let key = caption_key(&track);
        let have = if second { &c.second } else { &c.lines };
        if have.as_ref().is_none_or(|(k, _)| *k != key) && !c.asked.contains(&key) {
            c.asked.push(key.clone());
            wanted.push((key, second, track));
        }
    }
    for (key, second, track) in wanted {
        let id = id.clone();
        send(app, async move {
            let got = tube::cues(&track).await.map_err(|e| format!("{e:#}"));
            Answer::Cues { id, key, second, got }
        });
    }
}

/// The subtitles' lines for now over `picture`: the watch page's, and full screen's.
pub(super) fn paint_captions(app: &App, ui: &Ui, picture: Rect) {
    let c = &app.tube.captions;
    if !c.on || c.video.as_deref() != app.current_id() {
        return;
    }
    let at = app.audio.status.position_smooth().as_secs_f32();
    let first = c.lines.iter().flat_map(|(_, cues)| tube::lines_at(cues, at)).map(|l| (l, false));
    let second = c.second.iter().flat_map(|(_, cues)| tube::lines_at(cues, at)).map(|l| (l, true));
    let lines: Vec<(&str, bool)> = first.chain(second).collect();
    let px = (picture.height() * 0.044).clamp(13.0, 34.0);
    // From the bottom up, each line on a dark plate of its own.
    let mut y = picture.bottom() - picture.height() * 0.07;
    for (line, under) in lines.into_iter().rev() {
        let (font, color) = if under { (theme::regular(px * 0.88), Color32::from_rgb(255, 230, 140)) } else { (theme::semibold(px), Color32::WHITE) };
        let g = widgets::galley_wrapped(ui, line, font, color, picture.width() * 0.84, 3);
        let plate = Rect::from_min_size(pos2(picture.center().x - g.size().x / 2.0 - 8.0, y - g.size().y - 6.0), g.size() + vec2(16.0, 6.0));
        ui.painter().rect_filled(plate, 6.0, Color32::from_black_alpha(185));
        ui.painter().galley(plate.min + vec2(8.0, 3.0), g, color);
        y = plate.top() - 3.0;
    }
}

/// The subtitles' menu: off, each language the video has, and a second language under it.
fn captions_menu(app: &mut App, ui: &mut Ui) {
    widgets::menu_body(ui, 230.0);
    let c = &mut app.tube.captions;
    c.listed = true;
    if widgets::menu_choice(ui, crate::tr!("tube-captions-off"), !c.on) {
        c.on = false;
    }
    let note = |ui: &mut Ui, text: &str| {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new(text).font(theme::regular(13.0)).color(theme::text_dim()));
        });
        ui.add_space(4.0);
    };
    match &c.tracks {
        None => {
            note(ui, crate::tr!("ui-loading"));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        Some(tracks) if tracks.is_empty() => note(ui, crate::tr!("tube-captions-none")),
        Some(tracks) => {
            let first = tube::pick_track(tracks, &c.lang).cloned();
            let shown = first.as_ref().filter(|_| c.on).map(caption_key);
            let (mut picked, mut under) = (None, None);
            // A talk may come in a hundred languages: each list scrolls.
            egui::ScrollArea::vertical().id_salt("tube-captions-first").max_height(230.0).auto_shrink([false, true]).show(ui, |ui| {
                for t in tracks {
                    if widgets::menu_choice(ui, &t.name, shown.as_deref() == Some(caption_key(t).as_str())) {
                        picked = Some(t.lang.clone());
                    }
                }
            });
            let others: Vec<&tube::CaptionTrack> = tracks.iter().filter(|t| first.as_ref().is_some_and(|f| f.lang != t.lang)).collect();
            if !others.is_empty() {
                widgets::menu_divider(ui);
                super::nowplaying::menu_caption(ui, crate::tr!("tube-captions-second"));
                if widgets::menu_choice(ui, crate::tr!("tube-captions-off"), !others.iter().any(|t| t.lang == c.into)) {
                    under = Some(String::new());
                }
                egui::ScrollArea::vertical().id_salt("tube-captions-second").max_height(170.0).auto_shrink([false, true]).show(ui, |ui| {
                    for t in others {
                        if widgets::menu_choice(ui, &t.name, c.into == t.lang) {
                            under = Some(t.lang.clone());
                        }
                    }
                });
            }
            if let Some(lang) = picked {
                (c.on, c.lang) = (true, lang);
            }
            if let Some(lang) = under {
                c.into = lang;
            }
        }
    }
}

// ---------------------------------------------------------------------------- hooks

/// The watch page is the one on show: the video plays there, as a picture.
pub(super) fn watching(app: &App) -> bool {
    drawn(app) && !app.settings_open
}

/// The watch page is drawn, if only behind Settings: it asks for its video each frame
/// there's none, so whoever drops the video when nothing shows it goes by this.
pub(super) fn drawn(app: &App) -> bool {
    app.page == Page::Tube(TubePage::Watch)
}

/// The page a search goes to: YouTube's from one of its pages, else YouTube Music's.
pub(super) fn search_page(app: &App, query: String) -> Page {
    if matches!(app.page, Page::Tube(_)) { Page::Tube(TubePage::search(query)) } else { Page::Search(query) }
}

/// The search box's hint on these pages.
pub(super) fn search_hint(app: &App) -> Option<&'static str> {
    matches!(app.page, Page::Tube(_)).then(|| crate::tr!("tube-search"))
}

/// The search box's words on a page: the search's own.
pub(super) fn search_text(page: &TubePage) -> Option<&str> {
    match page {
        TubePage::Search(q, _) => Some(q),
        _ => None,
    }
}

/// A channel some video of these pages is by: it opens here.
pub(super) fn is_channel(app: &App, id: &str) -> bool {
    app.tube.channels.contains(id)
}

/// A click on the player bar's song goes to the watch page, for a video of these pages
/// that isn't on it already.
pub(super) fn opens_watch(app: &App) -> bool {
    !watching(app) && app.current_id().is_some_and(|id| app.tube.played.contains(id))
}

/// The watch page's video takes the whole screen (F).
pub(super) fn fullscreen(app: &mut App, ctx: &egui::Context) {
    if app.current().is_some_and(Track::has_video) {
        apply(app, ctx, Do::Fullscreen);
    }
}

/// The watch page's own keys, as on youtube.com: J and L go back and on 10 seconds, K
/// plays or pauses, C turns the subtitles on or off. Only with the video in view, in the
/// page or in full screen: elsewhere these keys are the app's. True when they're these.
pub(super) fn keys(app: &mut App, ctx: &egui::Context, typing: bool, covered: bool) -> bool {
    if !(app.tube.full || watching(app) && !app.np_open) || app.mini.busy() {
        return false;
    }
    if typing || covered {
        return true;
    }
    let pressed: Vec<(egui::Key, bool)> = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key { key, pressed: true, repeat, modifiers, .. } if modifiers.is_none() => Some((*key, *repeat)),
                _ => None,
            })
            .collect()
    });
    for (key, repeat) in pressed {
        match key {
            // Two of an arrow key's 5 seconds, gathered into one seek as its presses are.
            egui::Key::J | egui::Key::L => {
                for _ in 0..2 {
                    app.seek_by_key(ctx, key == egui::Key::J, true);
                }
            }
            egui::Key::K if !repeat => app.toggle(),
            egui::Key::C if !repeat => app.tube.captions.on = !app.tube.captions.on,
            _ => {}
        }
    }
    true
}

/// A link put in the search box on one of these pages: a video's opens its watch page, a
/// channel's or a playlist's its page here. False for what's left to YouTube Music.
pub(super) fn open_link(app: &mut App, link: &crate::link::Link) -> bool {
    use crate::link::Link as To;
    use crate::model::Target;
    if !matches!(app.page, Page::Tube(_)) {
        return false;
    }
    let what = match link {
        To::Song { id, .. } => Do::Play(Video { id: id.clone(), title: id.clone(), ..Default::default() }),
        To::Page(Target::Artist(id)) => Do::Go(TubePage::channel(id.clone())),
        To::Page(Target::Playlist(id)) => Do::Go(TubePage::Playlist(id.clone())),
        _ => return false,
    };
    app.tube.todo.push(what);
    true
}

/// Autoplay at the end of the queue, for a video played from these pages: what YouTube
/// would play next, not a radio of YouTube Music's. True when it's this module's to see to.
pub(super) fn top_up(app: &mut App) -> bool {
    let Some(id) = app.current_id().filter(|id| app.tube.played.contains(*id)).map(str::to_owned) else { return false };
    if !app.autoplay || app.jam.guest() || app.queue.fill.is_some() || !app.queue.at_end_past(&app.hiding) || app.queue.repeat == super::Repeat::All {
        return true;
    }
    let Some(w) = app.tube.watch.as_ref().filter(|w| w.id == id && matches!(w.load, Load::Ready)) else { return true };
    let queued: HashSet<&str> = app.queue.entries.iter().map(|e| e.track.id.as_str()).collect();
    let fresh = |v: &&Video| !v.short && !v.live && !queued.contains(v.id.as_str());
    let related = || w.info.related.items.iter().filter_map(|i| if let Item::Video(v) = i { Some(v) } else { None });
    // YouTube's own pick when it's among them, else the first that hasn't played.
    let pick = related().filter(fresh).find(|v| w.info.autoplay.as_deref() == Some(v.id.as_str())).or_else(|| related().find(fresh));
    let Some(next) = pick.map(Video::track) else { return true };
    drop(queued);
    app.tube.played.insert(next.id.clone());
    app.tube.channels.extend(next.first_artist_id().map(str::to_owned));
    let had = app.queue.entries.len();
    app.queue.add_radio(&id, vec![next]);
    let grew = app.queue.entries.len() > had;
    if std::mem::take(&mut app.ended) && grew {
        // It ended while this was looked up: on with the next one.
        app.next();
    } else if grew && !app.buffering {
        app.prefetch_next();
    }
    true
}

// ---------------------------------------------------------------------------- doing

/// Play `v` and show it. The queue is it alone: what YouTube plays after it follows.
fn open(app: &mut App, v: &Video) {
    app.tube.played.insert(v.id.clone());
    app.tube.channels.extend(v.channel.as_ref().and_then(|c| c.id.clone()));
    if !app.playing_song().is(&v.id) {
        (app.queue_source, app.queue_list, app.radio_pending) = (None, None, None);
        app.play_for_radio(v.track());
    }
    app.go(Page::Tube(TubePage::Watch));
}

/// Dev hook: `YTM_PAGE` opens one of these pages at start: `youtube`, `tube-subs`,
/// `tube-history`, `tube-search:<words>`, `tube-channel:<id>`, `tube-playlist:<id>`, or
/// `watch:<video id>`, which plays that video on the watch page.
pub(super) fn dev_open(app: &mut App, what: &str) {
    let page = match what.split_once(':') {
        None if what == "youtube" => TubePage::Home,
        None if what == "tube-subs" => TubePage::Subscriptions,
        None if what == "tube-history" => TubePage::History,
        Some(("tube-search", words)) => TubePage::search(words.to_owned()),
        Some(("tube-channel", id)) => TubePage::channel(id.to_owned()),
        Some(("tube-playlist", id)) => TubePage::Playlist(id.to_owned()),
        Some(("watch", id)) => return open(app, &Video { id: id.to_owned(), title: id.to_owned(), ..Default::default() }),
        _ => return,
    };
    app.go(Page::Tube(page));
}

fn apply(app: &mut App, ctx: &egui::Context, what: Do) {
    match what {
        Do::Play(v) => open(app, &v),
        Do::PlayAll(videos, from, shuffle) => {
            app.tube.played.extend(videos.iter().map(|v| v.id.clone()));
            app.tube.channels.extend(videos.iter().filter_map(|v| v.channel.as_ref()?.id.clone()));
            let tracks: Vec<Track> = videos.iter().map(Video::track).collect();
            (app.queue_source, app.queue_list, app.radio_pending) = (None, None, None);
            if shuffle {
                app.play_shuffled(tracks, None);
            } else {
                app.play_list(tracks, from);
            }
            app.go(Page::Tube(TubePage::Watch));
        }
        Do::Go(page) => app.go(Page::Tube(page)),
        Do::Music(query) => app.go(Page::Search(query)),
        Do::Load(page) => load(app, &page),
        Do::More(page) => more(app, &page),
        Do::RelatedMore => related_more(app),
        Do::Subscribe(channel, on) => {
            if !app.logged_in {
                app.toast(crate::tr!("status-sign-in-subscribe"));
            } else if app.tube.subscribing.is_none() {
                app.tube.subscribing = Some(channel.clone());
                let api = app.backend.api();
                send(app, async move {
                    // As an artist's Subscribe does: a channel is one to YouTube Music too.
                    let ok = crate::ytm::set_subscribed(&api, &channel, on).await.inspect_err(|e| log::warn!("tube: subscribe: {e:#}")).is_ok();
                    Answer::Subscribed { channel, on, ok }
                });
            }
        }
        Do::SignIn => app.start_sign_in(ctx),
        Do::Later(id) => {
            if !app.logged_in {
                app.toast(crate::tr!("tube-sign-in-later"));
                return;
            }
            let api = app.backend.api();
            send(app, async move {
                let ok = tube::watch_later(&api, &id).await.inspect_err(|e| log::warn!("tube: watch later: {e:#}")).is_ok();
                Answer::Later { ok }
            });
        }
        Do::Seek(secs) => app.apply(Action::Seek(secs as f32)),
        Do::Url(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
        Do::CopyLink(url) => {
            app.share_pending = Some(url);
            app.toast(crate::tr!("status-link-copied"));
        }
        Do::Fullscreen => {
            app.tube.full = true;
            app.np_open = true;
            app.set_video_fullscreen(ctx, true);
        }
    }
}

// ---------------------------------------------------------------------------- lists

/// A page's body, inside the page's own scroll. The watch page isn't: see `watch`.
pub fn page(app: &mut App, ui: &mut Ui, page: &TubePage, now: f64) {
    let mut todo = Vec::new();
    if needs_account(page) && !app.logged_in {
        super::pages::page_title(ui, title(app, page).unwrap_or_default());
        ui.add_space(18.0);
        let note = match page {
            TubePage::History => crate::tr!("tube-sign-in-history"),
            TubePage::Subscriptions => crate::tr!("tube-sign-in-subscriptions"),
            _ => crate::tr!("tube-sign-in-later"),
        };
        ui.add(egui::Label::new(RichText::new(note).color(theme::text_dim())).wrap());
        ui.add_space(12.0);
        if widgets::pill(ui, crate::tr!("nav-sign-in"), Some(icon::CIRCLE_USER), true).clicked() {
            todo.push(Do::SignIn);
        }
    } else if *page != TubePage::Watch {
        listing(app, ui, page, now, &mut todo);
    }
    let ctx = ui.ctx().clone();
    for what in todo {
        apply(app, &ctx, what);
    }
}

/// What a page is called, where it has a name of its own.
fn title(app: &App, page: &TubePage) -> Option<&'static str> {
    match page {
        TubePage::Home => Some(if app.logged_in { crate::tr!("tube-recommended") } else { crate::tr!("tube-popular") }),
        TubePage::Subscriptions => Some(crate::tr!("tube-nav-subscriptions")),
        TubePage::History => Some(crate::tr!("tube-nav-history")),
        page if *page == TubePage::watch_later() => Some(crate::tr!("tube-nav-later")),
        _ => None,
    }
}

fn listing(app: &mut App, ui: &mut Ui, page: &TubePage, now: f64, todo: &mut Vec<Do>) {
    let Some(at) = app.tube.lists.iter().position(|(p, _)| p == page) else {
        // Dropped since (only the last few are kept): asked for again.
        todo.push(Do::Load(page.clone()));
        skeleton(ui, now);
        return;
    };
    // Lent out for the frame: the drawing needs the rest of the app too.
    let (key, l) = app.tube.lists.remove(at);
    head(app, ui, page, &l, todo);
    // Shorts only where they're what was asked for.
    let shorts = matches!(page, TubePage::Channel(_, Tab::Shorts) | TubePage::Search(_, Filter { kind: Kind::Shorts, .. }));
    let shown: Vec<&Item> = l.items.iter().filter(|i| shorts || !matches!(i, Item::Video(v) if v.short)).collect();
    match &l.load {
        Load::Failed(why) if shown.is_empty() => failed(ui, why, page, todo),
        Load::Loading if shown.is_empty() => skeleton(ui, now),
        _ if shown.is_empty() => {
            ui.add_space(30.0);
            ui.label(RichText::new(crate::tr!("nav-empty")).color(theme::text_dim()));
        }
        _ => {
            let current = app.current_id().map(str::to_owned);
            let liked = |id: &str| app.ratings.is_liked(id, &app.liked);
            // A channel's own videos don't each say whose they are.
            let by = !matches!(page, TubePage::Channel(..));
            grid(ui, &shown, current.as_deref(), by, &liked, &mut app.actions, todo);
            if l.more.is_some() {
                // Its end is near: the next page.
                if l.fetching.is_none() && ui.cursor().top() < ui.clip_rect().bottom() + 900.0 {
                    todo.push(Do::More(page.clone()));
                }
                ui.add_space(18.0);
                ui.vertical_centered(widgets::loader);
            }
        }
    }
    app.tube.lists.insert(at.min(app.tube.lists.len()), (key, l));
}

fn failed(ui: &mut Ui, why: &str, page: &TubePage, todo: &mut Vec<Do>) {
    ui.add_space(40.0);
    ui.add(egui::Label::new(RichText::new(crate::tr!("nav-load-failed")).color(theme::text_dim())).wrap());
    ui.add_space(4.0);
    ui.add(egui::Label::new(RichText::new(super::without_urls(why.to_owned())).font(theme::regular(12.5)).color(theme::text_faint())).wrap());
    ui.add_space(12.0);
    if widgets::pill(ui, crate::tr!("ui-try-again"), None, false).clicked() {
        todo.push(Do::Load(page.clone()));
    }
}

/// How many cards go across `width`, and how wide each is.
fn columns(width: f32) -> (usize, f32) {
    let cols = ((width + GAP) / (CARD_MIN + GAP)).floor().max(1.0);
    (cols as usize, ((width - GAP * (cols - 1.0)) / cols).floor().max(120.0))
}

fn thumb_height(width: f32) -> f32 {
    (width * 9.0 / 16.0).round()
}

/// Shimmering cards where the list will be.
fn skeleton(ui: &mut Ui, now: f64) {
    ui.add_space(8.0);
    let (cols, w) = columns(ui.available_width());
    let (th, top) = (thumb_height(w), ui.cursor().min);
    let row_h = th + CARD_TEXT + GAP;
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h * 3.0), Sense::hover());
    for i in 0..cols * 3 {
        let at = top + vec2((i % cols) as f32 * (w + GAP), (i / cols) as f32 * row_h);
        for (r, radius) in [
            (Rect::from_min_size(at, vec2(w, th)), theme::card_radius().min(14.0)),
            (Rect::from_min_size(at + vec2(0.0, th + 14.0), vec2(w * 0.85, 13.0)), 4.0),
            (Rect::from_min_size(at + vec2(0.0, th + 38.0), vec2(w * 0.5, 11.0)), 4.0),
        ] {
            ui.painter().rect_filled(r, radius, theme::glass_panel(0.06));
            widgets::shimmer_band(ui, r, radius, now);
        }
    }
    if ui.is_rect_visible(area) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(66));
    }
}

/// The picture of `thumbs` that fills `rect` sharply, its middle 16:9.
fn picture(ui: &Ui, rect: Rect, thumbs: &[Thumb], radius: f32) {
    if crate::covers::hidden() {
        return;
    }
    let px = (rect.width() * ui.ctx().pixels_per_point()) as u32;
    let fits = thumbs.iter().filter(|t| t.width >= px).min_by_key(|t| t.width);
    if let Some(t) = fits.or_else(|| thumbs.iter().max_by_key(|t| t.width)) {
        widgets::paint_remote(ui, &t.url, rect, radius, t.wide_uv(), Color32::WHITE);
    }
}

/// A channel's picture, round.
fn avatar(ui: &Ui, rect: Rect, url: Option<&str>) {
    ui.painter().circle_filled(rect.center(), rect.width() / 2.0, theme::glass(0.10));
    if let Some(url) = url.filter(|_| !crate::covers::hidden()) {
        widgets::paint_remote(ui, url, rect, rect.width() / 2.0, WHOLE, Color32::WHITE);
    }
}

/// What stands on a thumbnail's corner: a length, or LIVE in red.
fn badge(ui: &Ui, thumb: Rect, text: &str, live: bool) {
    if text.is_empty() {
        return;
    }
    let g = widgets::galley(ui, text, theme::semibold(12.0), Color32::WHITE, 120.0);
    let r = Rect::from_min_size(thumb.right_bottom() - g.size() - vec2(14.0, 10.0), g.size() + vec2(8.0, 4.0));
    ui.painter().rect_filled(r, 5.0, if live { Color32::from_rgb(204, 0, 0) } else { theme::shade(0.78) });
    ui.painter().galley(r.min + vec2(4.0, 2.0), g, Color32::WHITE);
}

/// A line of text that leads somewhere: dim, lit and underlined under the pointer.
fn link_line(ui: &Ui, at: egui::Pos2, text: &str, font: egui::FontId, width: f32, id: egui::Id) -> egui::Response {
    let g = widgets::galley(ui, text, font, theme::text_dim(), width);
    let r = Rect::from_min_size(at, g.size());
    let resp = named(ui.interact(r, id, Sense::click()), text).on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if resp.hovered() { theme::text() } else { theme::text_dim() };
    ui.painter().galley(at, g, color);
    if resp.hovered() {
        ui.painter().hline(r.x_range(), r.bottom() - 1.0, egui::Stroke::new(1.0, color));
    }
    resp
}

/// The cards of a list, as many across as fit, only those in view drawn.
fn grid(ui: &mut Ui, items: &[&Item], current: Option<&str>, by: bool, liked: &dyn Fn(&str) -> bool, acts: &mut Vec<Action>, todo: &mut Vec<Do>) {
    ui.add_space(8.0);
    let full = ui.available_width();
    let (cols, w) = columns(full);
    let row_h = thumb_height(w) + CARD_TEXT + GAP;
    let rows = items.len().div_ceil(cols);
    let (area, _) = ui.allocate_exact_size(vec2(full, rows as f32 * row_h), Sense::hover());
    let clip = ui.clip_rect();
    let first = ((clip.top() - area.top()) / row_h).floor().max(0.0) as usize;
    let last = (((clip.bottom() - area.top()) / row_h).ceil().max(0.0) as usize).min(rows);
    for row in first..last {
        for col in 0..cols {
            let Some(item) = items.get(row * cols + col) else { break };
            let rect = Rect::from_min_size(area.min + vec2(col as f32 * (w + GAP), row as f32 * row_h), vec2(w, row_h - GAP));
            match item {
                Item::Video(v) => video_card(ui, rect, v, current == Some(v.id.as_str()), by, liked(&v.id), acts, todo),
                Item::Channel(c) => channel_card(ui, rect, c, todo),
                Item::Playlist(p) => playlist_card(ui, rect, p, by, todo),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn video_card(ui: &mut Ui, rect: Rect, v: &Video, current: bool, by: bool, liked: bool, acts: &mut Vec<Action>, todo: &mut Vec<Do>) {
    let id = egui::Id::unique(("tube-video", &v.id));
    let resp = named(ui.interact(rect, id, Sense::click()), &v.title).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), id.with("h"), widgets::pointer_on(&resp), 0.18);
    let thumb = Rect::from_min_size(rect.min, vec2(rect.width(), thumb_height(rect.width())));
    let radius = theme::card_radius().min(14.0);
    ui.painter().rect_filled(thumb, radius, theme::glass(0.08));
    picture(ui, thumb, &v.thumbs, radius);
    if h > 0.0 {
        ui.painter().rect_filled(thumb, radius, theme::shade(0.14 * h));
    }
    badge(ui, thumb, &v.badge, v.live);
    // How far the account got in it, along the bottom.
    if let Some(done) = v.watched.filter(|d| *d > 0.0) {
        let line = Rect::from_min_max(pos2(thumb.left() + radius, thumb.bottom() - 4.0), pos2(thumb.right() - radius, thumb.bottom() - 1.0));
        ui.painter().rect_filled(line, 1.5, theme::with_alpha(Color32::WHITE, 0.35));
        ui.painter().rect_filled(line.with_max_x(line.left() + line.width() * done.clamp(0.0, 1.0)), 1.5, Color32::from_rgb(255, 48, 64));
    }
    if current {
        ui.painter().rect_stroke(thumb, radius, egui::Stroke::new(2.0, accent(ui)), egui::StrokeKind::Inside);
    }
    // Whose it is, where the list says: a playlist's rows mostly don't.
    let by = by && v.channel.is_some();
    let pic = if by { 34.0 } else { 0.0 };
    let x = thumb.left() + if by { pic + 10.0 } else { 0.0 };
    let room = thumb.right() - x;
    let mut y = thumb.bottom() + 10.0;
    let mut to_channel = false;
    let channel_id = v.channel.as_ref().and_then(|c| c.id.clone());
    if by {
        let at = Rect::from_min_size(pos2(thumb.left(), y + 2.0), Vec2::splat(pic));
        avatar(ui, at, v.avatar.as_deref());
        if channel_id.is_some() {
            let name = v.channel.as_ref().map_or("", |c| c.name.as_str());
            to_channel |= named(ui.interact(at, id.with("avatar"), Sense::click()), name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        }
    }
    let title = widgets::galley_wrapped(ui, &v.title, theme::semibold(14.5), theme::text(), room, 2);
    let title_h = title.size().y;
    widgets::galley_tipped(ui, pos2(x, y), title, theme::text(), &v.title);
    y += title_h + 4.0;
    if let Some(c) = v.channel.as_ref().filter(|_| by) {
        match &channel_id {
            Some(_) => to_channel |= link_line(ui, pos2(x, y), &c.name, theme::regular(13.0), room, id.with("channel")).clicked(),
            None => drop(widgets::text_at(ui, pos2(x, y), &c.name, theme::regular(13.0), theme::text_dim(), room)),
        }
        y += 18.0;
    }
    widgets::text_at(ui, pos2(x, y), &v.meta, theme::regular(13.0), theme::text_dim(), room);
    widgets::right_click_menu(&resp).show(|ui| widgets::song_menu(ui, &v.track(), None, liked, None, None, acts));
    if to_channel {
        todo.extend(channel_id.map(|id| Do::Go(TubePage::channel(id))));
    } else if resp.clicked() {
        todo.push(Do::Play(v.clone()));
    }
}

fn channel_card(ui: &mut Ui, rect: Rect, c: &tube::Channel, todo: &mut Vec<Do>) {
    let id = egui::Id::unique(("tube-channel", &c.id));
    let resp = named(ui.interact(rect, id, Sense::click()), &c.name).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), id.with("h"), resp.hovered(), 0.18);
    let thumb = Rect::from_min_size(rect.min, vec2(rect.width(), thumb_height(rect.width())));
    let side = (thumb.height() * 0.86).min(thumb.width());
    let round = Rect::from_center_size(thumb.center(), Vec2::splat(side * (1.0 + 0.03 * h)));
    let url = c.thumbs.iter().max_by_key(|t| t.width).map(|t| t.url.as_str());
    avatar(ui, round, url);
    let name = widgets::galley(ui, &c.name, theme::semibold(15.0), theme::text(), rect.width());
    ui.painter().galley(pos2(rect.center().x - name.size().x / 2.0, thumb.bottom() + 10.0), name, theme::text());
    let meta = widgets::galley(ui, &c.meta, theme::regular(13.0), theme::text_dim(), rect.width());
    ui.painter().galley(pos2(rect.center().x - meta.size().x / 2.0, thumb.bottom() + 32.0), meta, theme::text_dim());
    if resp.clicked() {
        todo.push(Do::Go(TubePage::channel(c.id.clone())));
    }
}

fn playlist_card(ui: &mut Ui, rect: Rect, p: &tube::Playlist, by: bool, todo: &mut Vec<Do>) {
    let id = egui::Id::unique(("tube-playlist", &p.id));
    let resp = named(ui.interact(rect, id, Sense::click()), &p.title).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), id.with("h"), resp.hovered(), 0.18);
    let thumb = Rect::from_min_size(rect.min, vec2(rect.width(), thumb_height(rect.width())));
    let radius = theme::card_radius().min(14.0);
    // A stack: the edges of two more behind it.
    for (inset, lift, a) in [(18.0, 0.0, 0.10), (9.0, 4.0, 0.16)] {
        let edge = Rect::from_min_max(pos2(thumb.left() + inset, thumb.top() + lift), pos2(thumb.right() - inset, thumb.top() + lift + 12.0));
        ui.painter().rect_filled(edge, radius.min(6.0), theme::glass(a));
    }
    let cover = thumb.with_min_y(thumb.top() + 8.0);
    ui.painter().rect_filled(cover, radius, theme::glass(0.08));
    picture(ui, cover, &p.thumbs, radius);
    if h > 0.0 {
        ui.painter().rect_filled(cover, radius, theme::shade(0.14 * h));
    }
    let mut y = thumb.bottom() + 10.0;
    let title = widgets::galley_wrapped(ui, &p.title, theme::semibold(14.5), theme::text(), rect.width(), 2);
    let title_h = title.size().y;
    widgets::galley_tipped(ui, pos2(rect.left(), y), title, theme::text(), &p.title);
    y += title_h + 4.0;
    let mut to_channel = None;
    // On a channel's own page the words that lead to it only say "Playlist".
    if let Some(c) = p.channel.as_ref().filter(|_| by) {
        match &c.id {
            Some(channel) => {
                if link_line(ui, pos2(rect.left(), y), &c.name, theme::regular(13.0), rect.width(), id.with("channel")).clicked() {
                    to_channel = Some(channel.clone());
                }
            }
            None => drop(widgets::text_at(ui, pos2(rect.left(), y), &c.name, theme::regular(13.0), theme::text_dim(), rect.width())),
        }
        y += 18.0;
    }
    widgets::text_at(ui, pos2(rect.left(), y), &p.meta, theme::regular(13.0), theme::text_dim(), rect.width());
    match to_channel {
        Some(channel) => todo.push(Do::Go(TubePage::channel(channel))),
        None if resp.clicked() => todo.push(Do::Go(TubePage::Playlist(p.id.clone()))),
        None => {}
    }
}

fn accent(ui: &Ui) -> Color32 {
    ui.ctx().data(|d| d.get_temp::<Color32>(egui::Id::unique("accent"))).unwrap_or(theme::RED)
}

/// What stands over a page's list.
fn head(app: &mut App, ui: &mut Ui, page: &TubePage, l: &Listing, todo: &mut Vec<Do>) {
    match (page, &l.head) {
        (TubePage::Search(q, filter), _) => {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let _ = widgets::chip(ui, crate::tr!("tube-nav-home"), true);
                if widgets::chip(ui, crate::tr!("tube-music"), false).clicked() {
                    todo.push(Do::Music(q.clone()));
                }
            });
            ui.add_space(8.0);
            search_filters(ui, q, *filter, todo);
            ui.add_space(4.0);
        }
        (TubePage::Channel(_, tab), Head::Channel(c)) => channel_head(app, ui, c, *tab, todo),
        (_, Head::Playlist(p)) => playlist_head(ui, p, l, todo),
        _ => {
            if let Some(title) = title(app, page) {
                super::pages::page_title(ui, title);
                ui.add_space(6.0);
            }
        }
    }
}

/// A search's filters: what it's for as chips, and a menu of the rest.
fn search_filters(ui: &mut Ui, q: &str, filter: Filter, todo: &mut Vec<Do>) {
    let mut picked = filter;
    ui.horizontal_wrapped(|ui| {
        for (kind, label) in [
            (Kind::All, crate::tr!("tube-filter-all")),
            (Kind::Videos, crate::tr!("nav-videos")),
            (Kind::Shorts, "Shorts"),
            (Kind::Channels, crate::tr!("tube-filter-channels")),
            (Kind::Playlists, crate::tr!("tube-filter-playlists")),
            (Kind::Live, crate::tr!("tube-filter-live")),
        ] {
            if widgets::chip(ui, label, filter.kind == kind).clicked() {
                picked.kind = kind;
            }
        }
        // Lit while any of its own are set.
        let more = widgets::chip(ui, crate::tr!("tube-filters"), Filter { kind: Kind::All, ..filter } != Filter::default());
        widgets::menu_popup(&more).show(|ui| {
            widgets::menu_body(ui, 210.0);
            let any = crate::tr!("tube-filter-any");
            super::nowplaying::menu_caption(ui, crate::tr!("tube-filter-date"));
            let dates = [crate::tr!("tube-filter-today"), crate::tr!("tube-filter-week"), crate::tr!("tube-filter-month"), crate::tr!("tube-filter-year")];
            for (value, label) in [(0, any)].into_iter().chain(tube::DATES.into_iter().zip(dates)) {
                if widgets::menu_choice(ui, label, filter.date == value) {
                    picked.date = value;
                }
            }
            widgets::menu_divider(ui);
            super::nowplaying::menu_caption(ui, crate::tr!("tube-filter-length"));
            let lengths = [crate::tr!("tube-filter-short"), crate::tr!("tube-filter-medium"), crate::tr!("tube-filter-long")];
            for (value, label) in [(0, any)].into_iter().chain(tube::LENGTHS.into_iter().zip(lengths)) {
                if widgets::menu_choice(ui, label, filter.length == value) {
                    picked.length = value;
                }
            }
            widgets::menu_divider(ui);
            if widgets::menu_choice(ui, crate::tr!("tube-filter-popular"), filter.popular) {
                picked.popular = !filter.popular;
            }
        });
    });
    if picked != filter {
        todo.push(Do::Go(TubePage::Search(q.to_owned(), picked)));
    }
}

/// Subscribe, or Subscribed (a click on which unsubscribes).
fn subscribe_pill(app: &App, ui: &mut Ui, channel: &str, subscribed: Option<bool>, todo: &mut Vec<Do>) {
    let on = subscribed == Some(true);
    let label = if on { crate::tr!("ui-subscribed") } else { crate::tr!("ui-subscribe") };
    if widgets::pill(ui, label, on.then_some(icon::CHECK), !on).clicked() && app.tube.subscribing.is_none() {
        todo.push(Do::Subscribe(channel.to_owned(), !on));
    }
}

fn channel_head(app: &mut App, ui: &mut Ui, c: &tube::ChannelPage, shown: Tab, todo: &mut Vec<Do>) {
    let w = ui.available_width();
    ui.add_space(8.0);
    if !c.banner.is_empty() && !crate::covers::hidden() {
        let (r, _) = ui.allocate_exact_size(vec2(w, (w / 6.2).clamp(70.0, 190.0)), Sense::hover());
        ui.painter().rect_filled(r, 14.0, theme::glass(0.08));
        let px = (w * ui.ctx().pixels_per_point()) as u32;
        let fits = c.banner.iter().filter(|t| t.width >= px).min_by_key(|t| t.width).or_else(|| c.banner.iter().max_by_key(|t| t.width));
        if let Some(t) = fits {
            // Its middle strip, as wide as the page: the banner is drawn for every screen.
            let (bw, bh) = (t.width.max(1) as f32, t.height.max(1) as f32);
            let shown = ((r.height() / r.width()) * bw / bh).min(1.0);
            let uv = Rect::from_min_max(pos2(0.0, 0.5 - shown / 2.0), pos2(1.0, 0.5 + shown / 2.0));
            widgets::paint_remote(ui, &t.url, r, 14.0, uv, Color32::WHITE);
        }
        ui.add_space(16.0);
    }
    ui.horizontal(|ui| {
        let (pic, _) = ui.allocate_exact_size(Vec2::splat(88.0), Sense::hover());
        let px = (88.0 * ui.ctx().pixels_per_point()) as u32;
        let url = c.avatar.iter().filter(|t| t.width >= px).min_by_key(|t| t.width).or_else(|| c.avatar.iter().max_by_key(|t| t.width)).map(|t| crate::model::sized(&t.url, px.max(176)));
        avatar(ui, pic, url.as_deref());
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(&c.name).font(theme::bold(28.0)).color(theme::text()));
            ui.label(RichText::new(&c.meta).font(theme::regular(13.5)).color(theme::text_dim()));
            ui.add_space(6.0);
            subscribe_pill(app, ui, &c.id, c.subscribed, todo);
        });
    });
    if !c.description.trim().is_empty() {
        ui.add_space(12.0);
        let about = widgets::galley_wrapped(ui, c.description.trim(), theme::regular(13.5), theme::text_dim(), (w - 8.0).min(760.0), 2);
        let (r, _) = ui.allocate_exact_size(vec2(w, about.size().y), Sense::hover());
        ui.painter().galley(r.min, about, theme::text_dim());
    }
    ui.add_space(18.0);
    ui.horizontal_wrapped(|ui| {
        for tab in Tab::ALL.into_iter().filter(|t| *t == shown || c.tabs.contains(t)) {
            let label = match tab {
                Tab::Videos => crate::tr!("nav-videos"),
                Tab::Shorts => "Shorts",
                Tab::Live => crate::tr!("tube-filter-live"),
                Tab::Playlists => crate::tr!("tube-filter-playlists"),
            };
            if widgets::chip(ui, label, tab == shown).clicked() && tab != shown {
                todo.push(Do::Go(TubePage::Channel(c.id.clone(), tab)));
            }
        }
    });
    ui.add_space(4.0);
}

fn playlist_head(ui: &mut Ui, p: &tube::PlaylistPage, l: &Listing, todo: &mut Vec<Do>) {
    let w = ui.available_width();
    super::pages::page_title(ui, if p.id == WATCH_LATER { crate::tr!("tube-nav-later") } else { &p.title });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(c) = &p.channel {
            let at = ui.cursor().min;
            let g = widgets::galley(ui, &c.name, theme::semibold(14.0), theme::text_dim(), w * 0.5);
            let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            if let Some(channel) = &c.id {
                if link_line(ui, at, &c.name, theme::semibold(14.0), w * 0.5, egui::Id::unique(("tube-playlist-by", &p.id))).clicked() {
                    todo.push(Do::Go(TubePage::channel(channel.clone())));
                }
            } else {
                ui.painter().galley(r.min, g, theme::text_dim());
            }
        }
        if !p.meta.is_empty() {
            ui.label(RichText::new(format!("• {}", p.meta)).font(theme::regular(14.0)).color(theme::text_dim()));
        }
    });
    if !p.description.trim().is_empty() {
        ui.add_space(8.0);
        let about = widgets::galley_wrapped(ui, p.description.trim(), theme::regular(13.5), theme::text_dim(), (w - 8.0).min(760.0), 2);
        let (r, _) = ui.allocate_exact_size(vec2(w, about.size().y), Sense::hover());
        ui.painter().galley(r.min, about, theme::text_dim());
    }
    ui.add_space(14.0);
    let videos = || l.items.iter().filter_map(|i| if let Item::Video(v) = i { Some(v.clone()) } else { None }).collect::<Vec<_>>();
    ui.horizontal(|ui| {
        if widgets::pill(ui, crate::tr!("ui-play-all"), Some(icon::PLAY), true).clicked() {
            todo.push(Do::PlayAll(videos(), 0, false));
        }
        if widgets::pill(ui, crate::tr!("ui-shuffle"), Some(icon::SHUFFLE), false).clicked() {
            todo.push(Do::PlayAll(videos(), 0, true));
        }
    });
    ui.add_space(8.0);
}

// ---------------------------------------------------------------------------- watching

/// The watch page: the video with its details under it, and what's related or its
/// comments beside it (under it in a narrow window). It lays itself out in the page's
/// whole room rather than in the page's scroll: the video stays put while the rest scrolls.
pub fn watch(app: &mut App, ui: &mut Ui) {
    let area = ui.available_rect_before_wrap();
    let Some(track) = app.current().cloned() else {
        ui.add_space(area.height() * 0.38);
        ui.vertical_centered(|ui| ui.label(RichText::new(crate::tr!("tube-nothing-playing")).font(theme::semibold(17.0)).color(theme::text_dim())));
        return;
    };
    let insets = app.page_insets;
    let room = Rect::from_min_max(pos2(area.left(), area.top() + insets[0] + 4.0), pos2(area.right() - 8.0, area.bottom() - insets[1]));
    let wide = room.width() >= 940.0;
    let side_w = if wide { (room.width() * 0.32).clamp(330.0, 430.0) } else { 0.0 };
    let left = room.with_max_x(room.right() - if wide { side_w + 20.0 } else { 0.0 });
    // Lent out for the frame, as a list is.
    let w = app.tube.watch.take().filter(|w| w.id == track.id);
    let mut todo = Vec::new();
    let mut col = ui.new_child(egui::UiBuilder::new().max_rect(left));
    col.set_clip_rect(left.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical().id_salt("tube-watch").auto_shrink(false).show(&mut col, |ui| {
        ui.set_max_width((ui.available_width() - 14.0).max(0.0));
        stage(app, ui, &track, w.as_ref(), left.height(), &mut todo);
        details(app, ui, &track, w.as_ref(), &mut todo);
        if !wide {
            ui.add_space(18.0);
            side(app, ui, w.as_ref(), false, &mut todo);
        }
        ui.add_space(24.0);
    });
    if wide {
        let right = room.with_min_x(room.right() - side_w);
        let mut col = ui.new_child(egui::UiBuilder::new().max_rect(right));
        col.set_clip_rect(right.intersect(ui.clip_rect()));
        side(app, &mut col, w.as_ref(), true, &mut todo);
    }
    if app.tube.watch.is_none() {
        app.tube.watch = w;
    }
    let ctx = ui.ctx().clone();
    for what in todo {
        apply(app, &ctx, what);
    }
}

/// The picture: the video's, or a song's cover.
fn stage(app: &mut App, ui: &mut Ui, track: &Track, page: Option<&Watching>, room: f32, todo: &mut Vec<Do>) {
    let w = ui.available_width();
    // Never so tall that the title under it is out of sight.
    let h = thumb_height(w).min((room - 150.0).max(180.0));
    let (stage, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let radius = theme::card_radius().min(14.0);
    ui.painter().rect_filled(stage, radius, Color32::BLACK);
    if !track.has_video() {
        let side = stage.height();
        widgets::paint_song_cover(ui, Rect::from_center_size(stage.center(), Vec2::splat(side)), track, 0.0);
        return;
    }
    let frame = super::nowplaying::video_frame(app, ui.ctx(), track);
    let (fw, fh) = frame.as_ref().map_or((16.0, 9.0), |t| (t.size()[0] as f32, t.size()[1] as f32));
    let scale = (stage.width() / fw.max(1.0)).min(stage.height() / fh.max(1.0));
    let fit = vec2(fw * scale, fh * scale);
    let picture = Rect::from_center_size(stage.center(), fit);
    // Rounded only where the picture reaches the stage's own corners.
    let corner = if fit.x >= stage.width() - 1.0 && fit.y >= stage.height() - 1.0 { radius } else { 0.0 };
    match &frame {
        Some(tex) => egui::Image::from_texture((tex.id(), fit)).corner_radius(corner).paint_at(ui, picture),
        None => super::nowplaying::video_placeholder(ui, picture, track, corner),
    }
    // On air: there's no file of it to play, so nothing will. It says so, and where it plays.
    if frame.is_none() && page.is_some_and(|p| matches!(p.load, Load::Ready) && p.info.live) {
        live_notice(ui, stage, radius, &track.id, todo);
        return;
    }
    paint_captions(app, ui, picture);
    let playing = app.playing() || app.buffering;
    let resp = named(ui.interact(stage, egui::Id::unique("tube-stage"), Sense::click()), if playing { crate::tr!("ui-pause") } else { crate::tr!("ui-play") });
    // A menu open from its controls keeps them up while the pointer's in the menu.
    let over = ui.rect_contains_pointer(stage) || egui::Popup::is_any_open(ui.ctx());
    let hover = theme::anim_bool(ui.ctx(), "tube-stage-hover", over, 0.16);
    // Paused, the button stays: it says why nothing moves.
    let shown = if playing { hover } else { 1.0 };
    if shown > 0.0 {
        ui.painter().circle_filled(stage.center(), 36.0, theme::shade(0.55 * shown));
        widgets::icon_at(ui, stage.center(), if playing { icon::PAUSE } else { icon::PLAY }, 34.0, theme::with_alpha(Color32::WHITE, shown));
    }
    let mut corner_hit = false;
    if over || hover > 0.0 {
        let pip = super::nowplaying::corner_button(ui, pos2(stage.right() - 30.0, stage.top() + 30.0), icon::PICTURE_IN_PICTURE, crate::tr!("player-pip"), hover);
        if pip.clicked() {
            app.actions.push(Action::Mini(true));
        }
        let full = super::nowplaying::corner_button(ui, pos2(stage.right() - 30.0, stage.bottom() - 30.0), icon::EXPAND, crate::tr!("player-full-screen"), hover);
        if full.clicked() {
            todo.push(Do::Fullscreen);
        }
        corner_hit = pip.clicked() || full.clicked();
        // What it plays at, and the other heights.
        let at = Rect::from_min_size(pos2(stage.left() + 14.0, stage.bottom() - 46.0), vec2(90.0, 32.0));
        let mut low = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
        low.multiply_opacity(hover.max(if over { 1.0 } else { 0.0 }));
        let playing_at = app.video.as_ref().and_then(|(_, p, _)| p.as_ref()).map(crate::video::Player::height).filter(|&h| h > 0);
        let dot = at.left_center() + vec2(45.0, 0.0);
        low.painter().rect_filled(Rect::from_center_size(dot, vec2(70.0, 28.0)), 14.0, theme::shade(0.5));
        super::nowplaying::quality_button(app, &mut low, playing_at);
        // Subtitles, beside it: lit while they're on.
        let on = app.tube.captions.on;
        let pill = Rect::from_center_size(pos2(stage.left() + 132.0, at.center().y), vec2(42.0, 28.0));
        let cc = named(ui.interact(pill, egui::Id::unique("tube-captions"), Sense::click()), crate::tr!("tube-captions")).on_hover_text(crate::tr!("tube-captions")).on_hover_cursor(egui::CursorIcon::PointingHand);
        let shown = hover.max(if over { 1.0 } else { 0.0 });
        ui.painter().rect_filled(pill, 14.0, if on { theme::with_alpha(Color32::WHITE, 0.92 * shown) } else { theme::shade(if cc.hovered() { 0.7 } else { 0.5 } * shown) });
        let label = widgets::galley(ui, "CC", theme::bold(12.5), Color32::WHITE, 40.0);
        ui.painter().galley(pill.center() - label.size() / 2.0, label, theme::with_alpha(if on { Color32::BLACK } else { Color32::WHITE }, shown));
        widgets::menu_popup(&cc).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| captions_menu(app, ui));
        corner_hit |= cc.clicked();
    }
    if corner_hit {
        return;
    }
    if resp.double_clicked() {
        // The first of the two clicks paused it, or played it: back as it was.
        app.actions.push(Action::TogglePlay);
        todo.push(Do::Fullscreen);
    } else if resp.clicked() {
        app.actions.push(Action::TogglePlay);
    }
}

/// Over a live stream's picture: that it doesn't play here, and a way to where it does.
fn live_notice(ui: &mut Ui, stage: Rect, radius: f32, id: &str, todo: &mut Vec<Do>) {
    ui.painter().rect_filled(stage, radius, theme::shade(0.6));
    let words = widgets::galley_wrapped(ui, crate::tr!("tube-live-unsupported"), theme::semibold(16.0), Color32::WHITE, stage.width() * 0.8, 2);
    ui.painter().galley(pos2(stage.center().x - words.size().x / 2.0, stage.center().y - words.size().y - 10.0), words, Color32::WHITE);
    let under = Rect::from_min_size(pos2(stage.left(), stage.center().y + 6.0), vec2(stage.width(), 44.0));
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(under).layout(egui::Layout::top_down(egui::Align::Center)));
    if widgets::pill(&mut row, crate::tr!("settings-open-in-browser"), Some(icon::LINK), true).clicked() {
        todo.push(Do::Url(format!("https://www.youtube.com/watch?v={id}")));
    }
}

/// Under the video: its title, whose it is, and what it's about.
fn details(app: &mut App, ui: &mut Ui, track: &Track, w: Option<&Watching>, todo: &mut Vec<Do>) {
    let info = w.filter(|w| matches!(w.load, Load::Ready)).map(|w| &w.info);
    let width = ui.available_width();
    ui.add_space(14.0);
    let name = info.map(|i| i.title.as_str()).filter(|t| !t.is_empty()).unwrap_or(&track.title);
    let title = widgets::galley_wrapped(ui, name, theme::bold(20.0), theme::text(), width, 3);
    let (r, _) = ui.allocate_exact_size(vec2(width, title.size().y), Sense::hover());
    ui.painter().galley(r.min, title, theme::text());
    ui.add_space(12.0);
    let channel: Option<Link> = info.and_then(|i| i.channel.clone()).or_else(|| track.artists.first().cloned());
    let channel_id = channel.as_ref().and_then(|c| c.id.clone());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (pic, pic_resp) = ui.allocate_exact_size(Vec2::splat(40.0), if channel_id.is_some() { Sense::click() } else { Sense::hover() });
        avatar(ui, pic, info.and_then(|i| i.avatar.as_deref()));
        let mut go = channel_id.is_some() && pic_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        if let Some(c) = &channel {
            let subs = info.map(|i| i.subscribers.as_str()).unwrap_or_default();
            let name = widgets::galley(ui, &c.name, theme::semibold(15.0), theme::text(), (width * 0.45).max(120.0));
            let under = widgets::galley(ui, subs, theme::regular(12.5), theme::text_dim(), (width * 0.45).max(120.0));
            let (r, resp) = ui.allocate_exact_size(vec2(name.size().x.max(under.size().x), 40.0), if channel_id.is_some() { Sense::click() } else { Sense::hover() });
            ui.painter().galley(pos2(r.left(), r.top() + if subs.is_empty() { 10.0 } else { 1.0 }), name, theme::text());
            ui.painter().galley(pos2(r.left(), r.top() + 22.0), under, theme::text_dim());
            go |= channel_id.is_some() && named(resp, &c.name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        }
        if go {
            todo.extend(channel_id.clone().map(|id| Do::Go(TubePage::channel(id))));
        }
        if let (Some(id), Some(i)) = (&channel_id, info) {
            ui.add_space(6.0);
            subscribe_pill(app, ui, id, i.subscribed, todo);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::icon_button(ui, icon::LINK, 18.0, crate::tr!("ui-copy-link"), false).clicked() {
                todo.push(Do::CopyLink(format!("https://www.youtube.com/watch?v={}", track.id)));
            }
            if widgets::icon_button(ui, icon::CLOCK, 18.0, crate::tr!("tube-later-save"), false).clicked() {
                todo.push(Do::Later(track.id.clone()));
            }
            if let Some(likes) = info.map(|i| i.likes.as_str()) {
                // The player bar's heart, as YouTube shows it: lit once it's liked.
                let liked = app.heard_liked();
                let label = if liked { crate::tr!("ui-unlike") } else { crate::tr!("tube-like") };
                let g = widgets::galley(ui, if likes.is_empty() { crate::tr!("tube-like") } else { likes }, theme::semibold(13.5), Color32::PLACEHOLDER, 90.0);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 48.0, 34.0), Sense::click());
                let resp = named(resp, label).on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand);
                let (fill, ink) = if liked { (theme::text(), theme::on_text()) } else { (theme::glass(if resp.hovered() { 0.14 } else { 0.08 }), theme::text()) };
                ui.painter().rect_filled(r, 17.0, fill);
                widgets::icon_at(ui, pos2(r.left() + 20.0, r.center().y), THUMBS_UP, 16.0, ink);
                ui.painter().galley(pos2(r.left() + 34.0, r.center().y - g.size().y / 2.0), g, ink);
                if resp.clicked() {
                    app.actions.extend(app.heard_like_action(!liked));
                }
            }
        });
    });
    ui.add_space(14.0);
    match w.map(|w| &w.load) {
        Some(Load::Ready) => {}
        Some(Load::Failed(why)) => {
            ui.label(RichText::new(super::without_urls(why.clone())).font(theme::regular(12.5)).color(theme::text_faint()));
            return;
        }
        _ => {
            ui.horizontal(|ui| {
                widgets::loader(ui);
            });
            return;
        }
    }
    let Some(i) = info else { return };
    egui::Frame::new().fill(theme::glass_panel(0.05)).corner_radius(theme::panel_radius()).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let facts = [i.views.as_str(), i.date.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  •  ");
        if !facts.is_empty() {
            ui.label(RichText::new(facts).font(theme::semibold(13.5)).color(theme::text()));
            ui.add_space(4.0);
        }
        let plain: String = i.description.iter().map(|s| s.text.as_str()).collect();
        if plain.trim().is_empty() {
            return;
        }
        let long = plain.lines().count() > 3 || plain.len() > 320;
        if app.tube.description_open || !long {
            description(ui, &i.description, todo);
        } else {
            let short = widgets::galley_wrapped(ui, plain.trim_start(), theme::regular(13.5), theme::text(), ui.available_width(), 3);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), short.size().y), Sense::hover());
            ui.painter().galley(r.min, short, theme::text());
        }
        if long {
            ui.add_space(6.0);
            let label = if app.tube.description_open { crate::tr!("tube-show-less") } else { crate::tr!("tube-show-more") };
            let at = ui.cursor().min;
            let g = widgets::galley(ui, label, theme::semibold(13.5), theme::text(), 240.0);
            let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            let resp = named(ui.interact(r, egui::Id::unique("tube-description-more"), Sense::click()), label).on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().galley(at, g, if resp.hovered() { accent(ui) } else { theme::text() });
            if resp.clicked() {
                app.tube.description_open = !app.tube.description_open;
            }
        }
    });
}

const THUMBS_UP: char = '\u{e18a}';

/// A description in full, its links and times to click.
fn description(ui: &mut Ui, spans: &[Span], todo: &mut Vec<Do>) {
    let font = theme::regular(13.5);
    let row = ui.fonts_mut(|f| f.row_height(&font));
    let link = accent(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.set_row_height(row);
        for span in spans {
            // Each of its lines apart: a wrapped row ends where the text says, too.
            for (n, line) in span.text.split('\n').enumerate() {
                if n > 0 {
                    ui.allocate_exact_size(vec2(0.0, row), Sense::hover());
                    ui.end_row();
                }
                if line.is_empty() {
                    continue;
                }
                match &span.to {
                    None => drop(ui.add(egui::Label::new(RichText::new(line).font(font.clone()).color(theme::text())).wrap())),
                    Some(to) => {
                        let resp = ui.add(egui::Label::new(RichText::new(line).font(font.clone()).color(link)).wrap().sense(Sense::click()));
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            todo.push(match to {
                                To::Url(url) => Do::Url(url.clone()),
                                To::Time(secs) => Do::Seek(*secs),
                                To::Video(id) => Do::Play(Video { id: id.clone(), title: id.clone(), ..Default::default() }),
                                To::Channel(id) => Do::Go(TubePage::channel(id.clone())),
                                To::Search(words) => Do::Go(TubePage::search(words.clone())),
                            });
                        }
                    }
                }
            }
        }
    });
}

/// Beside the video: what's related, its chapters when it has any, or its comments.
fn side(app: &mut App, ui: &mut Ui, w: Option<&Watching>, scrolls: bool, todo: &mut Vec<Do>) {
    let chapters = w.map(|w| w.info.chapters.as_slice()).unwrap_or_default();
    // The last video's tab, which this one may not have.
    let shown = if app.tube.side == Side::Chapters && chapters.is_empty() { Side::Related } else { app.tube.side };
    ui.horizontal(|ui| {
        for (tab, label) in [(Side::Related, crate::tr!("player-related")), (Side::Chapters, crate::tr!("tube-chapters")), (Side::Comments, crate::tr!("player-comments"))] {
            if tab == Side::Chapters && chapters.is_empty() {
                continue;
            }
            if widgets::chip(ui, label, shown == tab).clicked() {
                app.tube.side = tab;
            }
        }
    });
    ui.add_space(10.0);
    match shown {
        Side::Related => related(app, ui, w, scrolls, todo),
        Side::Chapters if scrolls => {
            egui::ScrollArea::vertical().id_salt("tube-chapters").auto_shrink(false).show(ui, |ui| chapter_rows(app, ui, chapters, todo));
        }
        Side::Chapters => chapter_rows(app, ui, chapters, todo),
        Side::Comments if scrolls => super::comments::panel(app, ui),
        // In the page's own scroll: a box of its own to scroll in.
        Side::Comments => {
            ui.allocate_ui(vec2(ui.available_width(), 560.0), |ui| super::comments::panel(app, ui));
        }
    }
}

/// A video's chapters: when each starts and its name, the one playing lit. A click goes there.
fn chapter_rows(app: &App, ui: &mut Ui, chapters: &[tube::Chapter], todo: &mut Vec<Do>) {
    let at = app.audio.status.position_smooth().as_secs_f32();
    let playing = chapters.iter().rposition(|c| c.start as f32 <= at);
    ui.set_max_width((ui.available_width() - 12.0).max(0.0));
    for (n, c) in chapters.iter().enumerate() {
        let width = ui.available_width();
        let name = widgets::galley_wrapped(ui, &c.title, theme::semibold(13.5), theme::text(), (width - 84.0).max(60.0), 2);
        let (r, resp) = ui.allocate_exact_size(vec2(width, name.size().y + 18.0), Sense::click());
        let resp = named(resp, &c.title).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = playing == Some(n);
        if on || resp.hovered() {
            ui.painter().rect_filled(r, 10.0, theme::glass(if on { 0.12 } else { 0.07 }));
        }
        widgets::text_at(ui, pos2(r.left() + 10.0, r.top() + 9.0), &clock(c.start), theme::semibold(13.0), accent(ui), 62.0);
        ui.painter().galley(pos2(r.left() + 74.0, r.top() + 9.0), name, theme::text());
        if resp.clicked() {
            todo.push(Do::Seek(c.start));
        }
    }
}

/// Seconds as a player words them: "4:38", "1:02:03".
fn clock(secs: u32) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

fn related(app: &mut App, ui: &mut Ui, w: Option<&Watching>, scrolls: bool, todo: &mut Vec<Do>) {
    let Some(w) = w else { return };
    match &w.load {
        Load::Loading => {
            ui.horizontal(|ui| {
                widgets::loader(ui);
            });
            return;
        }
        Load::Failed(_) => {
            ui.label(RichText::new(crate::tr!("nav-load-failed")).color(theme::text_dim()));
            return;
        }
        Load::Ready => {}
    }
    let current = app.current_id().map(str::to_owned);
    let liked = |id: &str| app.ratings.is_liked(id, &app.liked);
    let acts = &mut app.actions;
    let mut rows = |ui: &mut Ui| {
        ui.set_max_width((ui.available_width() - if scrolls { 12.0 } else { 0.0 }).max(0.0));
        for v in w.info.related.items.iter().filter_map(|i| if let Item::Video(v) = i { Some(v) } else { None }).filter(|v| !v.short && current.as_deref() != Some(v.id.as_str())) {
            related_row(ui, v, liked(&v.id), acts, todo);
        }
        if w.info.related.more.is_some() {
            if w.fetching.is_none() && ui.cursor().top() < ui.clip_rect().bottom() + 600.0 {
                todo.push(Do::RelatedMore);
            }
            ui.add_space(10.0);
            ui.vertical_centered(widgets::loader);
        }
        ui.add_space(16.0);
    };
    if scrolls {
        egui::ScrollArea::vertical().id_salt(("tube-related", &w.id)).auto_shrink(false).show(ui, rows);
    } else {
        rows(ui);
    }
}

/// A related video: its picture, small, with its words beside it.
fn related_row(ui: &mut Ui, v: &Video, liked: bool, acts: &mut Vec<Action>, todo: &mut Vec<Do>) {
    let width = ui.available_width();
    let tw = (width * 0.44).clamp(120.0, 180.0);
    let th = thumb_height(tw);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, th + 10.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let resp = named(resp, &v.title).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
    if h > 0.0 {
        ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)).expand2(vec2(4.0, 0.0)), 12.0, theme::glass(0.07 * h));
    }
    let thumb = Rect::from_min_size(rect.min + vec2(0.0, 5.0), vec2(tw, th));
    ui.painter().rect_filled(thumb, 10.0, theme::glass(0.08));
    picture(ui, thumb, &v.thumbs, 10.0);
    badge(ui, thumb.translate(vec2(8.0, 5.0)), &v.badge, v.live);
    let x = thumb.right() + 10.0;
    let room = rect.right() - x - 2.0;
    let title = widgets::galley_wrapped(ui, &v.title, theme::semibold(13.5), theme::text(), room, 2);
    let title_h = title.size().y;
    widgets::galley_tipped(ui, pos2(x, thumb.top()), title, theme::text(), &v.title);
    let mut y = thumb.top() + title_h + 4.0;
    if let Some(c) = &v.channel {
        widgets::text_at(ui, pos2(x, y), &c.name, theme::regular(12.5), theme::text_dim(), room);
        y += 17.0;
    }
    widgets::text_at(ui, pos2(x, y), &v.meta, theme::regular(12.5), theme::text_dim(), room);
    widgets::right_click_menu(&resp).show(|ui| widgets::song_menu(ui, &v.track(), None, liked, None, None, acts));
    if resp.clicked() {
        todo.push(Do::Play(v.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(id: &str) -> Item {
        Item::Video(Video { id: id.into(), ..Default::default() })
    }

    #[test]
    fn as_many_cards_across_as_fit() {
        assert_eq!(columns(200.0).0, 1);
        assert_eq!(columns(CARD_MIN * 2.0 + GAP).0, 2);
        assert_eq!(columns(CARD_MIN * 2.0 + GAP - 1.0).0, 1);
        let (cols, w) = columns(920.0);
        assert_eq!(cols, 3);
        // They and their gaps fill the width, never more.
        assert!(cols as f32 * w + (cols - 1) as f32 * GAP <= 920.0 && w > CARD_MIN);
    }

    #[test]
    fn a_next_page_adds_what_is_new_and_ends_when_nothing_is() {
        let mut items = vec![video("a"), video("b")];
        let next = Feed { items: vec![video("b"), video("c")], more: Some(More { endpoint: "browse", token: "t2".into() }) };
        assert_eq!(append(&mut items, next, "t1"), Some(More { endpoint: "browse", token: "t2".into() }));
        assert_eq!(items.len(), 3);
        // Nothing new: the list ends, rather than ask for the same again.
        let same = Feed { items: vec![video("a")], more: Some(More { endpoint: "browse", token: "t3".into() }) };
        assert_eq!(append(&mut items, same, "t2"), None);
        // Nor on with the token it was asked by.
        let stuck = Feed { items: vec![video("d")], more: Some(More { endpoint: "browse", token: "t3".into() }) };
        assert_eq!(append(&mut items, stuck, "t3"), None);
        assert_eq!(items.len(), 4);
    }

    #[test]
    fn the_sidebar_lights_youtube_for_its_pages() {
        let lit = |p: Page| nav(&p).map(|(.., on)| on);
        assert_eq!(lit(Page::Tube(TubePage::Home)), [true, false, false, false]);
        assert_eq!(lit(Page::Tube(TubePage::Watch)), [true, false, false, false]);
        assert_eq!(lit(Page::Tube(TubePage::search("x".into()))), [true, false, false, false]);
        assert_eq!(lit(Page::Tube(TubePage::Subscriptions)), [false, true, false, false]);
        assert_eq!(lit(Page::Tube(TubePage::History)), [false, false, true, false]);
        assert_eq!(lit(Page::Home), [false, false, false, false]);
        assert_eq!(lit(Page::Tube(TubePage::watch_later())), [false, false, false, true]);
        assert_eq!(lit(Page::Tube(TubePage::Playlist("PLx".into()))), [true, false, false, false]);
    }

    #[test]
    fn times_as_a_player_words_them() {
        assert_eq!([0, 59, 278, 3723].map(clock), ["0:00", "0:59", "4:38", "1:02:03"]);
    }
}

