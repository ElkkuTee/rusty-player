use super::{Model, now_ms};
use engine::backend::Request;
use engine::player::{Command, Entity};

impl Model {
    /// On Android there is no Soloist. The web player there does what it can itself, and the rest goes through Spotify.
    pub(super) fn plays_elsewhere(&self) -> bool {
        engine::MOBILE || self.remote.is_some()
    }

    pub fn send(&self, cmds: impl IntoIterator<Item = Command>) {
        for c in cmds {
            self.request(if self.plays_files() {
                Request::Files(c)
            } else if self.plays_elsewhere() {
                Request::Remote(c)
            } else {
                Request::Player(c)
            });
        }
    }

    pub fn heard(&self) -> (bool, f64) {
        (self.playback.playing(), self.playback.position_at(now_ms()))
    }

    pub(super) fn front(&self) -> Option<&Entity> {
        self.playback.item.as_ref().filter(|i| !self.plays_dj() || !super::dj::is_talk(i))
    }

    pub(super) fn front_long(&self) -> f64 {
        self.playback.duration_ms()
    }

    pub(super) fn seek_to(&mut self, part: f32) {
        let c = self.playback.seek(part, now_ms());
        self.send([c]);
    }

    pub(super) fn seek_by(&mut self, ms: f64) {
        let c = self.playback.seek_by(ms, now_ms());
        self.send(c);
    }

    pub(super) fn seek_start(&mut self, ms: f64) {
        self.playback.position.position_ms = ms;
        self.send([Command::Seek { position_ms: ms as u64 }]);
    }
}
