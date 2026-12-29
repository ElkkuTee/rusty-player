use std::time::{Duration, Instant};

use super::Model;
use engine::backend::Request;
use engine::nav::Route;
use engine::player::Entity;
use engine::web_api::library::{Card, Library, Named, Track};

const SETTLES: Duration = Duration::from_secs(120);

pub(super) struct Change {
    saved: bool,
    at: usize,
    card: Card,
    when: Instant,
}

fn shelf<'a>(lib: &'a mut Library, uri: &str) -> Option<&'a mut Vec<Card>> {
    match Route::from_uri(uri)? {
        Route::Playlist(_) => Some(&mut lib.playlists),
        Route::Album(_) => Some(&mut lib.albums),
        Route::Artist(_) => Some(&mut lib.artists),
        Route::Show(_) if lib.audiobooks.iter().any(|c| c.uri == uri) => Some(&mut lib.audiobooks),
        Route::Show(_) => Some(&mut lib.shows),
        _ => None,
    }
}

impl Change {
    fn apply(&self, lib: &mut Library) {
        let Some(cards) = shelf(lib, &self.card.uri) else { return };
        match (cards.iter().position(|c| c.uri == self.card.uri), self.saved) {
            (Some(at), false) => drop(cards.remove(at)),
            (None, true) => cards.insert(self.at.min(cards.len()), self.card.clone()),
            _ => {}
        }
    }
}

fn track(item: &Entity) -> Track {
    let named = |e: &Entity| Named { name: e.name().to_owned(), uri: e.uri.clone() };
    Track {
        uri: item.uri.clone(),
        name: item.name().to_owned(),
        artists: item.decorations.creators.iter().filter_map(|c| c.entity.as_ref()).map(named).collect(),
        album: item.decorations.parent.as_ref().and_then(|p| p.entity.as_ref()).map(named),
        duration_ms: item.duration_ms() as u64,
        cover: item.cover("small").map(str::to_owned),
        art: item.cover("large").map(str::to_owned),
        ..Default::default()
    }
}

impl Model {
    pub(super) fn known_track(&self, uri: &str) -> Option<Track> {
        let paged = self.pages.values().flat_map(|p| &p.tracks);
        let searched = self.search.iter().flat_map(|(_, r)| &r.tracks);
        let played = self.home.iter().flat_map(|h| h.recent.iter().map(|r| &r.track).chain(&h.top));
        let favourites = self.profile.iter().flat_map(|p| &p.tracks);
        let seen = paged.chain(searched).chain(played).chain(favourites).find(|t| t.uri == uri).cloned();
        let front = || self.front().filter(|i| i.uri == uri).map(track);
        let drifting = || self.mixing.drift.as_ref().and_then(|d| d.song(uri)).cloned();
        seen.or_else(drifting).or_else(front).filter(|t| t.uri.starts_with("spotify:track:"))
    }

    fn known_card(&self, uri: &str) -> Option<Card> {
        let searched = self.search.iter().flat_map(|(_, r)| [&r.artists, &r.albums, &r.playlists, &r.shows, &r.audiobooks]).flatten();
        let shelved = self.pages.values().flat_map(|p| &p.shelves).flat_map(|(_, cards)| cards);
        let played = self.profile.iter().flat_map(|p| &p.artists);
        let from_page = || {
            let h = &self.pages.get(&Route::from_uri(uri)?)?.header;
            let subtitle = if h.round || h.meta.is_empty() { h.kind.clone() } else { h.meta.clone() };
            Some(Card { uri: uri.into(), name: h.title.clone(), subtitle, image: h.image.clone(), thumb: h.image.clone(), round: h.round, owner_id: h.owner_id.clone(), ..Default::default() })
        };
        searched.chain(shelved).chain(played).find(|c| c.uri == uri).cloned().or_else(from_page)
    }

    pub(super) fn list_card(&mut self, uri: &str, saved: bool) {
        let Some(lib) = self.library.as_mut() else { return };
        let Some(cards) = shelf(lib, uri) else { return };
        let listed = cards.iter().position(|c| c.uri == uri).map(|at| (at, cards[at].clone()));
        let found = listed.or_else(|| self.changes.remove(uri).map(|c| (c.at, c.card))).or_else(|| self.known_card(uri).map(|c| (0, c)));
        let Some((at, card)) = found else { return };
        let change = Change { saved, at, card, when: Instant::now() };
        if let Some(lib) = self.library.as_mut() {
            change.apply(lib);
        }
        self.changes.insert(uri.to_owned(), change);
    }

    pub(super) fn saved_for_good(&mut self, uri: &str, saved: bool) {
        let playlist = matches!(Route::from_uri(uri), Some(Route::Playlist(_)));
        if playlist && !self.changes.contains_key(uri) {
            return;
        }
        self.list_card(uri, saved);
        let missing = saved && self.library.as_mut().and_then(|l| shelf(l, uri)).is_some_and(|cards| !cards.iter().any(|c| c.uri == uri));
        if missing {
            self.request(Request::LoadLibrary);
        }
    }

    pub(super) fn keep_changes(&mut self, lib: &mut Library) {
        self.changes.retain(|uri, change| {
            let listed = shelf(lib, uri).is_some_and(|cards| cards.iter().any(|c| c.uri == *uri));
            change.when.elapsed() < SETTLES && listed != change.saved
        });
        self.changes.values().for_each(|change| change.apply(lib));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::backend::Msg;
    use engine::web_api::library::SearchResults;
    use gpui::AppContext;

    fn artist(id: &str) -> Card {
        Card { uri: format!("spotify:artist:{id}"), name: id.into(), round: true, ..Default::default() }
    }

    fn library(ids: &[&str]) -> Library {
        Library { artists: ids.iter().map(|id| artist(id)).collect(), ..Default::default() }
    }

    fn names(m: &Model) -> Vec<&str> {
        m.library.iter().flat_map(|l| &l.artists).map(|c| c.name.as_str()).collect()
    }

    #[gpui::test]
    fn unfollowing_and_following_change_the_list_at_once(cx: &mut gpui::TestAppContext) {
        let (tx, _rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| {
            m.handle(Msg::Library(library(&["a", "b", "c"])), cx);
            m.saved.insert("spotify:artist:b".into(), true);
            m.toggle_saved("spotify:artist:b".into());
            assert_eq!(names(m), ["a", "c"], "gone before Spotify has answered");
            m.handle(Msg::Library(library(&["a", "b", "c"])), cx);
            assert_eq!(names(m), ["a", "c"], "an older list does not bring it back");
            m.handle(Msg::Saved("spotify:artist:b".into(), false), cx);
            assert_eq!(names(m), ["a", "c"]);
            m.toggle_saved("spotify:artist:b".into());
            assert_eq!(names(m), ["a", "b", "c"], "back in its old place");
            m.handle(Msg::Saved("spotify:artist:b".into(), false), cx);
            assert_eq!(names(m), ["a", "c"], "a refusal takes it out again");
        });
    }

    #[gpui::test]
    fn liking_the_song_that_plays_lists_it_at_once(cx: &mut gpui::TestAppContext) {
        let (tx, _rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| {
            m.pages.insert(Route::Liked, engine::web_api::library::PageData { complete: true, ..Default::default() });
            m.playback.item = Some(Entity { uri: "spotify:track:now".into(), ..Default::default() });
            let listed = |m: &Model| m.pages[&Route::Liked].has_track("spotify:track:now");
            m.set_saved("spotify:track:now".into(), true);
            assert!(listed(m) && m.playback.saved == Some(true));
            m.handle(Msg::Saved("spotify:track:now".into(), false), cx);
            assert!(!listed(m) && m.playback.saved == Some(false), "Spotify refused");
            m.set_saved("spotify:track:now".into(), true);
            m.set_saved("spotify:track:now".into(), false);
            assert!(!listed(m), "Undo takes it out again");
        });
    }

    #[gpui::test]
    fn someone_new_is_listed_first_and_a_newer_list_wins(cx: &mut gpui::TestAppContext) {
        let (tx, rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| {
            m.handle(Msg::Library(library(&["a"])), cx);
            m.search = Some(("n".into(), SearchResults { artists: vec![artist("new")], ..Default::default() }));
            m.toggle_saved("spotify:artist:new".into());
            assert_eq!(names(m), ["new", "a"]);
            m.handle(Msg::Library(library(&["a", "new"])), cx);
            assert_eq!(names(m), ["a", "new"]);
            m.handle(Msg::Library(library(&["a"])), cx);
            assert_eq!(names(m), ["a"], "unfollowed on a phone later");
            while rx.try_recv().is_ok() {}
            m.handle(Msg::Library(Library { playlists: vec![Card { uri: "spotify:playlist:own".into(), ..Default::default() }], ..library(&["a"]) }), cx);
            m.handle(Msg::Saved("spotify:playlist:own".into(), false), cx);
            assert_eq!(m.library.as_ref().map(|l| l.playlists.len()), Some(1), "own playlists are never \"saved\" and stay");
            while rx.try_recv().is_ok() {}
            m.handle(Msg::Saved("spotify:artist:unseen".into(), true), cx);
            assert!(matches!(rx.try_recv(), Ok(Request::LoadLibrary)), "someone the app has never seen is looked up");
        });
    }
}
