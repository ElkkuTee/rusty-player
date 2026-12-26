use gpui::Rgba;

const SIDE: u32 = 24;
const DARKEST: f32 = 0.2;
const BRIGHTEST: f32 = 0.55;
const GREY_WEIGHT: f32 = 0.05;

pub fn of(bytes: &[u8]) -> Option<Rgba> {
    let picture = image::load_from_memory(bytes).ok()?.thumbnail_exact(SIDE, SIDE).to_rgb8();
    Some(blend(picture.pixels().map(|p| p.0)))
}

fn brightest(c: [f32; 3]) -> f32 {
    c.into_iter().fold(0., f32::max)
}

fn blend(pixels: impl Iterator<Item = [u8; 3]>) -> Rgba {
    let (mut sum, mut total) = ([0f32; 3], 0f32);
    for pixel in pixels {
        let c = pixel.map(|v| f32::from(v) / 255.);
        let weight = GREY_WEIGHT + brightest(c) - c.into_iter().fold(1., f32::min);
        for (s, v) in sum.iter_mut().zip(c) {
            *s += v * weight;
        }
        total += weight;
    }
    let mean = sum.map(|s| s / total.max(f32::EPSILON));
    let top = brightest(mean);
    let [r, g, b] = if top <= f32::EPSILON { [DARKEST; 3] } else { mean.map(|v| v * top.clamp(DARKEST, BRIGHTEST) / top) };
    Rgba { r, g, b, a: 1. }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vivid_colour_outweighs_the_grey_around_it() {
        let c = blend(std::iter::repeat_n([128, 128, 128], 80).chain(std::iter::repeat_n([200, 20, 20], 20)));
        assert!(c.r > 1.5 * c.g && c.r > 1.5 * c.b, "{c:?}");
    }

    #[test]
    fn every_cover_gives_a_tint_white_text_reads_on() {
        for pixel in [[0, 0, 0], [3, 0, 0], [255, 255, 255], [255, 240, 0]] {
            let c = blend(std::iter::once(pixel));
            let top = brightest([c.r, c.g, c.b]);
            assert!((DARKEST - 1e-3..=BRIGHTEST + 1e-3).contains(&top), "{pixel:?} {c:?}");
        }
    }

    #[test]
    fn a_broken_picture_gives_no_tint() {
        assert!(of(b"not a picture").is_none());
    }
}
