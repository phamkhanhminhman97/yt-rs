//! Songs remembered with a sound of their own: the speed and the transpose they were saved
//! with, put in when one plays and taken out again after it.
//!
//! What the sliders show is always what's heard. While a remembered song plays that's its
//! own sound, and changing it changes the song's; the usual sound waits aside meanwhile
//! (and is what the settings save), and comes back with the next song that has none.

use std::path::{Path, PathBuf};

use crate::audio::tempo::{MAX_SEMITONES, MAX_SPEED, MIN_SPEED, Speed, lowest_semitones};
use crate::model::Track;

use super::App;
use super::undo::Undo;

/// How many songs are remembered; the one saved longest ago goes first.
const KEPT: usize = 2000;

/// What the speed button's card sets.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tempo {
    pub speed: f32,
    pub keep_pitch: bool,
    pub transpose: i32,
}

impl Default for Tempo {
    fn default() -> Self {
        Self { speed: 1.0, keep_pitch: true, transpose: 0 }
    }
}

impl Tempo {
    /// What's heard of it: nothing when it isn't `in_use` (switched off). It's kept all the same. Fast with the pitch kept, the transpose
    /// can only go so low.
    pub fn heard(self, in_use: bool) -> Self {
        if in_use {
            Self { transpose: self.transpose.max(lowest_semitones(self.speed, self.keep_pitch)), ..self }
        } else {
            Self { speed: 1.0, transpose: 0, ..self }
        }
    }

    /// Puts its speed and pitch in for the song that plays at `speed`.
    pub fn put_in(&self, speed: &Speed) {
        speed.set(self.speed);
        speed.set_keep_pitch(self.keep_pitch);
        speed.set_pitch(self.transpose);
    }
}

/// A remembered song.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Saved {
    id: String,
    /// For the list in Settings.
    pub title: String,
    pub artist: String,
    pub tempo: Tempo,
}

impl Saved {
    /// As read from the file, which may have been edited: within what the sliders allow.
    fn within_limits(mut self) -> Self {
        let t = &mut self.tempo;
        t.speed = if t.speed.is_finite() { t.speed.clamp(MIN_SPEED, MAX_SPEED) } else { 1.0 };
        t.transpose = t.transpose.clamp(-MAX_SEMITONES, MAX_SEMITONES);
        self
    }
}

/// The remembered songs, the one saved longest ago first, and the file they're kept in.
#[derive(Default)]
struct Store {
    file: PathBuf,
    songs: Vec<Saved>,
    changed: bool,
    /// The file is there but couldn't be read (another program had it open, say): it's read
    /// before it's written, so the songs in it aren't lost.
    unread: bool,
}

impl Store {
    fn load(data_dir: &Path) -> Self {
        let mut store = Self { file: data_dir.join("song_sounds.json"), unread: true, ..Self::default() };
        if let Err(e) = store.read() {
            log::warn!("remembered songs not read: {e}");
        }
        store
    }

    /// The file's songs go before those remembered since.
    fn read(&mut self) -> std::io::Result<()> {
        let songs = match std::fs::read(&self.file) {
            Ok(bytes) => match serde_json::from_slice::<Vec<serde_json::Value>>(&bytes) {
                Ok(songs) => songs,
                Err(e) => {
                    // Kept aside: the next save would overwrite it.
                    log::warn!("remembered songs unreadable, starting with none: {e}");
                    std::fs::rename(&self.file, self.file.with_extension("json.bad"))?;
                    Vec::new()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        self.unread = false;
        // One that doesn't read costs only itself.
        let songs = songs.into_iter().filter_map(|s| serde_json::from_value::<Saved>(s).ok()).map(Saved::within_limits);
        let since = std::mem::take(&mut self.songs);
        self.songs = songs.filter(|s| since.iter().all(|n| n.id != s.id)).collect();
        self.songs.extend(since);
        self.keep_to_limit();
        Ok(())
    }

    /// The ones saved longest ago go.
    fn keep_to_limit(&mut self) {
        let over = self.songs.len().saturating_sub(KEPT);
        self.songs.drain(..over);
    }

    /// Writes the file if anything changed since; none is left once no song is remembered.
    fn save(&mut self) {
        if !self.changed {
            return;
        }
        if self.unread
            && let Err(e) = self.read()
        {
            log::warn!("remembered songs not saved, as the file can't be read: {e}");
            return;
        }
        let written = if self.songs.is_empty() {
            std::fs::remove_file(&self.file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        } else {
            serde_json::to_vec(&self.songs).map_err(std::io::Error::from).and_then(|json| crate::cache::write_atomic(&self.file, &json))
        };
        match written {
            Ok(()) => self.changed = false,
            // Tried again with the next save.
            Err(e) => log::warn!("remembered songs not saved: {e}"),
        }
    }

    /// The first of `ids` that's remembered.
    fn find(&self, ids: &[&str]) -> Option<&Saved> {
        ids.iter().find_map(|id| self.songs.iter().find(|s| s.id == *id))
    }

    fn add(&mut self, song: Saved) {
        self.songs.retain(|s| s.id != song.id);
        self.songs.push(song);
        self.keep_to_limit();
        self.changed = true;
    }

    /// Forgets song `id`: what it was, and its place, to put back.
    fn remove(&mut self, id: &str) -> Option<(usize, Saved)> {
        let at = self.songs.iter().position(|s| s.id == id)?;
        self.changed = true;
        Some((at, self.songs.remove(at)))
    }

    /// Songs forgotten come back where they were, but for one remembered anew since.
    fn put_back(&mut self, songs: Vec<(usize, Saved)>) {
        for (at, song) in songs {
            if self.songs.iter().all(|s| s.id != song.id) {
                self.songs.insert(at.min(self.songs.len()), song);
                self.changed = true;
            }
        }
        self.keep_to_limit();
    }
}

/// The remembered songs, and which one's sound is in now.
pub struct SongSound {
    store: Store,
    /// The song playing, as listed.
    song: Option<String>,
    /// The sound the song playing came in to.
    came_in: Tempo,
    /// The remembered song whose sound is in, and the usual sound, waiting aside.
    own: Option<(String, Tempo)>,
    /// The usual sound, in or waiting aside, is podcast episodes' (#1143): they have a usual
    /// speed of their own.
    episodes: bool,
    /// The usual speed of the other kind: songs' while it's episodes', episodes' otherwise.
    away_speed: f32,
}

impl Default for SongSound {
    fn default() -> Self {
        Self { store: Store::default(), song: None, came_in: Tempo::default(), own: None, episodes: false, away_speed: 1.0 }
    }
}

impl SongSound {
    pub fn load(data_dir: &Path, podcast_speed: f32) -> Self {
        Self { store: Store::load(data_dir), away_speed: podcast_speed, ..Self::default() }
    }

    /// The song playing has a sound of its own.
    pub fn is_own(&self) -> bool {
        self.own.is_some()
    }

    /// The usual sound, with `live` the one in now: what the settings save.
    pub fn usual(&self, live: Tempo) -> Tempo {
        self.own.as_ref().map_or(live, |(_, usual)| *usual)
    }

    /// The remembered songs, the last one saved first.
    pub fn songs(&self) -> impl ExactSizeIterator<Item = &Saved> {
        self.store.songs.iter().rev()
    }

    pub fn save(&mut self) {
        self.store.save();
    }

    /// Every frame: `live` is the sound in now, `ids` the song playing, as listed and as the
    /// version standing in for it, and `episode` whether it's a podcast episode. Notes a change
    /// to a remembered song's sound, and swaps sounds when the song changed (or was remembered
    /// or forgotten), or from a song to an episode or back: the one to put in, if any.
    fn sync(&mut self, ids: &[&str], episode: bool, live: Tempo) -> Option<Tempo> {
        // First, as the last change may have come just before the song did.
        self.note(live);
        let mut now = live;
        let next = self.store.find(ids);
        if self.own.as_ref().map(|(id, _)| id) != next.map(|s| &s.id) || episode != self.episodes {
            let next = next.cloned();
            if let Some((_, usual)) = self.own.take() {
                now = usual;
            }
            if episode != self.episodes {
                std::mem::swap(&mut now.speed, &mut self.away_speed);
                self.episodes = episode;
                // The same id can change kind (listed without its show, then with it), which
                // `come_in` doesn't see: `remember` would bring back the other kind's speed.
                self.came_in.speed = now.speed;
            }
            // The song's usual sound, not the one put in for it.
            self.come_in(ids, now);
            if let Some(song) = next {
                let usual = now;
                now = song.tempo;
                self.own = Some((song.id, usual));
            }
        } else {
            self.come_in(ids, self.usual(live));
        }
        (now != live).then_some(now)
    }

    /// The sound a new song came in to.
    fn come_in(&mut self, ids: &[&str], usual: Tempo) {
        let song = ids.first().copied();
        if self.song.as_deref() != song {
            self.song = song.map(str::to_owned);
            self.came_in = usual;
        }
    }

    /// The remembered song playing keeps what's changed while it plays.
    fn note(&mut self, live: Tempo) {
        let Some((id, _)) = &self.own else { return };
        let Some(song) = self.store.songs.iter_mut().find(|s| s.id == *id) else { return };
        if song.tempo != live {
            song.tempo = live;
            self.store.changed = true;
        }
    }

    /// Remembers the song playing with the sound in now. What it was changed to while this
    /// song played was for this song: the next ones go on as before it.
    fn remember(&mut self, song: Saved) {
        self.own = Some((song.id.clone(), self.came_in));
        self.store.add(song);
    }

    /// The sound another song (its `ids` and kind, as for `sync`) will play with.
    fn sound_for(&self, ids: &[&str], episode: bool, live: Tempo) -> Tempo {
        let mut usual = self.usual(live);
        if episode != self.episodes {
            usual.speed = self.away_speed;
        }
        self.store.find(ids).map_or(usual, |s| s.tempo)
    }

    /// Settings › Podcast speed.
    fn podcast_speed(&self, live: Tempo) -> f32 {
        if self.episodes { self.usual(live).speed } else { self.away_speed }
    }

    /// Sets it where it's kept: true when it's the speed heard now too, for the caller to set.
    fn set_podcast_speed(&mut self, speed: f32) -> bool {
        if !self.episodes {
            self.away_speed = speed;
            return false;
        }
        // For every episode, not just this one: remembering this one brings the usual back.
        self.came_in.speed = speed;
        let Some((_, usual)) = &mut self.own else { return true };
        usual.speed = speed;
        false
    }

    /// The songs' usual speed, while it waits aside for an episode at the podcast speed.
    pub(super) fn songs_speed_aside(&mut self) -> Option<&mut f32> {
        (self.episodes && self.own.is_none()).then_some(&mut self.away_speed)
    }
}

impl App {
    /// The sound the listener has set, as it's shown.
    pub(super) fn sound(&self) -> Tempo {
        Tempo { speed: self.speed, keep_pitch: self.keep_pitch, transpose: self.transpose }
    }

    /// The sound of songs without one of their own.
    pub(super) fn usual_sound(&self) -> Tempo {
        self.song_sound.usual(self.sound())
    }

    /// Every frame, before the sound goes to the engine: the song playing's own sound goes
    /// in, or the usual one comes back.
    pub(super) fn sync_song_sound(&mut self) {
        let live = self.sound();
        // Out of the way of the ids, which borrow from the rest.
        let mut songs = std::mem::take(&mut self.song_sound);
        let episode = self.heard_song().is_some_and(crate::ytm::is_episode);
        let sound = match (self.current_id(), self.playing_as()) {
            (Some(id), Some(stand_in)) => songs.sync(&[id, &stand_in.id], episode, live),
            (Some(id), None) => songs.sync(&[id], episode, live),
            (None, _) => songs.sync(&[], episode, live),
        };
        self.song_sound = songs;
        let Some(tempo) = sound else { return };
        (self.speed, self.keep_pitch, self.transpose) = (tempo.speed, tempo.keep_pitch, tempo.transpose);
    }

    /// Speed and pitch are switched on.
    pub(super) fn tempo_in_use(&self) -> bool {
        self.tempo_on
    }

    /// What the staged `song` will be heard at.
    pub(super) fn staged_tempo(&self, song: &Track, stand_in: Option<&Track>) -> Tempo {
        let episode = crate::ytm::is_episode(stand_in.filter(|t| !t.has_video()).unwrap_or(song));
        let ids = [song.id.as_str(), stand_in.map_or(song.id.as_str(), |t| t.id.as_str())];
        self.song_sound.sound_for(&ids, episode, self.sound()).heard(self.tempo_in_use())
    }

    /// The speed podcast episodes play at, unless one has its own (#1143).
    pub(super) fn podcast_speed(&self) -> f32 {
        self.song_sound.podcast_speed(self.sound())
    }

    pub(super) fn set_podcast_speed(&mut self, speed: f32) {
        if self.song_sound.set_podcast_speed(speed) {
            self.speed = speed;
        }
    }

    /// "Remember for this song" switched on or off, for the song playing.
    pub(super) fn set_song_remembered(&mut self, on: bool) {
        if !on {
            // Both, if a video and the song it plays as were each remembered: with one left,
            // the switch would stay on.
            let playing = [self.current_id(), self.playing_as().map(|s| s.id.as_str())];
            let ids: Vec<_> = self.song_sound.store.songs.iter().filter(|s| playing.contains(&Some(s.id.as_str()))).map(|s| s.id.clone()).collect();
            self.forget_songs(&ids);
            return;
        }
        let Some(track) = self.current() else { return };
        let song = Saved { id: track.id.clone(), title: track.title.clone(), artist: track.artist_line(), tempo: self.sound() };
        self.song_sound.remember(song);
    }

    /// Forgets songs `ids`, in the order they're kept, with an Undo. One playing goes back to the usual sound.
    fn forget_songs(&mut self, ids: &[String]) {
        // From the last, so each one's place is right once those before it are back.
        let mut gone: Vec<_> = ids.iter().rev().filter_map(|id| self.song_sound.store.remove(id)).collect();
        gone.reverse();
        if !gone.is_empty() {
            let count = gone.len();
            self.toast_undo(crate::tr!("status-song-sound-forgotten", count = count), Undo::SongSound(gone));
        }
    }

    pub(super) fn forget_song(&mut self, song: &Saved) {
        self.forget_songs(std::slice::from_ref(&song.id));
    }

    pub(super) fn forget_all_songs(&mut self) {
        let ids: Vec<_> = self.song_sound.store.songs.iter().map(|s| s.id.clone()).collect();
        self.forget_songs(&ids);
    }

    pub(super) fn songs_put_back(&mut self, songs: Vec<(usize, Saved)>) {
        self.song_sound.store.put_back(songs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_speed(speed: f32) -> Tempo {
        Tempo { speed, ..Tempo::default() }
    }

    fn saved(id: &str, tempo: Tempo) -> Saved {
        Saved { id: id.to_owned(), title: format!("Song {id}"), artist: "Someone".to_owned(), tempo }
    }

    /// A player with songs, as `App` drives it: the sound in, and the song playing.
    #[derive(Default)]
    struct Player {
        songs: SongSound,
        live: Tempo,
        playing: Vec<&'static str>,
        episode: bool,
    }

    impl Player {
        fn play(&mut self, ids: &[&'static str]) {
            (self.playing, self.episode) = (ids.to_vec(), false);
            self.frame();
        }

        fn play_episode(&mut self, ids: &[&'static str]) {
            (self.playing, self.episode) = (ids.to_vec(), true);
            self.frame();
        }

        fn frame(&mut self) {
            if let Some(s) = self.songs.sync(&self.playing, self.episode, self.live) {
                self.live = s;
            }
        }

        fn remember(&mut self) {
            self.songs.remember(saved(self.playing[0], self.live));
            self.frame();
        }

        fn usual(&self) -> Tempo {
            self.songs.usual(self.live)
        }

        /// Moved in Settings.
        fn set_podcast_speed(&mut self, speed: f32) {
            if self.songs.set_podcast_speed(speed) {
                self.live.speed = speed;
            }
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ytm-song-sound-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn each_song_plays_with_its_own_sound_and_the_rest_with_the_usual_one() {
        let mut p = Player::default();
        let low = Tempo { transpose: -2, ..Tempo::default() };
        p.songs.store.add(saved("a", at_speed(1.25)));
        p.songs.store.add(saved("b", low));
        p.play(&["plain"]);
        assert_eq!(p.live, Tempo::default());
        p.play(&["a"]);
        assert_eq!(p.live, at_speed(1.25));
        assert_eq!(p.usual(), Tempo::default(), "the settings save the usual one meanwhile");
        p.play(&["b"]);
        assert_eq!(p.live, low, "none of the last song's is left");
        p.play(&["plain"]);
        assert_eq!(p.live, Tempo::default());
        assert!(!p.songs.is_own());
    }

    #[test]
    fn a_remembered_song_comes_back_with_its_sound_at_launch() {
        let mut p = Player::default();
        p.songs.store.add(saved("a", at_speed(0.8)));
        p.live = Tempo { transpose: 1, ..Tempo::default() };
        let usual = p.live;
        p.play(&["a"]);
        assert_eq!((p.live, p.usual()), (at_speed(0.8), usual));
        p.play(&[]);
        assert_eq!(p.live, usual, "nothing playing: the usual one");
    }

    #[test]
    fn changes_while_a_remembered_song_plays_are_its_own() {
        let mut p = Player::default();
        p.play(&["a"]);
        p.remember();
        p.live = at_speed(1.5);
        // The song changes before another frame has seen it.
        p.play(&["plain"]);
        assert_eq!(p.live, Tempo::default());
        p.play(&["a"]);
        assert_eq!(p.live, at_speed(1.5));
    }

    #[test]
    fn changes_while_another_song_plays_are_the_usual_sound() {
        let mut p = Player::default();
        p.songs.store.add(saved("a", at_speed(1.25)));
        p.play(&["plain"]);
        p.live = at_speed(0.9);
        p.play(&["a"]);
        assert_eq!((p.live, p.usual()), (at_speed(1.25), at_speed(0.9)));
        p.play(&["other"]);
        assert_eq!(p.live, at_speed(0.9));
    }

    #[test]
    fn what_a_song_was_set_to_before_it_was_remembered_stays_with_it() {
        let mut p = Player { live: at_speed(1.1), ..Player::default() };
        p.play(&["a"]);
        p.live = at_speed(1.5);
        p.frame();
        p.remember();
        assert_eq!((p.live, p.usual()), (at_speed(1.5), at_speed(1.1)));
        p.play(&["plain"]);
        assert_eq!(p.live, at_speed(1.1));
    }

    #[test]
    fn forgetting_a_song_brings_the_usual_sound_back_and_undo_its_own() {
        let mut p = Player::default();
        p.play(&["a"]);
        p.live = at_speed(1.5);
        p.remember();
        let gone = p.songs.store.remove("a").unwrap();
        p.frame();
        assert_eq!(p.live, Tempo::default());
        assert!(!p.songs.is_own());
        p.songs.store.put_back(vec![gone]);
        p.frame();
        assert_eq!((p.live, p.usual()), (at_speed(1.5), Tempo::default()));
    }

    #[test]
    fn a_song_is_known_by_the_version_standing_in_for_it_too() {
        let mut p = Player::default();
        p.songs.store.add(saved("song", at_speed(1.25)));
        p.play(&["video"]);
        assert_eq!(p.live, Tempo::default());
        p.play(&["video", "song"]);
        assert_eq!(p.live, at_speed(1.25));
        // Its own goes first.
        p.songs.store.add(saved("video", at_speed(0.75)));
        p.frame();
        assert_eq!((p.live, p.usual()), (at_speed(0.75), Tempo::default()));
    }

    #[test]
    fn a_song_staged_behind_another_gets_its_own_sound() {
        let mut p = Player::default();
        p.songs.store.add(saved("fast", at_speed(1.25)));
        let low = Tempo { transpose: -2, ..Tempo::default() };
        p.songs.store.add(saved("low", low));
        p.play(&["plain"]);
        p.live = at_speed(0.9);
        p.frame();
        assert_eq!(p.songs.sound_for(&["other"], false, p.live), at_speed(0.9));
        assert_eq!(p.songs.sound_for(&["low"], false, p.live), low);
        assert_eq!(p.songs.sound_for(&["video", "fast"], false, p.live), at_speed(1.25));
        p.play(&["fast"]);
        assert_eq!(p.songs.sound_for(&["other"], false, p.live), at_speed(0.9), "back to the usual speed");
        p.live.speed = 1.5;
        p.frame();
        assert_eq!(p.songs.sound_for(&["fast"], false, p.live), at_speed(1.5), "on repeat, as it is now");
        assert_eq!(p.songs.sound_for(&["other"], false, p.live), at_speed(0.9));
    }

    #[test]
    fn episodes_play_at_the_podcast_speed_and_songs_at_the_usual_one() {
        let mut p = Player { songs: SongSound { away_speed: 1.5, ..SongSound::default() }, ..Player::default() };
        p.play(&["song"]);
        assert_eq!(p.live, Tempo::default());
        assert_eq!(p.songs.sound_for(&["next"], true, p.live), at_speed(1.5), "an episode staged next");
        p.play_episode(&["ep"]);
        assert_eq!(p.live, at_speed(1.5));
        assert_eq!(p.songs.sound_for(&["next"], false, p.live), Tempo::default(), "a song staged next");
        // Changed while an episode plays, it's the podcast speed.
        p.live.speed = 1.75;
        p.play(&["song"]);
        assert_eq!((p.live, p.songs.podcast_speed(p.live)), (Tempo::default(), 1.75));
        // One remembered plays at its own, and the podcast speed waits aside.
        p.songs.store.add(saved("slow", at_speed(0.8)));
        p.play_episode(&["slow"]);
        assert_eq!((p.live, p.songs.podcast_speed(p.live)), (at_speed(0.8), 1.75));
        assert!(!p.songs.set_podcast_speed(2.0));
        p.play_episode(&["ep"]);
        assert_eq!(p.live, at_speed(2.0));
        assert!(p.songs.set_podcast_speed(1.25), "the speed heard now, which the caller sets");
        p.play(&["song"]);
        assert!(!p.songs.set_podcast_speed(1.1));
        p.play_episode(&["ep"]);
        assert_eq!(p.live, at_speed(1.1));
    }

    #[test]
    fn a_podcast_speed_set_in_settings_stays_when_the_episode_is_remembered() {
        let mut p = Player::default();
        p.play_episode(&["ep"]);
        p.set_podcast_speed(1.5);
        p.remember();
        assert_eq!((p.live, p.usual()), (at_speed(1.5), at_speed(1.5)));
        // Changed while it's remembered: it keeps its own, until it's forgotten.
        p.set_podcast_speed(1.75);
        p.frame();
        assert_eq!((p.live, p.usual()), (at_speed(1.5), at_speed(1.75)));
        p.songs.store.remove("ep");
        p.frame();
        assert_eq!(p.live, at_speed(1.75));
        p.remember();
        assert_eq!(p.usual(), at_speed(1.75));
        p.play_episode(&["next"]);
        assert_eq!(p.live, at_speed(1.75));
        // From the player bar it's this episode's, as a song's is.
        p.live = at_speed(2.0);
        p.remember();
        assert_eq!((p.live, p.usual()), (at_speed(2.0), at_speed(1.75)));
        p.play(&["song"]);
        assert_eq!(p.live, Tempo::default());
    }

    /// The same id, listed without its show and then with it: a saved session's episode,
    /// played again from its show's page.
    #[test]
    fn a_song_that_turns_out_an_episode_leaves_the_podcast_speed_when_remembered() {
        let mut p = Player { songs: SongSound { away_speed: 1.5, ..SongSound::default() }, live: at_speed(1.1), ..Player::default() };
        p.play(&["ep"]);
        p.live.transpose = 2;
        p.play_episode(&["ep"]);
        assert_eq!(p.live, Tempo { transpose: 2, ..at_speed(1.5) });
        p.remember();
        // Only the speed goes by the kind: the transpose set meanwhile was for this one.
        assert_eq!((p.usual(), p.songs.podcast_speed(p.live)), (at_speed(1.5), 1.5));
        p.play(&["song"]);
        assert_eq!((p.live, p.songs.podcast_speed(p.live)), (at_speed(1.1), 1.5));
    }

    #[test]
    fn an_episode_that_turns_out_a_song_leaves_the_songs_speed_when_remembered() {
        let mut p = Player { songs: SongSound { away_speed: 1.5, ..SongSound::default() }, live: at_speed(1.1), ..Player::default() };
        p.play_episode(&["a"]);
        assert_eq!(p.live, at_speed(1.5));
        p.play(&["a"]);
        assert_eq!(p.live, at_speed(1.1));
        p.remember();
        assert_eq!((p.usual(), p.songs.podcast_speed(p.live)), (at_speed(1.1), 1.5));
        p.play(&["song"]);
        assert_eq!((p.live, p.songs.podcast_speed(p.live)), (at_speed(1.1), 1.5));
    }

    #[test]
    fn the_songs_speed_can_be_set_while_an_episode_plays() {
        let mut p = Player { live: at_speed(1.1), ..Player::default() };
        p.play(&["song"]);
        assert_eq!(p.songs.songs_speed_aside(), None, "it's the speed heard");
        p.play_episode(&["ep"]);
        let aside = p.songs.songs_speed_aside().unwrap();
        assert_eq!(*aside, 1.1);
        *aside = 1.2;
        p.frame();
        assert_eq!(p.live, Tempo::default(), "the episode plays on as it was");
        p.remember();
        assert_eq!(p.songs.songs_speed_aside(), None, "the speed heard is this episode's own");
        p.play(&["song"]);
        assert_eq!(p.live, at_speed(1.2));
    }

    /// A file that can't be read for now is left as it is, and its songs come back.
    #[test]
    fn songs_in_a_file_that_didnt_read_arent_lost() {
        let dir = std::env::temp_dir().join(format!("ytm-song-sounds-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A folder in its place can't be read as a file.
        let file = dir.join("song_sounds.json");
        std::fs::create_dir_all(&file).unwrap();
        let mut store = Store::load(&dir);
        store.add(saved("new", at_speed(1.5)));
        store.save();
        assert!(store.changed && file.is_dir());
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, serde_json::to_vec(&[saved("old", at_speed(0.8)), saved("new", at_speed(0.9))]).unwrap()).unwrap();
        store.save();
        let songs = Store::load(&dir).songs;
        assert_eq!(songs, [saved("old", at_speed(0.8)), saved("new", at_speed(1.5))]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn songs_put_back_keep_to_the_limit() {
        let mut store = Store::default();
        (0..KEPT).for_each(|i| store.add(saved(&i.to_string(), at_speed(1.5))));
        let gone = std::mem::take(&mut store.songs).into_iter().enumerate().collect();
        store.add(saved("new", at_speed(0.8)));
        store.put_back(gone);
        assert_eq!(store.songs.len(), KEPT);
        assert!(store.find(&["new"]).is_some());
    }

    #[test]
    fn whats_heard_is_what_the_engine_can_do() {
        let low = Tempo { speed: 1.5, transpose: -12, ..Tempo::default() };
        assert_eq!(low.heard(true), Tempo { transpose: -5, ..low });
        assert_eq!(Tempo { keep_pitch: false, ..low }.heard(true).transpose, -12);
        let (speed, normal) = (Speed::default(), Speed::default());
        low.heard(true).put_in(&speed);
        assert_eq!((speed.get(), speed.keeps_pitch(), speed.pitch()), (1.5, true, crate::audio::tempo::pitch_ratio(-5)));
        // Switched off.
        low.heard(false).put_in(&speed);
        assert_eq!((speed.get(), speed.pitch()), (normal.get(), normal.pitch()));
    }

    #[test]
    fn the_file_keeps_them_and_goes_with_the_last_one() {
        let dir = temp_dir("file");
        let mut store = Store::load(&dir);
        assert!(store.songs.is_empty());
        store.save();
        assert!(!store.file.exists(), "nothing to keep, no file");
        store.add(saved("a", Tempo { transpose: -2, keep_pitch: false, ..at_speed(1.0) }));
        store.add(saved("b", Tempo::default()));
        store.save();
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["song_sounds.json"], "no spare left beside it");
        let mut back = Store::load(&dir);
        assert_eq!(back.songs, store.songs);
        back.remove("a");
        back.remove("b");
        back.save();
        assert!(!back.file.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_broken_file_is_kept_aside_and_a_broken_song_costs_only_itself() {
        let dir = temp_dir("broken");
        let file = dir.join("song_sounds.json");
        std::fs::write(&file, b"[{\"id\":").unwrap();
        assert!(Store::load(&dir).songs.is_empty());
        assert!(!file.exists() && dir.join("song_sounds.json.bad").exists());
        let mut wild = serde_json::to_value(saved("a", at_speed(9.0))).unwrap();
        wild["tempo"]["transpose"] = 99.into();
        // From a version with an equalizer, remembered for that alone.
        let only_eq = serde_json::json!({ "id": "c", "title": "", "artist": "", "eq": { "on": true, "gains": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] } });
        std::fs::write(&file, serde_json::to_vec(&serde_json::json!([{ "id": "b" }, 7, only_eq, wild])).unwrap()).unwrap();
        let songs = Store::load(&dir).songs;
        assert_eq!(songs.len(), 1);
        assert_eq!((songs[0].tempo.speed, songs[0].tempo.transpose), (MAX_SPEED, MAX_SEMITONES));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_save_that_fails_is_tried_again() {
        let dir = temp_dir("fails");
        // A folder where the file goes: the write can't replace it.
        std::fs::create_dir_all(dir.join("song_sounds.json").join("in the way")).unwrap();
        let mut store = Store { file: dir.join("song_sounds.json"), ..Store::default() };
        store.add(saved("a", at_speed(1.25)));
        store.save();
        assert!(store.changed);
        std::fs::remove_dir_all(dir.join("song_sounds.json")).unwrap();
        store.save();
        assert!(!store.changed);
        assert_eq!(Store::load(&dir).songs, store.songs);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_songs_saved_longest_ago_go_first_and_undo_keeps_the_order() {
        let mut store = Store::default();
        for i in 0..KEPT + 2 {
            store.add(saved(&i.to_string(), Tempo::default()));
        }
        assert_eq!((store.songs.len(), store.songs[0].id.as_str()), (KEPT, "2"));
        store.songs.truncate(3);
        let before = store.songs.clone();
        let mut gone: Vec<_> = ["4", "2"].iter().filter_map(|id| store.remove(id)).collect();
        gone.reverse();
        store.put_back(gone);
        assert_eq!(store.songs, before);
    }
}
