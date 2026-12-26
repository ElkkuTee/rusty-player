use super::{Model, now_ms};
use crate::backend::Request;
use crate::player::{Command, Entity};

impl Model {
    pub fn send(&self, cmds: impl IntoIterator<Item = Command>) {
        for c in cmds {
            self.request(if self.remote.is_some() { Request::Remote(c) } else { Request::Player(c) });
        }
    }

    pub fn toggle_play(&mut self) {
        let playing = !self.playback.playing();
        let cmds = self.playback.set_playing(playing, now_ms());
        self.send(cmds);
    }

    pub fn heard(&self) -> (bool, f64) {
        (self.playback.playing(), self.playback.position_at(now_ms()))
    }

    pub(super) fn front(&self) -> Option<&Entity> {
        self.playback.item.as_ref()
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
