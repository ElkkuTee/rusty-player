use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{Image, Rgba};
use image::codecs::{gif::GifDecoder, webp::WebPDecoder};
use image::imageops::{self, FilterType};
use image::{AnimationDecoder, DynamicImage, ImageFormat, ImageReader, RgbaImage};

const MOST_BYTES: usize = 64 * 1024 * 1024;
const MOST_FRAMES: usize = 600;
const LEAST_DELAY: f32 = 0.02;
const USUAL_DELAY: f32 = 0.1;
const COVER_SIDE: u32 = 96;
const COVER_BLUR: f32 = 7.;
const COVER_DIM: f32 = 0.58;
const COVER_DIM_LIGHT: f32 = 0.74;
pub(super) const MOST_FILE: u64 = 60 * 1024 * 1024;

#[derive(Clone, Debug)]
enum From {
    Cover(Arc<Image>, Rgba),
    File(PathBuf),
}

#[derive(Clone, Debug)]
pub(super) struct Source {
    key: String,
    from: From,
    blur: f32,
}

impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.blur == other.blur
    }
}

impl Source {
    pub(super) fn cover(url: &str, image: Arc<Image>, dimmed: Rgba) -> Self {
        Self { key: url.to_owned(), from: From::Cover(image, dimmed), blur: 0. }
    }

    pub(super) fn file(path: PathBuf, stamp: u64, blur: f32) -> Self {
        Self { key: format!("file {stamp}"), from: From::File(path), blur }
    }

    pub(super) fn sways(&self) -> bool {
        matches!(self.from, From::Cover(..))
    }
}

pub(super) enum Loaded {
    Nothing,
    Still(RgbaImage),
    Frames(Vec<RgbaImage>, Vec<f32>),
}

fn fit(picture: &RgbaImage, width: u32, height: u32, filter: FilterType) -> RgbaImage {
    let (w, h) = (picture.width().max(1) as f32, picture.height().max(1) as f32);
    let scale = (width as f32 / w).max(height as f32 / h);
    let (cut_w, cut_h) = ((width as f32 / scale).round().clamp(1., w) as u32, (height as f32 / scale).round().clamp(1., h) as u32);
    let cut = imageops::crop_imm(picture, (picture.width() - cut_w) / 2, (picture.height() - cut_h) / 2, cut_w, cut_h).to_image();
    if (cut.width(), cut.height()) == (width, height) { cut } else { imageops::resize(&cut, width, height, filter) }
}

fn finish(mut sheet: RgbaImage) -> RgbaImage {
    for p in sheet.pixels_mut() {
        p.0.swap(0, 2);
        p.0[3] = 255;
    }
    sheet
}

fn blurred(sheet: RgbaImage, blur: f32) -> RgbaImage {
    if blur < 0.5 { sheet } else { imageops::fast_blur(&sheet, blur) }
}

fn cover_wash(bytes: &[u8], width: u32, height: u32, low: Rgba) -> Option<RgbaImage> {
    let picture = image::load_from_memory(bytes).ok()?.to_rgba8();
    let tall = (COVER_SIDE * height / width.max(1)).max(8);
    let small = blurred(fit(&picture, COVER_SIDE, tall, FilterType::Triangle), COVER_BLUR);
    let dim = if low.r + low.g + low.b > 1.5 { COVER_DIM_LIGHT } else { COVER_DIM };
    let mut large = imageops::resize(&small, (width / 3).max(8), (height / 3).max(8), FilterType::CatmullRom);
    for p in large.pixels_mut() {
        for (channel, over) in p.0.iter_mut().zip([low.r, low.g, low.b]) {
            *channel = (f32::from(*channel) * (1. - dim) + over * 255. * dim).round() as u8;
        }
    }
    Some(finish(large))
}

fn animation(bytes: &[u8]) -> Option<image::Frames<'_>> {
    match image::guess_format(bytes).ok()? {
        ImageFormat::Gif => Some(GifDecoder::new(Cursor::new(bytes)).ok()?.into_frames()),
        ImageFormat::WebP => WebPDecoder::new(Cursor::new(bytes)).ok().filter(WebPDecoder::has_animation).map(AnimationDecoder::into_frames),
        _ => None,
    }
}

pub(super) fn moves(bytes: &[u8]) -> bool {
    animation(bytes).is_some_and(|frames| frames.take(2).filter(Result::is_ok).count() == 2)
}

pub(super) fn can_open(bytes: &[u8]) -> bool {
    let sized = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
    sized.is_some_and(|(w, h)| w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 120_000_000)
}

fn weight(frames: &[RgbaImage]) -> usize {
    frames.iter().map(|f| f.as_raw().len()).sum()
}

fn film(bytes: &[u8], width: u32, height: u32, blur: f32, most: usize) -> Option<Loaded> {
    let (mut sheets, mut ends, mut end) = (Vec::<RgbaImage>::new(), Vec::new(), 0.);
    let mut size = None;
    for frame in animation(bytes)?.take(MOST_FRAMES).map_while(Result::ok) {
        let (part, whole) = frame.delay().numer_denom_ms();
        let wait = part as f32 / whole.max(1) as f32 / 1000.;
        let picture = frame.into_buffer();
        let (w, h) = *size.get_or_insert_with(|| {
            let least = (picture.width() as f32 / width as f32).max(picture.height() as f32 / height as f32).min(1.);
            (((width as f32 * least) as u32).max(8), ((height as f32 * least) as u32).max(8))
        });
        sheets.push(finish(blurred(fit(&picture, w, h, FilterType::Triangle), blur * w as f32 / width as f32)));
        end += if wait < LEAST_DELAY { USUAL_DELAY } else { wait };
        ends.push(end);
        if weight(&sheets) > most {
            let (w, h) = ((w * 7 / 10).max(8), (h * 7 / 10).max(8));
            size = Some((w, h));
            sheets.iter_mut().for_each(|s| *s = imageops::resize(s, w, h, FilterType::Triangle));
        }
    }
    (sheets.len() > 1).then_some(Loaded::Frames(sheets, ends))
}

fn upright(bytes: &[u8]) -> Option<DynamicImage> {
    use image::ImageDecoder;
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        picture.apply_orientation(turned);
    }
    Some(picture)
}

pub(super) fn load(source: &Source, width: u32, height: u32) -> Loaded {
    match &source.from {
        From::Cover(image, low) => cover_wash(&image.bytes, width, height, *low).map_or(Loaded::Nothing, Loaded::Still),
        From::File(path) => {
            let Ok(bytes) = std::fs::read(path) else { return Loaded::Nothing };
            let still = || upright(&bytes).map(|p| Loaded::Still(finish(blurred(fit(&p.to_rgba8(), width, height, FilterType::Triangle), source.blur))));
            film(&bytes, width, height, source.blur, MOST_BYTES).or_else(still).unwrap_or(Loaded::Nothing)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, Rgba as Pixel};

    fn gif(frames: usize, width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = GifEncoder::new(&mut bytes);
        let shades = (0..frames).map(|i| Frame::from_parts(RgbaImage::from_pixel(width, height, Pixel([(i * 60) as u8, 0, 200, 255])), 0, 0, Delay::from_numer_denom_ms(50, 1)));
        encoder.encode_frames(shades).unwrap();
        drop(encoder);
        bytes
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let sheet = RgbaImage::from_fn(width, height, |x, _| if x < width / 2 { Pixel([255, 0, 0, 255]) } else { Pixel([0, 0, 255, 255]) });
        let mut bytes = Cursor::new(Vec::new());
        sheet.write_to(&mut bytes, ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    fn saved(name: &str, bytes: &[u8]) -> Source {
        let path = std::env::temp_dir().join(format!("rusty-player-test-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        Source::file(path, 1, 0.)
    }

    #[test]
    fn a_picture_fills_the_window_without_stretching() {
        let source = saved("still", &png(400, 100));
        let Loaded::Still(sheet) = load(&source, 100, 100) else { panic!("not a still picture") };
        assert_eq!((sheet.width(), sheet.height()), (100, 100));
        assert_eq!((sheet.get_pixel(2, 50).0, sheet.get_pixel(97, 50).0), ([0, 0, 255, 255], [255, 0, 0, 255]), "blue comes first");
        assert!(can_open(&png(4, 4)) && !can_open(b"nothing to see") && !moves(&png(4, 4)));
    }

    #[test]
    fn a_gif_plays_at_its_own_speed() {
        let bytes = gif(4, 64, 40);
        assert!(moves(&bytes) && can_open(&bytes) && !moves(&gif(1, 8, 8)));
        let Loaded::Frames(sheets, ends) = load(&saved("film", &bytes), 320, 200) else { panic!("not a film") };
        assert_eq!((sheets.len(), sheets[0].width(), sheets[0].height()), (4, 64, 40), "never larger than it was");
        assert!((ends[3] - 0.2).abs() < 0.01, "{ends:?}");
    }

    #[test]
    fn a_long_film_stays_within_its_memory() {
        let Loaded::Frames(sheets, ends) = film(&gif(30, 120, 80), 120, 80, 0., 600_000).unwrap() else { panic!("not a film") };
        assert_eq!((sheets.len(), ends.len()), (30, 30));
        assert!(weight(&sheets) <= 600_000 && sheets[0].width() > 40, "{}", weight(&sheets));
        assert!(sheets.iter().all(|s| s.dimensions() == sheets[0].dimensions()));
    }

    #[test]
    fn a_missing_or_broken_picture_is_nothing() {
        assert!(matches!(load(&Source::file("nowhere".into(), 1, 0.), 50, 50), Loaded::Nothing));
        assert!(matches!(load(&saved("broken", b"GIF89a but no"), 50, 50), Loaded::Nothing));
    }

    #[test]
    fn a_cover_becomes_a_dim_wash() {
        let image = Arc::new(Image::from_bytes(gpui::ImageFormat::Png, png(64, 64)));
        let source = Source::cover("u", image, gpui::rgb(0x070b16));
        let Loaded::Still(sheet) = load(&source, 300, 180) else { panic!("no wash") };
        assert!(sheet.pixels().all(|p| p.0[..3].iter().all(|&c| c < 130)), "words stay readable on it");
        assert!(sheet.get_pixel(4, 30).0[2] > sheet.get_pixel(4, 30).0[0], "it keeps the cover's colours");
    }
}
