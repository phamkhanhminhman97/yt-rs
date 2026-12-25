//! Where the music plays: one of this computer's sound cards.

/// A sound card, by cpal's id; `None`, the system's default (whichever that is now).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Destination(pub Option<String>);

impl Destination {
    /// From what `key` saved.
    pub fn parse(saved: &str) -> Self {
        // A network speaker, saved by a version that played on those: not a sound card.
        if saved.is_empty() || saved.starts_with("remote:") || saved.starts_with("airplay:") {
            return Self::default();
        }
        Self(Some(saved.to_owned()))
    }

    /// What to save, for `parse`: nothing for the system's default, and cpal's id for one picked.
    pub fn key(&self) -> String {
        self.0.clone().unwrap_or_default()
    }

    /// Whether it's the sound card `id`.
    pub fn has(&self, id: &str) -> bool {
        self.0.as_deref() == Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_sound_card_comes_back_and_a_network_speaker_doesnt() {
        for to in [Destination(None), Destination(Some("wasapi:a".into()))] {
            assert_eq!(Destination::parse(&to.key()), to);
        }
        for gone in ["remote:airplay:aa,bb", "remote:chromecast:cc", "airplay:Kitchen"] {
            assert_eq!(Destination::parse(gone), Destination::default(), "{gone}");
        }
        assert!(Destination(Some("a".into())).has("a") && !Destination(None).has("a"));
    }
}
