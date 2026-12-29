use std::path::Path;

use lofty::file::{AudioFile as _, TaggedFileExt as _};
use lofty::picture::PictureType;
use lofty::tag::{Accessor as _, Tag};
use sha2::{Digest as _, Sha256};

use super::{COVER, Song};

const COVER_SIDE: u32 = 640;

/// Covers can be huge, so a small copy is kept. Songs of one album share it.
fn keep_cover(tag: &Tag, dir: &Path) -> Option<String> {
    let pictures = tag.pictures();
    let picture = pictures.iter().find(|p| p.pic_type() == PictureType::CoverFront).or(pictures.first())?;
    let name: String = Sha256::digest(picture.data())[..12].iter().map(|b| format!("{b:02x}")).collect();
    let to = dir.join(format!("{name}.jpg"));
    if !to.is_file() {
        let image = image::load_from_memory(picture.data()).ok()?;
        let small = if image.width().max(image.height()) > COVER_SIDE { image.thumbnail(COVER_SIDE, COVER_SIDE) } else { image };
        std::fs::create_dir_all(dir).ok()?;
        small.into_rgb8().save(&to).ok()?;
    }
    Some(format!("{COVER}{name}"))
}

fn text(found: Option<std::borrow::Cow<'_, str>>) -> String {
    found.map(|t| t.trim().to_owned()).unwrap_or_default()
}

/// "03 - Ada - Blue.mp3" without tags is still "Blue" by "Ada".
fn from_name(stem: &str) -> (String, String) {
    let rest = stem.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['.', ' ', '-', '_']);
    let stem = if rest.is_empty() { stem } else { rest };
    match stem.split_once(" - ") {
        Some((artist, name)) if !artist.trim().is_empty() && !name.trim().is_empty() => (name.trim().into(), artist.trim().into()),
        _ => (stem.trim().into(), String::new()),
    }
}

pub fn read(path: &Path, covers: Option<&Path>) -> Option<Song> {
    let file = lofty::probe::Probe::open(path).ok()?.guess_file_type().ok()?.read().ok()?;
    let tag = file.primary_tag().or(file.first_tag());
    let (name, artist) = from_name(&path.file_stem()?.to_string_lossy());
    let mut song = Song { duration_ms: file.properties().duration().as_millis() as u64, ..Default::default() };
    if let Some(tag) = tag {
        (song.name, song.artist, song.album) = (text(tag.title()), text(tag.artist()), text(tag.album()));
        song.number = tag.disk().unwrap_or(1).saturating_sub(1) * 1000 + tag.track().unwrap_or(0);
        song.cover = covers.and_then(|dir| keep_cover(tag, dir));
    }
    if song.name.is_empty() {
        song.name = name;
        if song.artist.is_empty() {
            song.artist = artist;
        }
    }
    (song.duration_ms > 0).then_some(song)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A mono 16-bit WAV file.
    pub fn tone(seconds: f32, hz: f32) -> Vec<u8> {
        const RATE: u32 = 8000;
        let sound: Vec<u8> = (0..(seconds * RATE as f32) as u32)
            .flat_map(|n| (((n as f32 * hz * std::f32::consts::TAU / RATE as f32).sin() * 8000.) as i16).to_le_bytes())
            .collect();
        let mut file = b"RIFF".to_vec();
        file.extend((36 + sound.len() as u32).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(RATE.to_le_bytes());
        file.extend((RATE * 2).to_le_bytes());
        file.extend(2u16.to_le_bytes());
        file.extend(16u16.to_le_bytes());
        file.extend(b"data");
        file.extend((sound.len() as u32).to_le_bytes());
        file.extend(sound);
        file
    }

    #[test]
    fn a_file_name_gives_the_song_when_there_are_no_tags() {
        let own = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(from_name("03 - Ada - Blue"), own("Blue", "Ada"));
        assert_eq!(from_name("Blue"), own("Blue", ""));
        assert_eq!(from_name("1999"), own("1999", ""));
    }

    #[test]
    fn tags_and_a_small_cover_are_read_back() {
        use lofty::config::WriteOptions;
        use lofty::picture::{MimeType, Picture};
        use lofty::tag::{TagExt as _, TagType};
        let dir = std::env::temp_dir().join(format!("rusty-player-tags-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.wav");
        std::fs::write(&path, tone(0.5, 440.)).unwrap();
        let mut picture = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(1600, 1600, image::Rgb([200, 80, 40])).write_to(&mut picture, image::ImageFormat::Png).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("Blue".into());
        tag.set_artist("Ada".into());
        tag.set_album("Colours".into());
        tag.set_track(4);
        tag.push_picture(Picture::unchecked(picture.into_inner()).pic_type(PictureType::CoverFront).mime_type(MimeType::Png).build());
        tag.save_to_path(&path, WriteOptions::default()).unwrap();
        let song = read(&path, Some(&dir)).unwrap();
        assert_eq!((song.name.as_str(), song.artist.as_str(), song.album.as_str(), song.number, song.duration_ms), ("Blue", "Ada", "Colours", 4, 500));
        let cover = dir.join(format!("{}.jpg", song.cover.unwrap().strip_prefix(COVER).unwrap()));
        assert_eq!(image::image_dimensions(cover).unwrap(), (COVER_SIDE, COVER_SIDE));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
