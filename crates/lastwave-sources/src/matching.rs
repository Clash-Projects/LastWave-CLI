use std::collections::BTreeSet;

use crate::CatalogTrack;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchDecision {
    Unique { index: usize, explanation: &'static str },
    Ambiguous,
    NoMatch,
}

/// Requires title, full artist set, album and close duration; version text is never stripped.
/// Missing metadata or multiple equally plausible recordings always prevent automatic matching.
pub fn conservative_match(requested: &CatalogTrack, candidates: &[CatalogTrack]) -> MatchDecision {
    let title = normalize(&requested.title);
    let album = normalize(&requested.album);
    let Some(artists) = artist_set(&requested.artists) else {
        return MatchDecision::NoMatch;
    };
    let Some(duration) = requested.duration_ms.filter(|d| *d > 0) else {
        return MatchDecision::NoMatch;
    };
    if title.is_empty() || album.is_empty() {
        return MatchDecision::NoMatch;
    }
    let matches: Vec<_> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| {
            normalize(&candidate.title) == title
                && normalize(&candidate.album) == album
                && artist_set(&candidate.artists).as_ref() == Some(&artists)
                && candidate.duration_ms.is_some_and(|other| other > 0 && duration.abs_diff(other) <= 2000)
        })
        .map(|(index, _)| index)
        .take(2)
        .collect();
    match matches.as_slice() {
        [index] => MatchDecision::Unique {
            index: *index,
            explanation: "Exact normalized title, artists and album; duration within two seconds",
        },
        [] => MatchDecision::NoMatch,
        _ => MatchDecision::Ambiguous,
    }
}

fn normalize(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn artist_set(artists: &[String]) -> Option<BTreeSet<String>> {
    if artists.is_empty() {
        return None;
    }
    artists.iter().map(|s| normalize(s)).map(|s| (!s.is_empty()).then_some(s)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SourceFormat, TrackId};

    fn track(title: &str) -> CatalogTrack {
        CatalogTrack {
            id: TrackId { provider: "test".into(), item: title.into() },
            title: title.into(),
            artists: vec!["Artist".into()],
            album: "Album".into(),
            duration_ms: Some(180_000),
            format: SourceFormat::default(),
            local_path: None,
        }
    }

    #[test]
    fn accepts_only_one_complete_recording_and_preserves_versions() {
        let requested = track("Song");
        assert!(matches!(conservative_match(&requested, &[track(" SONG ")]), MatchDecision::Unique { index: 0, .. }));
        for title in
            ["Song (Live)", "Song Remix", "Song Instrumental", "Song Remastered", "Song Acoustic", "Song Clean"]
        {
            assert_eq!(conservative_match(&requested, &[track(title)]), MatchDecision::NoMatch);
        }
        assert_eq!(conservative_match(&requested, &[track("Song"), track("Song")]), MatchDecision::Ambiguous);
    }

    #[test]
    fn rejects_missing_metadata_wrong_artists_albums_and_duration() {
        let requested = track("Song");
        let mut candidate = requested.clone();
        candidate.duration_ms = Some(182_001);
        assert_eq!(conservative_match(&requested, &[candidate.clone()]), MatchDecision::NoMatch);
        candidate.duration_ms = None;
        assert_eq!(conservative_match(&requested, &[candidate.clone()]), MatchDecision::NoMatch);
        candidate.duration_ms = requested.duration_ms;
        candidate.artists.push("Guest".into());
        assert_eq!(conservative_match(&requested, &[candidate.clone()]), MatchDecision::NoMatch);
        candidate.artists = requested.artists.clone();
        candidate.album.clear();
        assert_eq!(conservative_match(&requested, &[candidate]), MatchDecision::NoMatch);
    }

    #[test]
    fn incomplete_artist_credits_cannot_be_dropped_to_force_a_match() {
        let complete = track("Song");
        for unknown in ["", " ", "???"] {
            let mut incomplete = complete.clone();
            incomplete.artists.push(unknown.into());
            assert_eq!(conservative_match(&complete, &[incomplete.clone()]), MatchDecision::NoMatch);
            assert_eq!(conservative_match(&incomplete, std::slice::from_ref(&complete)), MatchDecision::NoMatch);
        }
    }
}
