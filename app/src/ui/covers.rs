//! The covers in memory. The ones nobody looks at give their room back.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::Image;

pub const COVER_IDLE: Duration = Duration::from_secs(60);
pub const COVER_SWEEP: Duration = Duration::from_secs(30);
const COVERS_KEPT: usize = 400;

#[derive(Debug, PartialEq)]
enum Stale {
    Picture,
    Everything,
}

fn stale_covers<K>(mut uses: Vec<(K, Instant, bool)>, now: Instant) -> Vec<(K, Stale)> {
    uses.sort_by_key(|&(_, used, on_screen)| std::cmp::Reverse((on_screen, used)));
    uses.into_iter()
        .enumerate()
        .filter(|(_, (_, used, on_screen))| !on_screen && now.saturating_duration_since(*used) >= COVER_IDLE)
        .map(|(rank, (key, ..))| (key, if rank < COVERS_KEPT { Stale::Picture } else { Stale::Everything }))
        .collect()
}

struct Cover {
    image: Arc<Image>,
    used: Instant,
    frame: u64,
    decoded: bool,
}

#[derive(Default)]
pub struct Covers {
    held: HashMap<String, Cover>,
    requested: HashSet<String>,
    frame: u64,
}

impl Covers {
    pub fn new_frame(&mut self) {
        self.frame += 1;
    }

    pub fn get(&mut self, url: &str, now: Instant) -> Option<Arc<Image>> {
        let cover = self.held.get_mut(url)?;
        (cover.used, cover.frame, cover.decoded) = (now, self.frame, true);
        Some(cover.image.clone())
    }

    pub fn request(&mut self, url: &str) -> bool {
        self.requested.insert(url.to_owned())
    }

    pub fn put(&mut self, url: String, image: Arc<Image>, now: Instant) {
        self.held.insert(url, Cover { image, used: now, frame: 0, decoded: false });
    }

    pub fn sweep(&mut self, now: Instant) -> Vec<Arc<Image>> {
        let uses = self.held.iter().map(|(url, c)| (url.clone(), c.used, c.frame == self.frame)).collect();
        let mut released = Vec::new();
        for (url, stale) in stale_covers(uses, now) {
            let gone = match stale {
                Stale::Picture => self.held.get_mut(&url).and_then(|c| std::mem::take(&mut c.decoded).then(|| c.image.clone())),
                Stale::Everything => {
                    self.requested.remove(&url);
                    self.held.remove(&url).filter(|c| c.decoded).map(|c| c.image)
                }
            };
            released.extend(gone);
        }
        released.retain(|image| !self.held.values().any(|c| c.frame == self.frame && c.image.id() == image.id()));
        released
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_covers_lose_their_picture_and_the_oldest_go_entirely() {
        let start = Instant::now();
        let now = start + Duration::from_secs(1000);
        let mut uses: Vec<(usize, Instant, bool)> =
            (0..COVERS_KEPT + 5).map(|i| (i, start + Duration::from_secs(i as u64), false)).collect();
        uses.push((9000, start, true));
        uses.push((9001, now - COVER_IDLE + Duration::from_secs(1), false));
        let stale = stale_covers(uses, now);
        let of = |key| stale.iter().find(|(k, _)| *k == key).map(|(_, s)| s);
        assert_eq!(of(9000), None, "a cover on screen stays however long ago it was asked for");
        assert_eq!(of(9001), None, "a cover used under a minute ago stays");
        assert_eq!(of(COVERS_KEPT + 4), Some(&Stale::Picture));
        let gone: Vec<usize> = stale.iter().filter(|(_, s)| *s == Stale::Everything).map(|(k, _)| *k).collect();
        assert_eq!(gone, [6, 5, 4, 3, 2, 1, 0], "only those beyond the most recent covers lose their bytes");
    }
}
