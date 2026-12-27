//! YouTube itself, beside YouTube Music: the pages youtube.com's own web client (`WEB`)
//! gets from InnerTube, read for their videos, channels and playlists. Search, the home
//! feed, subscriptions, a channel, a playlist, and a video's watch page (its details and
//! what's related).
//!
//! YouTube changes how these pages are laid out more often than what's in them. So
//! nothing here goes by where a list sits in the answer: an answer is walked for the
//! renderers of a video, a channel or a playlist, each read by its own shape (the
//! older `videoRenderer` kind and the newer `lockupViewModel`), in the order they come.
//!
//! Signed in, requests go as the account (the same sign-in YouTube Music uses, whose
//! cookies are youtube.com's too), so the feed, subscriptions and history are its own.

use serde_json::{Value, json};

use crate::model::{Link, Thumb, Track};
use crate::ytmapi::Api;

pub const ORIGIN: &str = "https://www.youtube.com";
/// The web client's name in what a play is reported with, and its site.
pub const CLIENT: (&str, &str) = ("WEB", ORIGIN);
/// The web client asked as. A version it answers in the shapes read here: a newer one
/// may lay pages out another way.
const VERSION: &str = "2.20251120.01.00";
/// Past Google's cookie consent page, as the signed-out site sends once it's answered.
const CONSENT: &str = "SOCS=CAISAiAD";

/// A channel's lists, newest first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Videos,
    Shorts,
    Live,
    Playlists,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Videos, Tab::Shorts, Tab::Live, Tab::Playlists];

    /// What the channel page is asked with for it.
    fn params(self) -> &'static str {
        match self {
            Tab::Videos => "EgZ2aWRlb3PyBgQKAjoA",
            Tab::Shorts => "EgZzaG9ydHPyBgUKA5oBAA==",
            Tab::Live => "EgdzdHJlYW1z8gYECgJ6AA==",
            Tab::Playlists => "EglwbGF5bGlzdHPyBgoKCEIGCgIQaCIA",
        }
    }
}

/// What a search is narrowed to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    #[default]
    All,
    Videos,
    Shorts,
    Channels,
    Playlists,
    Live,
}

/// A search's filters. `length` and `date` are YouTube's own numbers for them, 0 for any
/// (`LENGTHS`, `DATES`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Filter {
    pub kind: Kind,
    pub length: u8,
    pub date: u8,
    /// The most watched first, not the best match.
    pub popular: bool,
}

/// Under 3 minutes, 3 to 20, and over 20.
pub const LENGTHS: [u8; 3] = [4, 5, 2];
/// Today, this week, this month, this year.
pub const DATES: [u8; 4] = [2, 3, 4, 5];

impl Filter {
    /// As the search is asked with them: a small protobuf, its order (1) and its filters
    /// (2: date 1, type 2, length 3, live 8), in base64. `None` with none set.
    fn params(self) -> Option<String> {
        use base64::Engine;
        let kind = match self.kind {
            Kind::All | Kind::Live => 0,
            Kind::Videos => 1,
            Kind::Channels => 2,
            Kind::Playlists => 3,
            Kind::Shorts => 9,
        };
        let mut filters = Vec::new();
        for (field, value) in [(0x08, self.date), (0x10, kind), (0x18, self.length), (0x40, u8::from(self.kind == Kind::Live))] {
            if value > 0 {
                filters.extend([field, value]);
            }
        }
        let mut out = if self.popular { vec![0x08, 3] } else { Vec::new() };
        if !filters.is_empty() {
            out.extend([0x12, filters.len() as u8]);
            out.extend(filters);
        }
        (!out.is_empty()).then(|| base64::engine::general_purpose::STANDARD.encode(out))
    }
}

/// The account's Watch later, as a playlist's id.
pub const WATCH_LATER: &str = "WL";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Video {
    pub id: String,
    pub title: String,
    /// The channel, with its id when the page gives one.
    pub channel: Option<Link>,
    pub avatar: Option<String>,
    pub thumbs: Vec<Thumb>,
    /// Seconds; none for a live stream or a premiere.
    pub duration: Option<u32>,
    /// What stands on the thumbnail: "12:34", "LIVE", "Upcoming".
    pub badge: String,
    /// Views and age as the page words them: "2.7M views • 5 years ago".
    pub meta: String,
    pub live: bool,
    /// A Short: upright, under a minute or three.
    pub short: bool,
    /// How much of it the account has watched, 0 to 1.
    pub watched: Option<f32>,
}

impl Video {
    /// As the player takes it: a video to show, by its channel.
    pub fn track(&self) -> Track {
        Track { id: self.id.clone(), title: self.title.clone(), artists: self.channel.iter().cloned().collect(), duration: self.duration, thumbs: self.thumbs.clone(), video: true, ..Default::default() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Channel {
    pub id: String,
    pub name: String,
    /// Its handle and subscribers, as worded.
    pub meta: String,
    pub thumbs: Vec<Thumb>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    pub channel: Option<Link>,
    /// "Playlist • 12 videos", as worded.
    pub meta: String,
    pub thumbs: Vec<Thumb>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Video(Video),
    Channel(Channel),
    Playlist(Playlist),
}

impl Item {
    fn key(&self) -> &str {
        match self {
            Item::Video(v) => &v.id,
            Item::Channel(c) => &c.id,
            Item::Playlist(p) => &p.id,
        }
    }
}

/// Where a list's next page is asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct More {
    pub endpoint: &'static str,
    pub token: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub items: Vec<Item>,
    pub more: Option<More>,
}

/// A part of a description: plain, or leading somewhere.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub to: Option<To>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum To {
    Url(String),
    /// This many seconds into the video itself.
    Time(u32),
    Video(String),
    Channel(String),
    /// A hashtag, or anything else YouTube searches for.
    Search(String),
}

/// A part of a video, as its maker (or YouTube) divided it.
#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    /// Seconds into the video.
    pub start: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Watch {
    pub id: String,
    pub title: String,
    pub channel: Option<Link>,
    pub avatar: Option<String>,
    pub subscribers: String,
    /// Whether the account is subscribed; `None` signed out.
    pub subscribed: Option<bool>,
    pub views: String,
    pub date: String,
    /// On air now: a stream that has no file yet, which is all the player plays.
    pub live: bool,
    /// The like count, short: "6.9M". Empty when hidden.
    pub likes: String,
    pub description: Vec<Span>,
    pub chapters: Vec<Chapter>,
    pub related: Feed,
    /// What YouTube would play next.
    pub autoplay: Option<String>,
    /// The "Most replayed" graph and the exact like count.
    pub replayed: crate::heatmap::WatchInfo,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelPage {
    pub id: String,
    pub name: String,
    /// Handle, subscribers and how many videos, as worded.
    pub meta: String,
    pub description: String,
    pub avatar: Vec<Thumb>,
    pub banner: Vec<Thumb>,
    pub subscribed: Option<bool>,
    /// The lists it has, of those shown here.
    pub tabs: Vec<Tab>,
    pub videos: Feed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaylistPage {
    pub id: String,
    pub title: String,
    pub channel: Option<Link>,
    pub meta: String,
    pub description: String,
    pub videos: Feed,
}

// ---------------------------------------------------------------------------- requests

/// POST `body` to youtube.com's `/youtubei/v1/<endpoint>` as its web client: as the account
/// when `auth` and signed in, else as a visitor.
pub async fn call(api: &Api, endpoint: &str, mut body: Value, auth: bool) -> anyhow::Result<Value> {
    let account = if auth { api.account() } else { None };
    // Signed in, the account's own visitor ID, as the site sends; else the one the app
    // already has. Without one the pages still answer.
    let visitor = match account.as_ref().and_then(|a| a.visitor_data.clone()) {
        Some(v) => v,
        None => api.visitor_data(false).await.unwrap_or_default(),
    };
    let locale = api.locale();
    let mut client = json!({ "clientName": "WEB", "clientVersion": VERSION, "platform": "DESKTOP", "hl": locale.hl, "gl": locale.gl, "userAgent": crate::webmusic::UA });
    if !visitor.is_empty() {
        client["visitorData"] = visitor.clone().into();
    }
    body["context"] = json!({ "client": client, "request": { "useSsl": true }, "user": { "lockedSafetyMode": false } });
    let mut req = crate::proxy::http()
        .post(format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false"))
        .header("User-Agent", crate::webmusic::UA)
        .header("Origin", ORIGIN)
        .header("X-Origin", ORIGIN)
        .header("Referer", format!("{ORIGIN}/"))
        .header("X-YouTube-Client-Name", "1")
        .header("X-YouTube-Client-Version", VERSION)
        .timeout(std::time::Duration::from_secs(15));
    if !visitor.is_empty() {
        req = req.header("X-Goog-Visitor-Id", &visitor);
    }
    req = match &account {
        Some(a) => a.sign(req, ORIGIN)?,
        None => req.header("Cookie", CONSENT),
    };
    // Errors leave the URL out, as the app's other requests do.
    let resp = req.json(&body).send().await.map_err(|e| anyhow::Error::from(e.without_url()))?;
    if let Some(a) = &account {
        api.keep(a, resp.headers().get_all("set-cookie").iter().filter_map(|c| c.to_str().ok()));
    }
    let status = resp.status();
    let text = resp.text().await.map_err(|e| anyhow::Error::from(e.without_url()))?;
    if !status.is_success() {
        let msg = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["error"]["message"].as_str().map(str::to_owned));
        anyhow::bail!(crate::ytmapi::ApiError { status: status.as_u16(), msg: msg.unwrap_or_default() });
    }
    Ok(serde_json::from_str(&text)?)
}

pub async fn search(api: &Api, query: &str, filter: Filter, auth: bool) -> anyhow::Result<Feed> {
    let mut body = json!({ "query": query });
    if let Some(params) = filter.params() {
        body["params"] = params.into();
    }
    let v = call(api, "search", body, auth).await?;
    Ok(feed(&v["contents"], "search"))
}

/// The next page of a list, by what its last page gave (`Feed::more`).
pub async fn more(api: &Api, at: &More, auth: bool) -> anyhow::Result<Feed> {
    let v = call(api, at.endpoint, json!({ "continuation": at.token }), auth).await?;
    Ok(feed(&v, at.endpoint))
}

/// The account's recommendations. Signed out, YouTube has none to give (its home page
/// only says to search): then what's popular where the app is set to.
pub async fn home(api: &Api, auth: bool) -> anyhow::Result<Feed> {
    if auth && api.account().is_some() {
        let v = call(api, "browse", json!({ "browseId": "FEwhat_to_watch" }), true).await?;
        let found = feed(&v["contents"], "browse");
        if !found.items.is_empty() {
            return Ok(found);
        }
    }
    popular(api).await
}

/// The videos people are pushing up this week (YouTube's Hype chart, which took the
/// place of Trending), for the country in Settings.
pub async fn popular(api: &Api) -> anyhow::Result<Feed> {
    let v = call(api, "browse", json!({ "browseId": "FEhype_leaderboard" }), false).await?;
    let mut found = feed(&v["contents"], "browse");
    // A chart: its shelves are the whole of it.
    found.more = None;
    Ok(found)
}

/// The newest videos of the channels the account is subscribed to.
pub async fn subscriptions(api: &Api) -> anyhow::Result<Feed> {
    let v = call(api, "browse", json!({ "browseId": "FEsubscriptions" }), true).await?;
    Ok(feed(&v["contents"], "browse"))
}

/// What the account watched, latest first.
pub async fn history(api: &Api) -> anyhow::Result<Feed> {
    let v = call(api, "browse", json!({ "browseId": "FEhistory" }), true).await?;
    Ok(feed(&v["contents"], "browse"))
}

/// A channel: who it is, and one of its lists.
pub async fn channel(api: &Api, id: &str, tab: Tab, auth: bool) -> anyhow::Result<ChannelPage> {
    let v = call(api, "browse", json!({ "browseId": id, "params": tab.params() }), auth).await?;
    Ok(channel_page(&v, id))
}

pub async fn playlist(api: &Api, id: &str, auth: bool) -> anyhow::Result<PlaylistPage> {
    let browse = if id.starts_with("VL") { id.to_owned() } else { format!("VL{id}") };
    let v = call(api, "browse", json!({ "browseId": browse }), auth).await?;
    Ok(playlist_page(&v, id.strip_prefix("VL").unwrap_or(id)))
}

/// Put a video in the account's Watch later.
pub async fn watch_later(api: &Api, video_id: &str) -> anyhow::Result<()> {
    let v = call(api, "browse/edit_playlist", json!({ "playlistId": WATCH_LATER, "actions": [{ "action": "ACTION_ADD_VIDEO", "addedVideoId": video_id }] }), true).await?;
    anyhow::ensure!(v["status"] == "STATUS_SUCCEEDED", "not saved: {}", v["status"]);
    Ok(())
}

/// A video's watch page: its details and what's related.
pub async fn watch(api: &Api, video_id: &str, auth: bool) -> anyhow::Result<Watch> {
    let v = call(api, "next", json!({ "videoId": video_id }), auth).await?;
    Ok(watch_page(&v, video_id))
}

// ---------------------------------------------------------------------------- reading

/// A text as InnerTube writes one: `simpleText`, `runs` or `content`.
fn text(v: &Value) -> Option<String> {
    if let Some(s) = v["simpleText"].as_str().or(v["content"].as_str()).or(v.as_str()) {
        return Some(s.to_owned());
    }
    let runs = v["runs"].as_array()?;
    Some(runs.iter().filter_map(|r| r["text"].as_str()).collect())
}

fn text_or_empty(v: &Value) -> String {
    text(v).unwrap_or_default()
}

/// Thumbnails, under `thumbnails` or `sources` or as a list.
fn thumbs(v: &Value) -> Vec<Thumb> {
    let list = v["thumbnails"].as_array().or(v["sources"].as_array()).or(v.as_array());
    list.into_iter()
        .flatten()
        .filter_map(|t| {
            let url = t["url"].as_str()?;
            // A channel's picture may come without its scheme.
            let url = if url.starts_with("//") { format!("https:{url}") } else { url.to_owned() };
            Some(Thumb { url, width: t["width"].as_u64().unwrap_or(0) as u32, height: t["height"].as_u64().unwrap_or(0) as u32 })
        })
        .collect()
}

/// "1:02:03" in seconds; `None` for what isn't a length ("LIVE").
fn secs(s: &str) -> Option<u32> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    if !(2..=3).contains(&parts.len()) || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    parts.iter().try_fold(0u32, |total, p| total.checked_mul(60)?.checked_add(p.parse().ok()?))
}

/// The first value under `key`, anywhere in `v`.
fn find<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key).or_else(|| m.values().find_map(|v| find(v, key))),
        Value::Array(a) => a.iter().find_map(|v| find(v, key)),
        _ => None,
    }
}

/// The channel a part of a page leads to: the first browse id in it that is one.
fn channel_id(v: &Value) -> Option<String> {
    match v {
        Value::Object(m) => {
            if let Some(id) = m.get("browseEndpoint").and_then(|b| b["browseId"].as_str()).filter(|id| id.starts_with("UC")) {
                return Some(id.to_owned());
            }
            m.values().find_map(channel_id)
        }
        Value::Array(a) => a.iter().find_map(channel_id),
        _ => None,
    }
}

fn join(parts: impl IntoIterator<Item = String>) -> String {
    parts.into_iter().filter(|p| !p.trim().is_empty()).collect::<Vec<_>>().join(" • ")
}

/// A `videoRenderer` and its kin (`compactVideoRenderer`, `gridVideoRenderer`,
/// `playlistVideoRenderer`): the shape search and older pages have.
fn video(r: &Value) -> Option<Video> {
    let id = r["videoId"].as_str()?.to_owned();
    let title = text(&r["title"])?;
    let by = [&r["ownerText"], &r["longBylineText"], &r["shortBylineText"]].into_iter().find(|b| !b.is_null());
    let channel = by.and_then(|b| Some(Link { name: text(b)?, id: channel_id(b) })).filter(|l| !l.name.is_empty());
    let avatar = find(&r["channelThumbnailSupportedRenderers"], "thumbnails").or_else(|| find(&r["channelThumbnail"], "thumbnails")).and_then(|t| t[0]["url"].as_str()).map(str::to_owned);
    let length = text(&r["lengthText"]).or_else(|| find(&r["thumbnailOverlays"], "thumbnailOverlayTimeStatusRenderer").and_then(|o| text(&o["text"])));
    let style = find(&r["thumbnailOverlays"], "thumbnailOverlayTimeStatusRenderer").and_then(|o| o["style"].as_str()).unwrap_or_default();
    let badges = r["badges"].as_array().into_iter().flatten();
    let live = style == "LIVE" || badges.clone().any(|b| b["metadataBadgeRenderer"]["style"] == "BADGE_STYLE_TYPE_LIVE_NOW");
    let duration = r["lengthSeconds"].as_str().and_then(|s| s.parse().ok()).or_else(|| length.as_deref().and_then(secs)).filter(|_| !live);
    let views = text(&r["shortViewCountText"]).or_else(|| text(&r["viewCountText"])).unwrap_or_default();
    // A playlist's row words both in one: "679K views • 4 years ago".
    let meta = match text(&r["videoInfo"]) {
        Some(info) => info,
        None => join([views, text_or_empty(&r["publishedTimeText"])]),
    };
    // A chart's row has neither, only its place: "#1 hyped".
    let meta = if meta.is_empty() { join(badges.clone().filter_map(|b| b["metadataBadgeRenderer"]["label"].as_str().map(str::to_owned))) } else { meta };
    let watched = find(&r["thumbnailOverlays"], "thumbnailOverlayResumePlaybackRenderer").and_then(|o| o["percentDurationWatched"].as_f64()).map(|p| (p / 100.0) as f32);
    let badge = if live { "LIVE".to_owned() } else { length.unwrap_or_default().trim().to_owned() };
    Some(Video { id, title, channel, avatar, thumbs: thumbs(&r["thumbnail"]), duration, badge, meta, live, short: false, watched })
}

/// The rows of words under a `lockupViewModel`'s title, each row its parts.
fn lockup_rows(meta: &Value) -> Vec<Vec<String>> {
    let rows = meta["metadata"]["contentMetadataViewModel"]["metadataRows"].as_array();
    rows.into_iter()
        .flatten()
        .map(|row| {
            row["metadataParts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    // Beside an icon the words are short for it ("24M" by a play arrow): said
                    // in full, they stand alone.
                    let full = p["accessibilityLabel"].as_str().filter(|_| !p["leadingIcon"].is_null());
                    full.map(str::to_owned).or_else(|| text(&p["text"]))
                })
                .filter(|t| !t.trim().is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|row| !row.is_empty())
        .collect()
}

/// A `lockupViewModel`: the shape newer pages have for a video and for a playlist alike.
fn lockup(r: &Value) -> Option<Item> {
    let id = r["contentId"].as_str()?.to_owned();
    let meta = &r["metadata"]["lockupMetadataViewModel"];
    let title = text(&meta["title"])?;
    let mut rows = lockup_rows(meta);
    // One channel's picture, or a stack of them for a video made together.
    let avatar_at = &meta["image"];
    let avatar = find(avatar_at, "sources").and_then(|s| s[0]["url"].as_str()).map(str::to_owned);
    let image = &r["contentImage"];
    match r["contentType"].as_str().unwrap_or_default() {
        "LOCKUP_CONTENT_TYPE_VIDEO" => {
            // The channel's row comes first where the page isn't the channel's own: there
            // the one row is the views and the age.
            let name = (rows.len() >= 2).then(|| rows.remove(0)).and_then(|row| row.into_iter().next());
            let channel = name.map(|name| Link { name, id: channel_id(avatar_at).or_else(|| channel_id(&meta["metadata"])) });
            let badge = find(image, "thumbnailBadgeViewModel").and_then(|b| b["text"].as_str()).unwrap_or_default().trim().to_owned();
            let live = find(image, "thumbnailBadgeViewModel").is_some_and(|b| b["badgeStyle"] == "THUMBNAIL_OVERLAY_BADGE_STYLE_LIVE");
            let watched = find(image, "thumbnailOverlayProgressBarViewModel").and_then(|p| p["startPercent"].as_f64()).map(|p| (p / 100.0) as f32);
            let duration = secs(&badge).filter(|_| !live);
            let thumbs = thumbs(&image["thumbnailViewModel"]["image"]);
            Some(Item::Video(Video { id, title, channel, avatar, thumbs, duration, badge, meta: join(rows.into_iter().flatten()), live, short: false, watched }))
        }
        // A mix is made up as it plays: there's no page of it to open.
        "LOCKUP_CONTENT_TYPE_PLAYLIST" | "LOCKUP_CONTENT_TYPE_COURSE" | "LOCKUP_CONTENT_TYPE_PODCAST" | "LOCKUP_CONTENT_TYPE_ALBUM" if !id.starts_with("RD") => {
            let by = &meta["metadata"]["contentMetadataViewModel"]["metadataRows"][0];
            let name = rows.first().and_then(|row| row.first().cloned());
            let channel = channel_id(by).and_then(|id| Some(Link { name: name?, id: Some(id) }));
            let count = find(image, "thumbnailBadgeViewModel").and_then(|b| b["text"].as_str()).unwrap_or_default().to_owned();
            // Its first row is who made it, the last its first videos: neither is about it.
            let kind = rows.first().map(|row| row.iter().skip(1).cloned().collect::<Vec<_>>()).unwrap_or_default();
            let thumbs = thumbs(&image["collectionThumbnailViewModel"]["primaryThumbnail"]["thumbnailViewModel"]["image"]);
            Some(Item::Playlist(Playlist { id, title, channel, meta: join(kind.into_iter().chain([count])), thumbs }))
        }
        _ => None,
    }
}

/// A Short, as a shelf of them has it.
fn short(r: &Value) -> Option<Video> {
    let reel = find(&r["onTap"], "reelWatchEndpoint")?;
    let id = reel["videoId"].as_str()?.to_owned();
    let title = text(&r["overlayMetadata"]["primaryText"]).or_else(|| r["accessibilityText"].as_str().map(str::to_owned))?;
    // Its cover. The other is the video's first frame, black as often as not.
    let own = find(&r["thumbnailViewModel"], "sources").map(thumbs).unwrap_or_else(|| thumbs(&r["thumbnail"]));
    let thumbs = if own.is_empty() { thumbs(&reel["thumbnail"]) } else { own };
    let words = &r["overlayMetadata"];
    let views = text(&words["secondaryText"]).or_else(|| text(&words["secondRow"]["metadataParts"][0]["text"])).unwrap_or_default();
    Some(Video { id, title, thumbs, meta: views, short: true, ..Default::default() })
}

fn channel_card(r: &Value) -> Option<Channel> {
    let id = r["channelId"].as_str()?.to_owned();
    // The handle stands where the subscribers did, and they where the videos did.
    let meta = join([text_or_empty(&r["subscriberCountText"]), text_or_empty(&r["videoCountText"])]);
    Some(Channel { id, name: text(&r["title"])?, meta, thumbs: thumbs(&r["thumbnail"]) })
}

fn playlist_card(r: &Value) -> Option<Playlist> {
    let id = r["playlistId"].as_str().filter(|id| !id.starts_with("RD"))?.to_owned();
    let by = [&r["longBylineText"], &r["shortBylineText"]].into_iter().find(|b| !b.is_null());
    let channel = by.and_then(|b| Some(Link { name: text(b)?, id: channel_id(b) }));
    let count = text(&r["videoCountText"]).or_else(|| r["videoCount"].as_str().map(|n| format!("{n} videos"))).unwrap_or_default();
    let cover = if r["thumbnails"].is_array() { &r["thumbnails"][0] } else { &r["thumbnail"] };
    Some(Playlist { id, title: text(&r["title"])?, channel, meta: count, thumbs: thumbs(cover) })
}

/// What holds renderers that aren't the page's own list: a video's menu and overlays,
/// the player's end screen, the panels beside it, the page's top bar.
const NOT_THE_LIST: &[&str] = &["menu", "menuButton", "thumbnailOverlays", "overlays", "playerOverlays", "engagementPanels", "topbar", "frameworkUpdates", "microformat", "responseContext", "header", "sidebar", "metadata"];

/// Every video, channel and playlist under `v`, in the order they come, and the tokens
/// for more of them.
fn walk(v: &Value, items: &mut Vec<Item>, tokens: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (key, inner) in m {
                let found = match key.as_str() {
                    "videoRenderer" | "compactVideoRenderer" | "gridVideoRenderer" | "playlistVideoRenderer" => video(inner).map(Item::Video),
                    "lockupViewModel" => lockup(inner),
                    "shortsLockupViewModel" => short(inner).map(Item::Video),
                    "channelRenderer" | "gridChannelRenderer" => channel_card(inner).map(Item::Channel),
                    "playlistRenderer" | "gridPlaylistRenderer" | "compactPlaylistRenderer" => playlist_card(inner).map(Item::Playlist),
                    "continuationItemRenderer" => {
                        if let Some(token) = find(inner, "continuationCommand").and_then(|c| c["token"].as_str()) {
                            tokens.push(token.to_owned());
                        }
                        continue;
                    }
                    key if NOT_THE_LIST.contains(&key) => continue,
                    key if key.ends_with("Renderer") || key.ends_with("ViewModel") || matches!(inner, Value::Array(_) | Value::Object(_)) => {
                        walk(inner, items, tokens);
                        continue;
                    }
                    _ => continue,
                };
                items.extend(found);
            }
        }
        Value::Array(a) => a.iter().for_each(|v| walk(v, items, tokens)),
        _ => {}
    }
}

/// The list in `v`, each thing once, with where its next page is asked for.
fn feed(v: &Value, endpoint: &'static str) -> Feed {
    let (mut items, mut tokens) = (Vec::new(), Vec::new());
    walk(v, &mut items, &mut tokens);
    let mut seen = std::collections::HashSet::new();
    items.retain(|i| seen.insert(i.key().to_owned()));
    // The list's own comes last: a shelf inside it may have one of its own before.
    Feed { items, more: tokens.pop().map(|token| More { endpoint, token }) }
}

/// A description's words with what parts of them lead to. `commandRuns` count in UTF-16
/// units, as JavaScript does.
fn description(d: &Value) -> Vec<Span> {
    let Some(content) = d["content"].as_str() else { return Vec::new() };
    let units: Vec<u16> = content.encode_utf16().collect();
    let piece = |from: usize, to: usize| String::from_utf16_lossy(&units[from.min(units.len())..to.min(units.len())]);
    let mut runs: Vec<(usize, usize, To)> = d["commandRuns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let (start, len) = (r["startIndex"].as_u64()? as usize, r["length"].as_u64()? as usize);
            let command = &r["onTap"]["innertubeCommand"];
            let to = if let Some(url) = command["urlEndpoint"]["url"].as_str() {
                To::Url(redirect_target(url))
            } else if let Some(id) = command["watchEndpoint"]["videoId"].as_str() {
                match command["watchEndpoint"]["startTimeSeconds"].as_u64() {
                    Some(at) => To::Time(at as u32),
                    None => To::Video(id.to_owned()),
                }
            } else if let Some(id) = command["browseEndpoint"]["browseId"].as_str().filter(|id| id.starts_with("UC")) {
                To::Channel(id.to_owned())
            } else if !command["browseEndpoint"].is_null() || !command["searchEndpoint"].is_null() {
                To::Search(piece(start, start + len).trim().to_owned())
            } else {
                return None;
            };
            Some((start, start + len, to))
        })
        .collect();
    runs.sort_by_key(|r| r.0);
    let (mut out, mut at) = (Vec::new(), 0);
    for (start, end, to) in runs {
        if start < at || end > units.len() {
            continue;
        }
        if start > at {
            out.push(Span { text: piece(at, start), to: None });
        }
        out.push(Span { text: piece(start, end), to: Some(to) });
        at = end;
    }
    if at < units.len() {
        out.push(Span { text: piece(at, units.len()), to: None });
    }
    out
}

/// Where a link in a description really goes: YouTube sends it through its own
/// `/redirect?q=` page.
fn redirect_target(url: &str) -> String {
    let query = url.split_once("/redirect?").map(|(_, q)| q);
    let target = query.and_then(|q| q.split('&').find_map(|p| p.strip_prefix("q=")));
    match target {
        Some(t) => percent_decode(t),
        None if url.starts_with('/') => format!("{ORIGIN}{url}"),
        None => url.to_owned(),
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push(hi << 4 | lo);
                i += 3;
            }
            (b'+', ..) => {
                out.push(b' ');
                i += 1;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A video's chapters: those its maker wrote, else those YouTube made out.
fn chapters(v: &Value) -> Vec<Chapter> {
    let bars = find(&v["playerOverlays"], "markersMap").and_then(|m| m.as_array());
    let of = |key: &str| bars.into_iter().flatten().find(|m| m["key"] == key).and_then(|m| m["value"]["chapters"].as_array());
    let list = of("DESCRIPTION_CHAPTERS").or_else(|| of("AUTO_CHAPTERS"));
    list.into_iter()
        .flatten()
        .filter_map(|c| {
            let c = &c["chapterRenderer"];
            Some(Chapter { title: text(&c["title"])?, start: (c["timeRangeStartMillis"].as_u64()? / 1000) as u32 })
        })
        .collect()
}

fn watch_page(v: &Value, video_id: &str) -> Watch {
    let columns = &v["contents"]["twoColumnWatchNextResults"];
    let primary = find(&columns["results"], "videoPrimaryInfoRenderer").unwrap_or(&Value::Null);
    let secondary = find(&columns["results"], "videoSecondaryInfoRenderer").unwrap_or(&Value::Null);
    let owner = &secondary["owner"]["videoOwnerRenderer"];
    let channel = text(&owner["title"]).filter(|n| !n.is_empty()).map(|name| Link { name, id: channel_id(&owner["navigationEndpoint"]).or_else(|| channel_id(&owner["title"])) });
    let views = &primary["viewCount"]["videoViewCountRenderer"];
    let like = find(&primary["videoActions"], "likeButtonViewModel").and_then(|l| find(l, "defaultButtonViewModel")).map(|b| &b["buttonViewModel"]["title"]);
    // "Like" when the count is hidden: only a number is one.
    let likes = like.and_then(|t| t.as_str()).filter(|t| t.chars().next().is_some_and(|c| c.is_ascii_digit())).unwrap_or_default().to_owned();
    let subscribe = &secondary["subscribeButton"]["subscribeButtonRenderer"];
    let description = match description(&secondary["attributedDescription"]) {
        spans if !spans.is_empty() => spans,
        _ => text(&secondary["description"]).map(|text| vec![Span { text, to: None }]).unwrap_or_default(),
    };
    Watch {
        id: video_id.to_owned(),
        title: text_or_empty(&primary["title"]),
        channel,
        avatar: thumbs(&owner["thumbnail"]).last().map(|t| t.url.clone()),
        subscribers: text_or_empty(&owner["subscriberCountText"]),
        subscribed: subscribe["subscribed"].as_bool().filter(|_| !crate::ytmapi::logged_out(v)),
        views: text(&views["viewCount"]).or_else(|| text(&views["shortViewCount"])).unwrap_or_default(),
        date: text(&primary["dateText"]).unwrap_or_default(),
        live: views["isLive"].as_bool().unwrap_or(false),
        likes,
        description,
        chapters: chapters(v),
        related: feed(&columns["secondaryResults"], "next"),
        autoplay: find(&columns["autoplay"], "autoplayVideo").and_then(|a| a["watchEndpoint"]["videoId"].as_str()).map(str::to_owned),
        replayed: crate::heatmap::read(v),
    }
}

fn channel_page(v: &Value, id: &str) -> ChannelPage {
    let about = &v["metadata"]["channelMetadataRenderer"];
    let head = &v["header"]["pageHeaderRenderer"]["content"]["pageHeaderViewModel"];
    let name = about["title"].as_str().map(str::to_owned).or_else(|| text(&head["title"]["dynamicTextViewModel"]["text"])).unwrap_or_default();
    let avatar = match thumbs(&about["avatar"]) {
        found if !found.is_empty() => found,
        _ => find(&head["image"], "sources").map(thumbs).unwrap_or_default(),
    };
    let subscribe = find(&v["header"], "subscribeButtonRenderer");
    // By what each is asked with: their names are in the account's language.
    let asked: Vec<&str> = v["contents"]["twoColumnBrowseResultsRenderer"]["tabs"].as_array().into_iter().flatten().filter_map(|t| t["tabRenderer"]["endpoint"]["browseEndpoint"]["params"].as_str()).collect();
    ChannelPage {
        id: about["externalId"].as_str().unwrap_or(id).to_owned(),
        name,
        meta: join(lockup_rows(head).into_iter().flatten()),
        description: about["description"].as_str().unwrap_or_default().to_owned(),
        avatar,
        banner: find(&head["banner"], "sources").map(thumbs).unwrap_or_default(),
        subscribed: subscribe.and_then(|s| s["subscribed"].as_bool()).filter(|_| !crate::ytmapi::logged_out(v)),
        tabs: Tab::ALL.into_iter().filter(|t| asked.iter().any(|a| a.get(..9) == t.params().get(..9))).collect(),
        videos: feed(&v["contents"], "browse"),
    }
}

fn playlist_page(v: &Value, id: &str) -> PlaylistPage {
    let about = &v["metadata"]["playlistMetadataRenderer"];
    let head = &v["header"]["playlistHeaderRenderer"];
    let title = about["title"].as_str().map(str::to_owned).or_else(|| text(&head["title"])).or_else(|| v["header"]["pageHeaderRenderer"]["pageTitle"].as_str().map(str::to_owned)).unwrap_or_default();
    let owner = find(&v["header"], "ownerText").or_else(|| find(&v["sidebar"], "videoOwnerRenderer").map(|o| &o["title"]));
    let channel = owner.and_then(|o| Some(Link { name: text(o)?, id: channel_id(o) })).filter(|l| !l.name.is_empty());
    let count = text(&head["numVideosText"]).unwrap_or_default();
    PlaylistPage { id: id.to_owned(), title, channel, meta: join([count, text_or_empty(&head["viewCountText"])]), description: about["description"].as_str().unwrap_or_default().to_owned(), videos: feed(&v["contents"], "browse") }
}

// ---------------------------------------------------------------------------- subtitles

/// A video's subtitles in one language, as its player lists them.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionTrack {
    pub url: String,
    /// "en", "vi", "pt-BR".
    pub lang: String,
    /// As YouTube names it: "English", "English (auto-generated)".
    pub name: String,
    /// Made by speech recognition, a line rolling in under the last.
    pub auto: bool,
}

/// A line of subtitles and when it shows, in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: f32,
    pub end: f32,
    pub text: String,
}

/// One of a video's audio tracks: its own, or a dub.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioTrack {
    pub id: String,
    /// As YouTube names it: "English original", "Vietnamese".
    pub name: String,
    /// What plays unless another is picked.
    pub own: bool,
}

/// A height a video can be shown at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    /// As YouTube names it: 1080 for 1080p.
    pub p: u32,
    pub fps: u32,
}

/// What there is to pick from for a video.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    pub captions: Vec<CaptionTrack>,
    /// Empty with only one.
    pub audio: Vec<AudioTrack>,
    /// The tallest first.
    pub qualities: Vec<Quality>,
}

/// A video's subtitles, audio tracks and heights. They're the player's to say (the watch
/// page doesn't): this reads the answer the stream comes from (`innertube::player_response`),
/// which is in English, and puts its languages in the app's.
pub fn choices(resp: &Value) -> Choices {
    Choices { captions: tracks_in(resp), audio: audio_in(resp), qualities: qualities_in(resp, crate::innertube::plays_vp9) }
}

fn formats(resp: &Value) -> &[Value] {
    resp["streamingData"]["adaptiveFormats"].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// `name`, a track's in the language of `code`, as the app's language has it: YouTube's starts
/// with the language, "English (US) original". One that doesn't stays as it is.
fn translated(name: &str, code: &str, language_name: impl Fn(&str) -> String) -> String {
    if let Some(name) = name.strip_suffix(" original") {
        return crate::tr!("tube-track-original", name = translated(name, code, language_name));
    }
    if let Some(name) = name.strip_suffix(" (auto-generated)") {
        return crate::tr!("tube-track-auto", name = translated(name, code, language_name));
    }
    let all = crate::locale::LANGUAGES;
    if let Some(whole) = all.iter().find(|l| l.1 == name) {
        return language_name(whole.0);
    }
    // One of a region that isn't listed, or with a name of its own: the language alone.
    let bare = |s: &str| s.split(['(', '（']).next().unwrap_or_default().trim().to_owned();
    let language = code.split('-').next();
    let listed = all.iter().find(|l| l.0.split('-').next() == language);
    match listed.and_then(|l| Some((l.0, name.strip_prefix(bare(l.1).as_str())?))) {
        Some((listed, rest)) => bare(&language_name(listed)) + rest,
        None => name.to_owned(),
    }
}

fn audio_in(resp: &Value) -> Vec<AudioTrack> {
    let formats = formats(resp);
    let own = crate::innertube::audio_format(formats, 140).or_else(|| crate::innertube::audio_format(formats, 251)).and_then(|f| f["audioTrack"]["id"].as_str());
    let mut out: Vec<AudioTrack> = Vec::new();
    for t in formats.iter().map(|f| &f["audioTrack"]) {
        let (Some(id), Some(name)) = (t["id"].as_str(), t["displayName"].as_str()) else { continue };
        if out.iter().all(|a| a.id != id) {
            // An id is its language and a number: "en-US.4".
            out.push(AudioTrack { id: id.to_owned(), name: translated(name, id.split('.').next().unwrap_or_default(), crate::i18n::content_language_name), own: own == Some(id) });
        }
    }
    if out.len() < 2 {
        return Vec::new();
    }
    // Its own first, the dubs by name.
    out.sort_by(|a, b| b.own.cmp(&a.own).then_with(|| a.name.cmp(&b.name)));
    out
}

/// `taller`: whether a format over 1080p, where there's no H.264, plays too.
fn qualities_in(resp: &Value, taller: impl Fn(&Value) -> bool) -> Vec<Quality> {
    let formats = formats(resp);
    let mut out: Vec<Quality> = formats
        .iter()
        .filter(|f| crate::innertube::plays_h264(f) || taller(f))
        .filter_map(|f| {
            Some(Quality { p: crate::innertube::named(f)? as u32, fps: f["fps"].as_u64().unwrap_or(30) as u32 })
        })
        .filter(|q| q.p <= 2160)
        .collect();
    // Of two as tall, the one that plays (`innertube::pick_video`).
    out.sort_by_key(|q| (std::cmp::Reverse(q.p), q.fps));
    out.dedup_by_key(|q| q.p);
    out
}

fn tracks_in(resp: &Value) -> Vec<CaptionTrack> {
    let list = resp["captions"]["playerCaptionsTracklistRenderer"]["captionTracks"].as_array();
    list.into_iter()
        .flatten()
        .filter_map(|t| {
            let lang = t["languageCode"].as_str()?;
            Some(CaptionTrack { url: t["baseUrl"].as_str()?.to_owned(), lang: lang.to_owned(), name: translated(&text_or_empty(&t["name"]), lang, crate::i18n::content_language_name), auto: t["kind"] == "asr" })
        })
        .collect()
}

/// A track's lines. (As written or recognized only: YouTube refuses this player the
/// ones it translates itself, `tlang`, with a 429.)
pub async fn cues(track: &CaptionTrack) -> anyhow::Result<Vec<Cue>> {
    let url = format!("{}&fmt=json3", track.url);
    // Errors leave the URL out: it's signed for the address that asked.
    let without_url = |e: reqwest::Error| anyhow::Error::from(e.without_url());
    let resp = crate::proxy::http().get(&url).header("User-Agent", crate::innertube::UA).timeout(std::time::Duration::from_secs(15)).send().await.map_err(without_url)?;
    let v: Value = resp.error_for_status().map_err(without_url)?.json().await.map_err(without_url)?;
    Ok(cues_in(&v))
}

/// The lines of YouTube's `json3` subtitles: every event that has words. (The others
/// set a window up, or only break the line in one that rolls.)
fn cues_in(v: &Value) -> Vec<Cue> {
    let mut out: Vec<Cue> = v["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let said: String = e["segs"].as_array()?.iter().filter_map(|s| s["utf8"].as_str()).collect();
            let said = said.trim_matches(['\n', ' ']);
            let start = e["tStartMs"].as_f64()? as f32 / 1000.0;
            let lasts = e["dDurationMs"].as_f64().unwrap_or(0.0) as f32 / 1000.0;
            (!said.is_empty() && lasts > 0.0).then(|| Cue { start, end: start + lasts, text: said.to_owned() })
        })
        .collect();
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

/// The lines showing at `at` seconds, oldest first: two at most, as recognized speech
/// rolls one in under the last.
pub fn lines_at(cues: &[Cue], at: f32) -> Vec<&str> {
    let upto = cues.partition_point(|c| c.start <= at);
    // A line's start isn't far behind: those before the last few have long ended.
    let mut on: Vec<&str> = cues[upto.saturating_sub(8)..upto].iter().filter(|c| at < c.end).map(|c| c.text.as_str()).collect();
    on.drain(..on.len().saturating_sub(2));
    on
}

/// The track to show: in `lang` when the video has it (one written by hand before a
/// recognized one), else its first by hand, else its first.
pub fn pick_track<'a>(tracks: &'a [CaptionTrack], lang: &str) -> Option<&'a CaptionTrack> {
    let in_lang = |auto: bool| tracks.iter().find(|t| t.auto == auto && !lang.is_empty() && t.lang == lang);
    in_lang(false).or_else(|| in_lang(true)).or_else(|| tracks.iter().find(|t| !t.auto)).or_else(|| tracks.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn videos(f: &Feed) -> Vec<&Video> {
        f.items.iter().filter_map(|i| if let Item::Video(v) = i { Some(v) } else { None }).collect()
    }

    #[test]
    fn lengths_in_seconds() {
        assert_eq!(secs("2:29"), Some(149));
        assert_eq!(secs("1:02:03"), Some(3723));
        assert_eq!(secs(" 23:57 "), Some(1437));
        for not in ["LIVE", "", "12", "1:2:3:4", "1:", "a:b", "Upcoming"] {
            assert_eq!(secs(not), None, "{not}");
        }
    }

    #[test]
    fn a_search_result_as_search_has_it() {
        // Shaped as youtube.com's search answers (Dec 2026).
        let page = json!({"twoColumnSearchResultsRenderer": {"primaryContents": {"sectionListRenderer": {"contents": [
            {"itemSectionRenderer": {"contents": [
                {"videoRenderer": {
                    "videoId": "5C_HPTJg5ek",
                    "thumbnail": {"thumbnails": [{"url": "https://i.ytimg.com/vi/5C_HPTJg5ek/hq720.jpg", "width": 360, "height": 202}]},
                    "title": {"runs": [{"text": "Rust in 100 Seconds"}]},
                    "longBylineText": {"runs": [{"text": "Fireship", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCsBjURrPoezykLs9EqgamOA"}}}]},
                    "publishedTimeText": {"simpleText": "5 years ago"},
                    "lengthText": {"simpleText": "2:29"},
                    "viewCountText": {"simpleText": "2,787,594 views"},
                    "shortViewCountText": {"simpleText": "2.7M views"},
                    "channelThumbnailSupportedRenderers": {"channelThumbnailWithLinkRenderer": {"thumbnail": {"thumbnails": [{"url": "https://yt3.ggpht.com/a=s68", "width": 68, "height": 68}]}}},
                    "thumbnailOverlays": [{"thumbnailOverlayTimeStatusRenderer": {"text": {"simpleText": "2:29"}, "style": "DEFAULT"}}],
                    "menu": {"menuRenderer": {"items": [{"videoRenderer": {"videoId": "not-a-result", "title": {"simpleText": "x"}}}]}}
                }},
                {"channelRenderer": {"channelId": "UCsBjURrPoezykLs9EqgamOA", "title": {"simpleText": "Fireship"}, "thumbnail": {"thumbnails": [{"url": "//yt3.ggpht.com/a=s88", "width": 88, "height": 88}]}, "subscriberCountText": {"simpleText": "@Fireship"}, "videoCountText": {"simpleText": "4.1M subscribers"}}},
                {"videoRenderer": {"videoId": "live0000001", "title": {"runs": [{"text": "On air"}]}, "ownerText": {"runs": [{"text": "News"}]}, "viewCountText": {"runs": [{"text": "1,234"}, {"text": " watching"}]}, "badges": [{"metadataBadgeRenderer": {"style": "BADGE_STYLE_TYPE_LIVE_NOW", "label": "LIVE"}}]}},
                // The same video again, in a shelf further down: once is enough.
                {"shelfRenderer": {"content": {"verticalListRenderer": {"items": [{"videoRenderer": {"videoId": "5C_HPTJg5ek", "title": {"runs": [{"text": "Rust in 100 Seconds"}]}}}]}}}}
            ]}},
            {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "NEXT"}}}}
        ]}}}});
        let found = feed(&page, "search");
        assert_eq!(found.more, Some(More { endpoint: "search", token: "NEXT".into() }));
        assert_eq!(found.items.len(), 3);
        let Item::Video(v) = &found.items[0] else { panic!("a video first") };
        assert_eq!((v.id.as_str(), v.title.as_str(), v.duration, v.badge.as_str()), ("5C_HPTJg5ek", "Rust in 100 Seconds", Some(149), "2:29"));
        assert_eq!(v.channel, Some(Link { name: "Fireship".into(), id: Some("UCsBjURrPoezykLs9EqgamOA".into()) }));
        assert_eq!(v.meta, "2.7M views • 5 years ago");
        assert_eq!(v.avatar.as_deref(), Some("https://yt3.ggpht.com/a=s68"));
        assert!(!v.live && !v.short);
        let Item::Channel(c) = &found.items[1] else { panic!("then the channel") };
        assert_eq!((c.name.as_str(), c.meta.as_str(), c.thumbs[0].url.as_str()), ("Fireship", "@Fireship • 4.1M subscribers", "https://yt3.ggpht.com/a=s88"));
        let Item::Video(live) = &found.items[2] else { panic!("then the live one") };
        assert!(live.live);
        assert_eq!((live.duration, live.badge.as_str(), live.meta.as_str()), (None, "LIVE", "1,234 watching"));
        // As a track it's a video by its channel.
        let t = v.track();
        assert!(t.video && !t.music_video);
        assert_eq!((t.id.as_str(), t.artist_line().as_str(), t.duration), ("5C_HPTJg5ek", "Fireship", Some(149)));
    }

    #[test]
    fn a_lockup_is_a_video_or_a_playlist() {
        // Shaped as a watch page's related videos have them: the channel's row, then views and age.
        let related = json!({"lockupViewModel": {
            "contentId": "vE57fPUAQh0",
            "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
            "contentImage": {"thumbnailViewModel": {
                "image": {"sources": [{"url": "https://i.ytimg.com/vi/vE57fPUAQh0/hqdefault.jpg", "width": 168, "height": 94}]},
                "overlays": [{"thumbnailBottomOverlayViewModel": {"badges": [{"thumbnailBadgeViewModel": {"text": "23:57", "badgeStyle": "THUMBNAIL_OVERLAY_BADGE_STYLE_DEFAULT"}}]}}]
            }},
            "metadata": {"lockupMetadataViewModel": {
                "title": {"content": "The Good Dinosaur -  Best Scenes"},
                "image": {"decoratedAvatarViewModel": {
                    "avatar": {"avatarViewModel": {"image": {"sources": [{"url": "https://yt3.ggpht.com/h=s68", "width": 68, "height": 68}]}}},
                    "rendererContext": {"commandContext": {"onTap": {"innertubeCommand": {"browseEndpoint": {"browseId": "UCwCcEK2qFIss0Nwi9QAb1QQ"}}}}}
                }},
                "metadata": {"contentMetadataViewModel": {"metadataRows": [
                    {"metadataParts": [{"text": {"content": "Hinl"}}]},
                    {"metadataParts": [{"text": {"content": "24M"}, "accessibilityLabel": "24 million views", "leadingIcon": {"name": "PLAY_ARROW_OUTLINED"}}, {"text": {"content": "9y ago"}, "accessibilityLabel": "9 years ago"}]}
                ]}},
                "menuButton": {"buttonViewModel": {"onTap": {"lockupViewModel": {"contentId": "in-a-menu", "contentType": "LOCKUP_CONTENT_TYPE_VIDEO", "metadata": {"lockupMetadataViewModel": {"title": {"content": "x"}}}}}}}
            }}
        }});
        // On a channel's own page: no channel row.
        let own = json!({"lockupViewModel": {
            "contentId": "aPqG5OIbiJo",
            "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
            "contentImage": {"thumbnailViewModel": {"image": {"sources": [{"url": "https://i.ytimg.com/vi/aPqG5OIbiJo/hq720.jpg", "width": 360, "height": 202}]}}},
            "metadata": {"lockupMetadataViewModel": {"title": {"content": "A very long naughty list"}, "metadata": {"contentMetadataViewModel": {"metadataRows": [{"metadataParts": [{"text": {"content": "2.4M views"}}, {"text": {"content": "2 days ago"}}]}]}}}}
        }});
        let course = json!({"lockupViewModel": {
            "contentId": "PLzMcBGfZo4-nyLTlSRBvo0zjSnCnqjHYQ",
            "contentType": "LOCKUP_CONTENT_TYPE_COURSE",
            "contentImage": {"collectionThumbnailViewModel": {"primaryThumbnail": {"thumbnailViewModel": {
                "image": {"sources": [{"url": "https://i.ytimg.com/vi/T_KrYLW4jw8/hq720.jpg", "width": 360, "height": 202}]},
                "overlays": [{"thumbnailOverlayBadgeViewModel": {"thumbnailBadges": [{"thumbnailBadgeViewModel": {"text": "9 lessons"}}]}}]
            }}}},
            "metadata": {"lockupMetadataViewModel": {"title": {"content": "Rust Programming Tutorial"}, "metadata": {"contentMetadataViewModel": {"metadataRows": [
                {"metadataParts": [
                    {"text": {"content": "Tech With Tim", "commandRuns": [{"onTap": {"innertubeCommand": {"browseEndpoint": {"browseId": "UC4JX40jDee_tINbkjycV4Sg"}}}}]}},
                    {"text": {"content": "Course"}}
                ]},
                {"isSpacerRow": true},
                {"metadataParts": [{"text": {"content": "Rust Tutorial #1 · 15:09"}}]}
            ]}}}}
        }});
        let mix = json!({"lockupViewModel": {"contentId": "RDvE57fPUAQh0", "contentType": "LOCKUP_CONTENT_TYPE_PLAYLIST", "metadata": {"lockupMetadataViewModel": {"title": {"content": "Mix"}}}}});
        let found = feed(&json!([related, own, course, mix]), "next");
        assert_eq!(found.items.len(), 3, "{:?}", found.items);
        let Item::Video(v) = &found.items[0] else { panic!("a video") };
        assert_eq!((v.title.as_str(), v.duration, v.badge.as_str()), ("The Good Dinosaur -  Best Scenes", Some(1437), "23:57"));
        assert_eq!(v.channel, Some(Link { name: "Hinl".into(), id: Some("UCwCcEK2qFIss0Nwi9QAb1QQ".into()) }));
        assert_eq!((v.meta.as_str(), v.avatar.as_deref()), ("24 million views • 9y ago", Some("https://yt3.ggpht.com/h=s68")));
        let Item::Video(v) = &found.items[1] else { panic!("a video") };
        assert_eq!((v.channel.clone(), v.meta.as_str()), (None, "2.4M views • 2 days ago"));
        let Item::Playlist(p) = &found.items[2] else { panic!("a playlist") };
        assert_eq!((p.title.as_str(), p.meta.as_str()), ("Rust Programming Tutorial", "Course • 9 lessons"));
        assert_eq!(p.channel, Some(Link { name: "Tech With Tim".into(), id: Some("UC4JX40jDee_tINbkjycV4Sg".into()) }));
        assert_eq!(p.thumbs.len(), 1);
    }

    #[test]
    fn shorts_and_playlist_rows() {
        let page = json!({"contents": [
            {"reelShelfRenderer": {"items": [{"shortsLockupViewModel": {
                "accessibilityText": "5 life-changing Linux tips, 1.7 million views - play Short",
                "onTap": {"innertubeCommand": {"reelWatchEndpoint": {"videoId": "fwBIZRq-vzY", "thumbnail": {"thumbnails": [{"url": "https://i.ytimg.com/vi/fwBIZRq-vzY/frame0.jpg", "width": 1080, "height": 1920}]}}}},
                "overlayMetadata": {"primaryText": {"content": "5 life-changing Linux tips"}, "secondaryText": {"content": "1.7M views"}}
            }}]}},
            {"playlistVideoRenderer": {"videoId": "T_KrYLW4jw8", "title": {"runs": [{"text": "Rust Tutorial #1"}]}, "shortBylineText": {"runs": [{"text": "Tech With Tim", "navigationEndpoint": {"browseEndpoint": {"browseId": "UC4JX40jDee_tINbkjycV4Sg"}}}]}, "lengthSeconds": "909", "lengthText": {"simpleText": "15:09"}, "videoInfo": {"runs": [{"text": "679K views"}, {"text": " • "}, {"text": "4 years ago"}]}}},
            {"playlistRenderer": {"playlistId": "PLabc", "title": {"simpleText": "Talks"}, "videoCount": "12", "thumbnails": [{"thumbnails": [{"url": "https://i.ytimg.com/vi/x/hq.jpg", "width": 480, "height": 270}]}], "shortBylineText": {"runs": [{"text": "RustConf"}]}}}
        ]});
        let found = feed(&page, "browse");
        let all = videos(&found);
        assert_eq!(all.len(), 2);
        assert!(all[0].short);
        assert_eq!((all[0].id.as_str(), all[0].title.as_str(), all[0].meta.as_str()), ("fwBIZRq-vzY", "5 life-changing Linux tips", "1.7M views"));
        // As a channel's Shorts have it: a cover of its own, and its views in a row.
        let newer = json!({"shortsLockupViewModel": {
            "onTap": {"innertubeCommand": {"reelWatchEndpoint": {"videoId": "tUjjsqRp3mg", "thumbnail": {"thumbnails": [{"url": "https://i.ytimg.com/vi/tUjjsqRp3mg/frame0.jpg", "width": 1080, "height": 1920}]}}}},
            "thumbnailViewModel": {"thumbnailViewModel": {"image": {"sources": [{"url": "https://i.ytimg.com/vi/tUjjsqRp3mg/oar3.jpg", "width": 405, "height": 720}]}}},
            "overlayMetadata": {"primaryText": {"content": "this is just sad..."}, "secondRow": {"metadataParts": [{"text": {"content": "1.4M views"}}]}}
        }});
        let newer = feed(&newer, "browse");
        assert_eq!((videos(&newer)[0].meta.as_str(), videos(&newer)[0].thumbs[0].url.as_str()), ("1.4M views", "https://i.ytimg.com/vi/tUjjsqRp3mg/oar3.jpg"));
        assert_eq!((all[1].duration, all[1].meta.as_str()), (Some(909), "679K views • 4 years ago"));
        let Item::Playlist(p) = &found.items[2] else { panic!("a playlist") };
        assert_eq!((p.id.as_str(), p.meta.as_str(), p.thumbs.len()), ("PLabc", "12 videos", 1));
        assert_eq!(found.more, None);
    }

    #[test]
    fn a_description_keeps_its_links() {
        // The emoji is two UTF-16 units: what follows it is counted past both.
        let d = json!({
            "content": "😀 More: https://blender.org/b... at 1:05 #bunny",
            "commandRuns": [
                {"startIndex": 9, "length": 24, "onTap": {"innertubeCommand": {"urlEndpoint": {"url": "https://www.youtube.com/redirect?event=video_description&redir_token=abc&q=https%3A%2F%2Fblender.org%2Fbig%3Fa%3D1&v=x"}}}},
                {"startIndex": 37, "length": 4, "onTap": {"innertubeCommand": {"watchEndpoint": {"videoId": "aqz-KE-bpKQ", "startTimeSeconds": 65}}}},
                {"startIndex": 42, "length": 6, "onTap": {"innertubeCommand": {"browseEndpoint": {"browseId": "FEhashtag"}}}}
            ]
        });
        let spans = description(&d);
        let said: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(said, "😀 More: https://blender.org/b... at 1:05 #bunny");
        let links: Vec<(&str, &To)> = spans.iter().filter_map(|s| Some((s.text.as_str(), s.to.as_ref()?))).collect();
        assert_eq!(links, vec![
            ("https://blender.org/b...", &To::Url("https://blender.org/big?a=1".into())),
            ("1:05", &To::Time(65)),
            ("#bunny", &To::Search("#bunny".into())),
        ]);
        // None to speak of: the words alone.
        assert_eq!(description(&json!({"content": "plain"})), vec![Span { text: "plain".into(), to: None }]);
        assert_eq!(description(&json!({})), Vec::new());
        // One that runs past the end is left out, not cut into.
        let odd = json!({"content": "abc", "commandRuns": [{"startIndex": 1, "length": 9, "onTap": {"innertubeCommand": {"urlEndpoint": {"url": "https://x"}}}}]});
        assert_eq!(description(&odd), vec![Span { text: "abc".into(), to: None }]);
    }

    #[test]
    fn a_watch_page() {
        // Shaped as youtube.com's watch page answers (aqz-KE-bpKQ, Dec 2026).
        let v = json!({"contents": {"twoColumnWatchNextResults": {
            "results": {"results": {"contents": [
                {"videoPrimaryInfoRenderer": {
                    "title": {"runs": [{"text": "Big Buck Bunny 60fps 4K"}]},
                    "viewCount": {"videoViewCountRenderer": {"viewCount": {"simpleText": "23,720,822 views"}, "shortViewCount": {"simpleText": "23M views"}}},
                    "dateText": {"simpleText": "Nov 10, 2014"},
                    "videoActions": {"menuRenderer": {"topLevelButtons": [{"segmentedLikeDislikeButtonViewModel": {"likeButtonViewModel": {"likeButtonViewModel": {"toggleButtonViewModel": {"toggleButtonViewModel": {"defaultButtonViewModel": {"buttonViewModel": {"title": "158K"}}}}}}}}]}}
                }},
                {"videoSecondaryInfoRenderer": {
                    "owner": {"videoOwnerRenderer": {
                        "thumbnail": {"thumbnails": [{"url": "https://yt3.ggpht.com/b=s48", "width": 48, "height": 48}, {"url": "https://yt3.ggpht.com/b=s176", "width": 176, "height": 176}]},
                        "title": {"runs": [{"text": "Blender", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCSMOQeBJ2RAnuFungnQOxLg"}}}]},
                        "navigationEndpoint": {"browseEndpoint": {"browseId": "UCSMOQeBJ2RAnuFungnQOxLg"}},
                        "subscriberCountText": {"simpleText": "1.26M subscribers"}
                    }},
                    "attributedDescription": {"content": "UHD High Frame rate version"}
                }},
                {"itemSectionRenderer": {"sectionIdentifier": "comment-item-section", "contents": [{"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "COMMENTS"}}}}]}}
            ]}},
            "secondaryResults": {"secondaryResults": {"results": [
                {"compactVideoRenderer": {"videoId": "ZswTSQRWO3I", "title": {"simpleText": "Sintel"}, "longBylineText": {"runs": [{"text": "Blender"}]}, "lengthText": {"simpleText": "14:48"}}},
                {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "RELATED"}}}}
            ]}},
            "autoplay": {"autoplay": {"sets": [{"autoplayVideo": {"watchEndpoint": {"videoId": "ZswTSQRWO3I"}}}]}}
        }}, "playerOverlays": {"endScreen": [{"videoRenderer": {"videoId": "end-screen0", "title": {"simpleText": "x"}}}]}});
        let w = watch_page(&v, "aqz-KE-bpKQ");
        assert_eq!((w.title.as_str(), w.views.as_str(), w.date.as_str(), w.likes.as_str()), ("Big Buck Bunny 60fps 4K", "23,720,822 views", "Nov 10, 2014", "158K"));
        assert_eq!(w.channel, Some(Link { name: "Blender".into(), id: Some("UCSMOQeBJ2RAnuFungnQOxLg".into()) }));
        assert_eq!((w.subscribers.as_str(), w.avatar.as_deref(), w.subscribed), ("1.26M subscribers", Some("https://yt3.ggpht.com/b=s176"), None));
        assert_eq!(w.description, vec![Span { text: "UHD High Frame rate version".into(), to: None }]);
        // Related only: not the comments' token, nor the end screen's videos.
        assert_eq!(videos(&w.related).iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["ZswTSQRWO3I"]);
        assert_eq!(w.related.more, Some(More { endpoint: "next", token: "RELATED".into() }));
        assert_eq!(w.autoplay.as_deref(), Some("ZswTSQRWO3I"));
        assert!(!w.live);
        // A like count that's hidden reads "Like".
        let mut hidden = v.clone();
        *hidden.pointer_mut("/contents/twoColumnWatchNextResults/results/results/contents/0/videoPrimaryInfoRenderer/videoActions/menuRenderer/topLevelButtons/0/segmentedLikeDislikeButtonViewModel/likeButtonViewModel/likeButtonViewModel/toggleButtonViewModel/toggleButtonViewModel/defaultButtonViewModel/buttonViewModel/title").unwrap() = json!("Like");
        assert_eq!(watch_page(&hidden, "aqz-KE-bpKQ").likes, "");
        // One that's on air says so where its views stand: "5,684 watching now".
        let mut on_air = v.clone();
        on_air.pointer_mut("/contents/twoColumnWatchNextResults/results/results/contents/0/videoPrimaryInfoRenderer/viewCount/videoViewCountRenderer").unwrap()["isLive"] = json!(true);
        assert!(watch_page(&on_air, "aqz-KE-bpKQ").live);
    }

    #[test]
    fn a_channel_and_a_playlist_page() {
        let v = json!({
            "metadata": {"channelMetadataRenderer": {"title": "Fireship", "description": "High-intensity code tutorials", "externalId": "UCsBjURrPoezykLs9EqgamOA", "avatar": {"thumbnails": [{"url": "https://yt3.ggpht.com/f=s900", "width": 900, "height": 900}]}}},
            "header": {"pageHeaderRenderer": {"content": {"pageHeaderViewModel": {
                "banner": {"imageBannerViewModel": {"image": {"sources": [{"url": "https://yt3.ggpht.com/banner=w1060", "width": 1060, "height": 175}]}}},
                "metadata": {"contentMetadataViewModel": {"metadataRows": [{"metadataParts": [{"text": {"content": "@Fireship"}}]}, {"metadataParts": [{"text": {"content": "4.1M subscribers"}}, {"text": {"content": "800 videos"}}]}]}}
            }}}},
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"richGridRenderer": {"contents": [
                {"richItemRenderer": {"content": {"videoRenderer": {"videoId": "aPqG5OIbiJo", "title": {"runs": [{"text": "Newest"}]}, "lengthText": {"simpleText": "5:00"}}}}},
                {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "MORE"}}}}
            ]}}}}]}}
        });
        let c = channel_page(&v, "UCsBjURrPoezykLs9EqgamOA");
        assert_eq!((c.name.as_str(), c.meta.as_str()), ("Fireship", "@Fireship • 4.1M subscribers • 800 videos"));
        assert_eq!((c.avatar.len(), c.banner.len(), c.videos.items.len(), c.subscribed), (1, 1, 1, None));
        assert_eq!(c.videos.more, Some(More { endpoint: "browse", token: "MORE".into() }));

        let v = json!({
            "metadata": {"playlistMetadataRenderer": {"title": "Rust Programming Tutorial", "description": "Learn Rust"}},
            "header": {"playlistHeaderRenderer": {"numVideosText": {"runs": [{"text": "9"}, {"text": " videos"}]}, "viewCountText": {"simpleText": "1,234 views"}, "ownerText": {"runs": [{"text": "Tech With Tim", "navigationEndpoint": {"browseEndpoint": {"browseId": "UC4JX40jDee_tINbkjycV4Sg"}}}]}}},
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [{"itemSectionRenderer": {"contents": [{"playlistVideoListRenderer": {"contents": [
                {"playlistVideoRenderer": {"videoId": "T_KrYLW4jw8", "title": {"runs": [{"text": "Rust Tutorial #1"}]}, "lengthSeconds": "909"}}
            ]}}]}}]}}}}]}}
        });
        let p = playlist_page(&v, "PLzMcBGfZo4-nyLTlSRBvo0zjSnCnqjHYQ");
        assert_eq!((p.title.as_str(), p.meta.as_str(), p.description.as_str()), ("Rust Programming Tutorial", "9 videos • 1,234 views", "Learn Rust"));
        assert_eq!(p.channel, Some(Link { name: "Tech With Tim".into(), id: Some("UC4JX40jDee_tINbkjycV4Sg".into()) }));
        assert_eq!(videos(&p.videos).len(), 1);
    }

    #[test]
    fn a_searchs_filters_as_youtube_words_them() {
        // Each as youtube.com's own filter menu links to it (Dec 2026).
        let only = |kind| Filter { kind, ..Default::default() }.params();
        assert_eq!(Filter::default().params(), None);
        assert_eq!(only(Kind::Videos).as_deref(), Some("EgIQAQ=="));
        assert_eq!(only(Kind::Shorts).as_deref(), Some("EgIQCQ=="));
        assert_eq!(only(Kind::Channels).as_deref(), Some("EgIQAg=="));
        assert_eq!(only(Kind::Playlists).as_deref(), Some("EgIQAw=="));
        assert_eq!(only(Kind::Live).as_deref(), Some("EgJAAQ=="));
        assert_eq!(LENGTHS.map(|length| Filter { length, ..Default::default() }.params().unwrap()), ["EgIYBA==", "EgIYBQ==", "EgIYAg=="]);
        assert_eq!(DATES.map(|date| Filter { date, ..Default::default() }.params().unwrap()), ["EgIIAg==", "EgIIAw==", "EgIIBA==", "EgIIBQ=="]);
        assert_eq!(Filter { popular: true, ..Default::default() }.params().as_deref(), Some("CAM="));
    }

    #[test]
    fn chapters_and_a_video_made_together() {
        let bar = |key: &str, title: &str| json!({"key": key, "value": {"chapters": [
            {"chapterRenderer": {"title": {"simpleText": title}, "timeRangeStartMillis": 0}},
            {"chapterRenderer": {"title": {"simpleText": "Rust Overview"}, "timeRangeStartMillis": 117000}}
        ]}});
        let page = |bars: Value| json!({"playerOverlays": {"playerOverlayRenderer": {"decoratedPlayerBarRenderer": {"decoratedPlayerBarRenderer": {"playerBar": {"multiMarkersPlayerBarRenderer": {"markersMap": bars}}}}}}});
        // The maker's own before YouTube's.
        let both = chapters(&page(json!([bar("AUTO_CHAPTERS", "Made out"), bar("DESCRIPTION_CHAPTERS", "Series Overview")])));
        assert_eq!(both, [Chapter { title: "Series Overview".into(), start: 0 }, Chapter { title: "Rust Overview".into(), start: 117 }]);
        assert_eq!(chapters(&page(json!([bar("AUTO_CHAPTERS", "Made out")])))[0].title, "Made out");
        assert_eq!(chapters(&page(json!([{"key": "HEATSEEKER", "value": {}}]))), []);
        assert_eq!(chapters(&json!({})), []);

        let together = json!({"lockupViewModel": {"contentId": "KRhofr57Na8", "contentType": "LOCKUP_CONTENT_TYPE_VIDEO", "metadata": {"lockupMetadataViewModel": {
            "title": {"content": "Can You Safely Drink Your Own Pee?"},
            "image": {"avatarStackViewModel": {"avatars": [{"avatarViewModel": {"image": {"sources": [{"url": "https://yt3.ggpht.com/m=s68"}]}}}]}},
            "metadata": {"contentMetadataViewModel": {"metadataRows": [{"metadataParts": [{"text": {"content": "Mark Rober and MrBeast"}}]}, {"metadataParts": [{"text": {"content": "17M views"}}]}]}}
        }}}});
        assert_eq!(videos(&feed(&together, "browse"))[0].avatar.as_deref(), Some("https://yt3.ggpht.com/m=s68"));
    }

    #[test]
    fn links_out_of_youtubes_redirect() {
        assert_eq!(redirect_target("https://www.youtube.com/redirect?event=video_description&q=https%3A%2F%2Fexample.com%2Fa%20b&v=1"), "https://example.com/a b");
        assert_eq!(redirect_target("https://example.com/x"), "https://example.com/x");
        assert_eq!(redirect_target("/hashtag/rust"), "https://www.youtube.com/hashtag/rust");
        assert_eq!(percent_decode("caf%C3%A9+au%2"), "café au%2");
    }

    #[test]
    fn subtitles_as_the_player_lists_and_youtube_sends_them() {
        let player = json!({"captions": {"playerCaptionsTracklistRenderer": {"captionTracks": [
            {"baseUrl": "https://www.youtube.com/api/timedtext?v=x&lang=en&kind=asr", "languageCode": "en", "kind": "asr", "name": {"simpleText": "English (auto-generated)"}},
            {"baseUrl": "https://www.youtube.com/api/timedtext?v=x&lang=vi", "languageCode": "vi", "name": {"runs": [{"text": "Vietnamese"}]}},
            {"languageCode": "fr"}
        ]}}});
        let tracks = tracks_in(&player);
        assert_eq!(tracks.iter().map(|t| (t.lang.as_str(), t.auto, t.name.as_str())).collect::<Vec<_>>(), [("en", true, "English (auto-generated)"), ("vi", false, "Vietnamese")]);
        assert_eq!(tracks_in(&json!({})), Vec::new());
        // The language asked for, by hand before recognized; else one by hand; else any.
        assert_eq!(pick_track(&tracks, "en").map(|t| t.lang.as_str()), Some("en"));
        assert_eq!(pick_track(&tracks, "vi").map(|t| t.lang.as_str()), Some("vi"));
        assert_eq!(pick_track(&tracks, "ja").map(|t| t.lang.as_str()), Some("vi"));
        assert_eq!(pick_track(&tracks, "").map(|t| t.lang.as_str()), Some("vi"));
        assert_eq!(pick_track(&tracks[..1], "ja").map(|t| t.lang.as_str()), Some("en"));
        assert_eq!(pick_track(&[], "en"), None);

        // Recognized speech, as YouTube sends it: a window, then lines that overlap, a
        // line break between them.
        let rolling = json!({"events": [
            {"tStartMs": 0, "dDurationMs": 150239, "id": 1, "wpWinPosId": 1},
            {"tStartMs": 160, "dDurationMs": 4000, "wWinId": 1, "segs": [{"utf8": "rust"}, {"utf8": " a", "tOffsetMs": 680}, {"utf8": " memory", "tOffsetMs": 840}]},
            {"tStartMs": 2669, "dDurationMs": 1491, "wWinId": 1, "aAppend": 1, "segs": [{"utf8": "\n"}]},
            {"tStartMs": 2679, "dDurationMs": 3600, "wWinId": 1, "segs": [{"utf8": "language that delivers"}]},
            {"tStartMs": 4160, "dDurationMs": 3679, "wWinId": 1, "segs": [{"utf8": "simplicity"}]}
        ]});
        let cues = cues_in(&rolling);
        assert_eq!(cues.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["rust a memory", "language that delivers", "simplicity"]);
        assert_eq!((cues[0].start, cues[0].end), (0.16, 4.16));
        assert_eq!(lines_at(&cues, 0.0), Vec::<&str>::new());
        assert_eq!(lines_at(&cues, 1.0), ["rust a memory"]);
        assert_eq!(lines_at(&cues, 3.0), ["rust a memory", "language that delivers"]);
        // The first has gone as the third comes in: two lines, never three.
        assert_eq!(lines_at(&cues, 4.2), ["language that delivers", "simplicity"]);
        assert_eq!(lines_at(&cues, 7.0), ["simplicity"]);
        assert_eq!(lines_at(&cues, 60.0), Vec::<&str>::new());
        assert_eq!(cues_in(&json!({"events": [{"tStartMs": 5}]})), Vec::new());
    }

    #[test]
    fn a_tracks_language_is_put_in_the_apps() {
        let vi = |code: &str| match code {
            "en" => "Tiếng Anh (Hoa Kỳ)",
            "zh-CN" => "Tiếng Trung (Giản thể)",
            _ => panic!("{code}"),
        }
        .to_owned();
        assert_eq!(translated("English (US) original", "en-US", vi), "Tiếng Anh (Hoa Kỳ) original");
        assert_eq!(translated("English (auto-generated)", "en", vi), "Tiếng Anh (auto-generated)");
        assert_eq!(translated("English - Director", "en", vi), "Tiếng Anh - Director");
        assert_eq!(translated("Chinese (Taiwan)", "zh-TW", vi), "Tiếng Trung (Taiwan)");
        for local in ["영어(미국)", "英语（美国）"] {
            assert_eq!(translated("English", "en", |_| local.to_owned()), local.chars().take(2).collect::<String>());
        }
        // What isn't known, or isn't named for its language, stays.
        assert_eq!(translated("Klingon", "tlh", vi), "Klingon");
        assert_eq!(translated("Songs", "en", vi), "Songs");
    }

    #[test]
    fn audio_tracks_and_heights_as_the_player_lists_them() {
        let sound = |itag: u64, id: &str, name: &str, own: bool| json!({"itag": itag, "mimeType": "audio/mp4", "audioTrack": {"id": id, "displayName": name, "audioIsDefault": own}});
        let picture = |label: &str, fps: u64, h: u64, codec: &str| json!({"mimeType": format!("video/mp4; codecs=\"{codec}\""), "qualityLabel": label, "fps": fps, "width": h * 16 / 9, "height": h});
        let resp = json!({"streamingData": {"adaptiveFormats": [
            sound(140, "vi.3", "Vietnamese", false),
            sound(140, "en.4", "English original", true),
            sound(251, "en.4", "English original", true),
            sound(140, "ar.3", "Arabic", false),
            picture("2160p60", 60, 2160, "av01.0.13M.08"),
            picture("1440p60", 60, 1440, "vp9"),
            picture("720p60", 60, 720, "avc1.4d4020"),
            picture("1080p60", 60, 1080, "avc1.64002a"),
            picture("1080p60", 60, 1080, "av01.0.09M.08"),
            picture("480p", 30, 480, "avc1.4d401f")
        ]}});
        assert_eq!(audio_in(&resp).iter().map(|a| (a.id.as_str(), a.own)).collect::<Vec<_>>(), [("en.4", true), ("ar.3", false), ("vi.3", false)]);
        let heights = |taller: fn(&Value) -> bool| qualities_in(&resp, taller).iter().map(|q| (q.p, q.fps)).collect::<Vec<_>>();
        assert_eq!(heights(|_| false), [(1080, 60), (720, 60), (480, 30)]);
        assert_eq!(heights(|f| f["height"] == 1440)[..2], [(1440, 60), (1080, 60)]);
        // With one track there's nothing to pick.
        assert_eq!(audio_in(&json!({"streamingData": {"adaptiveFormats": [{"itag": 140}]}})), Vec::new());
        assert_eq!(qualities_in(&json!({}), |_| true), Vec::new());
    }

    /// What youtube.com answers today, read as above: `cargo test -- --ignored tube::tests::live --nocapture`.
    /// Signed out, in a data folder of its own.
    #[tokio::test]
    #[ignore]
    async fn live() {
        let dir = std::env::temp_dir().join(format!("yt-rs-tube-live-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::proxy::init(&dir);
        let api = Api::new(&dir);
        let show = |name: &str, f: &Feed| {
            let (mut v, mut c, mut p, mut s) = (0, 0, 0, 0);
            for i in &f.items {
                match i {
                    Item::Video(x) if x.short => s += 1,
                    Item::Video(_) => v += 1,
                    Item::Channel(_) => c += 1,
                    Item::Playlist(_) => p += 1,
                }
            }
            println!("{name}: {v} videos, {s} shorts, {c} channels, {p} playlists, more: {}", f.more.is_some());
            for i in f.items.iter().take(4) {
                match i {
                    Item::Video(x) => println!("  video {} | {} | {:?} | {} | {} | {:?}s | thumbs {} | avatar {}", x.id, x.title, x.channel.as_ref().map(|c| (&c.name, c.id.is_some())), x.meta, x.badge, x.duration, x.thumbs.len(), x.avatar.is_some()),
                    Item::Channel(x) => println!("  channel {} | {} | {} | thumbs {}", x.id, x.name, x.meta, x.thumbs.len()),
                    Item::Playlist(x) => println!("  playlist {} | {} | {:?} | {} | thumbs {}", x.id, x.title, x.channel.as_ref().map(|c| &c.name), x.meta, x.thumbs.len()),
                }
            }
        };
        let found = search(&api, "rust programming tutorial", Filter::default(), false).await.unwrap();
        show("search", &found);
        assert!(videos(&found).len() >= 5);
        let next = more(&api, found.more.as_ref().expect("a second page"), false).await.unwrap();
        show("search, page 2", &next);
        assert!(!videos(&next).is_empty());
        let w = watch(&api, "aqz-KE-bpKQ", false).await.unwrap();
        println!("watch: {} | {:?} | {} | {} | {} | likes {} | autoplay {:?} | {} spans", w.title, w.channel, w.subscribers, w.views, w.date, w.likes, w.autoplay, w.description.len());
        assert!(w.replayed.likes.is_some_and(|n| n > 100_000) && w.replayed.heatmap.is_some());
        for s in w.description.iter().filter(|s| s.to.is_some()).take(3) {
            println!("  link {:?} -> {:?}", s.text, s.to);
        }
        show("related", &w.related);
        assert!(!w.title.is_empty() && w.channel.is_some() && !videos(&w.related).is_empty());
        let related = more(&api, w.related.more.as_ref().expect("more related"), false).await.unwrap();
        show("related, page 2", &related);
        for kind in [Kind::Videos, Kind::Shorts, Kind::Channels, Kind::Playlists, Kind::Live] {
            let only = search(&api, "rust programming", Filter { kind, ..Default::default() }, false).await.unwrap();
            show(&format!("search, {kind:?}"), &only);
            assert!(!only.items.is_empty(), "{kind:?}");
        }
        let long = search(&api, "rust programming", Filter { kind: Kind::Videos, length: LENGTHS[2], date: DATES[3], popular: true }, false).await.unwrap();
        assert!(!videos(&long).is_empty() && videos(&long).iter().all(|v| v.duration.is_none_or(|d| d >= 1200)), "{:?}", videos(&long));
        let parts = watch(&api, "T_KrYLW4jw8", false).await.unwrap().chapters;
        println!("chapters: {parts:?}");
        assert!(parts.len() > 2);
        let visitor = api.visitor_data(false).await.unwrap();
        let has = async |id: &str| choices(&crate::innertube::player_response(&crate::proxy::http(), id, &visitor).await.unwrap());
        let dubbed = has("0e3GPea1Tyg").await;
        println!("dubbed: {:?} | {:?} | {} subtitles", dubbed.audio.iter().take(5).collect::<Vec<_>>(), dubbed.qualities, dubbed.captions.len());
        assert!(dubbed.audio.len() > 2 && dubbed.audio[0].own && !dubbed.captions.is_empty());
        let one = has("aqz-KE-bpKQ").await;
        println!("one track: {:?} | {:?}", one.audio, one.qualities);
        assert!(one.audio.is_empty() && one.qualities.first().is_some_and(|q| (q.p, q.fps) == (if crate::video::plays_vp9() { 2160 } else { 1080 }, 60)));
        for tab in Tab::ALL {
            let c = channel(&api, "UCsBjURrPoezykLs9EqgamOA", tab, false).await.unwrap();
            show(&format!("channel, {tab:?} of {:?}", c.tabs), &c.videos);
            assert!(c.tabs == Tab::ALL && !c.videos.items.is_empty(), "{tab:?}");
        }
        let c = channel(&api, "UCsBjURrPoezykLs9EqgamOA", Tab::Videos, false).await.unwrap();
        println!("channel: {} | {} | avatar {} | banner {} | {} chars", c.name, c.meta, c.avatar.len(), c.banner.len(), c.description.len());
        show("channel videos", &c.videos);
        assert!(!c.name.is_empty() && videos(&c.videos).len() >= 5);
        let p = playlist(&api, "PLzMcBGfZo4-nyLTlSRBvo0zjSnCnqjHYQ", false).await.unwrap();
        println!("playlist: {} | {:?} | {}", p.title, p.channel, p.meta);
        show("playlist videos", &p.videos);
        assert!(!p.title.is_empty() && !videos(&p.videos).is_empty());
        let home = home(&api, false).await.unwrap();
        show("home, signed out", &home);
        assert!(!videos(&home).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

