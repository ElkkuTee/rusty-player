use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

macro_rules! assets {
    ($($key:literal => $file:literal),* $(,)?) => {
        const ASSETS: &[(&str, &[u8])] = &[$(($key, include_bytes!(concat!("../assets/", $file)))),*];
    };
}

assets!(
    "icons/home.svg" => "icons/home.svg",
    "icons/artist.svg" => "icons/artist.svg",
    "icons/music.svg" => "icons/music.svg",
    "icons/folder.svg" => "icons/folder.svg",
    "icons/search.svg" => "icons/search.svg",
    "icons/heart.svg" => "icons/heart.svg",
    "icons/heart-fill.svg" => "icons/heart-fill.svg",
    "icons/shuffle.svg" => "icons/shuffle.svg",
    "icons/hop-back.svg" => "icons/hop-back.svg",
    "icons/hop-ahead.svg" => "icons/hop-ahead.svg",
    "icons/prev.svg" => "icons/prev.svg",
    "icons/next.svg" => "icons/next.svg",
    "icons/play.svg" => "icons/play.svg",
    "icons/pause.svg" => "icons/pause.svg",
    "icons/repeat.svg" => "icons/repeat.svg",
    "icons/repeat-one.svg" => "icons/repeat-one.svg",
    "icons/volume.svg" => "icons/volume.svg",
    "icons/volume-off.svg" => "icons/volume-off.svg",
    "icons/volume-low.svg" => "icons/volume-low.svg",
    "icons/win-min.svg" => "icons/win-min.svg",
    "icons/win-max.svg" => "icons/win-max.svg",
    "icons/win-restore.svg" => "icons/win-restore.svg",
    "icons/dots.svg" => "icons/dots.svg",
    "icons/drift.svg" => "icons/drift.svg",
    "icons/win-close.svg" => "icons/win-close.svg",
    "icons/back.svg" => "icons/back.svg",
    "icons/forward.svg" => "icons/forward.svg",
    "icons/chevron-up.svg" => "icons/chevron-up.svg",
    "icons/chevron-down.svg" => "icons/chevron-down.svg",
    "icons/locate.svg" => "icons/locate.svg",
    "icons/minus.svg" => "icons/minus.svg",
    "icons/plus.svg" => "icons/plus.svg",
    "icons/queue.svg" => "icons/queue.svg",
    "icons/lyrics.svg" => "icons/lyrics.svg",
    "icons/full.svg" => "icons/full.svg",
    "icons/full-exit.svg" => "icons/full-exit.svg",
    "icons/devices.svg" => "icons/devices.svg",
    "icons/effects.svg" => "icons/effects.svg",
    "icons/equalizer.svg" => "icons/equalizer.svg",
    "icons/keyboard.svg" => "icons/keyboard.svg",
    "icons/link.svg" => "icons/link.svg",
    "icons/sliders.svg" => "icons/sliders.svg",
    "icons/library.svg" => "icons/library.svg",
    "icons/moon.svg" => "icons/moon.svg",
    "icons/disc.svg" => "icons/disc.svg",
    "icons/doubles.svg" => "icons/doubles.svg",
    "icons/next-up.svg" => "icons/next-up.svg",
    "icons/palette.svg" => "icons/palette.svg",
    "icons/trash.svg" => "icons/trash.svg",
    "icons/download.svg" => "icons/download.svg",
    "icons/restart.svg" => "icons/restart.svg",
    "icons/overlay.svg" => "icons/overlay.svg",
    "icons/pin.svg" => "icons/pin.svg",
    "icons/grid.svg" => "icons/grid.svg",
    "icons/list.svg" => "icons/list.svg",
    "icons/recent.svg" => "icons/recent.svg",
    "icons/close.svg" => "icons/close.svg",
    "icons/check.svg" => "icons/check.svg",
    "icons/invite.svg" => "icons/invite.svg",
    "icons/leave.svg" => "icons/leave.svg",
    "icons/external.svg" => "icons/external.svg",
    "icons/feedback.svg" => "icons/feedback.svg",
    "icons/like.svg" => "spotify/like-icon-like.svg",
    "icons/liked.svg" => "spotify/like-icon-liked.svg",
    "brand/logo.png" => "logo.png",
    "brand/spotify.svg" => "spotify/Primary_Logo_Green_RGB.svg",
    "brand/spotify-name.svg" => "spotify/Full_Logo_Green_RGB.svg",
    "setup/dashboard-create.png" => "setup/dashboard-create.png",
    "setup/create-form.png" => "setup/create-form.png",
    "setup/client-id.png" => "setup/client-id.png",
    "setup/dashboard-key.png" => "setup/dashboard-key.png",
    "setup/player-key.png" => "setup/player-key.png",
);

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(ASSETS.iter().find(|(p, _)| *p == path).map(|(_, b)| Cow::Borrowed(*b)))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(ASSETS.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| SharedString::from(*p)).collect())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_icon_is_packed_into_the_app() {
        for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons")).unwrap() {
            let name = format!("icons/{}", file.unwrap().file_name().into_string().unwrap());
            assert!(super::ASSETS.iter().any(|(packed, _)| *packed == name), "{name} would be blank");
        }
    }
}
