use std::f32::consts::{PI, TAU};

pub const RATE: usize = 48_000;
pub const BANDS: [f32; 10] = [31., 62., 125., 250., 500., 1000., 2000., 4000., 8000., 16_000.];
pub const EQ_MAX: f32 = 12.;
pub const BARS: usize = 40;

const SR: f32 = RATE as f32;

pub type Curve = [f32; BANDS.len()];
pub(super) type Frame = [f32; 2];

pub fn hz_word(hz: f32) -> String {
    if hz >= 1000. { format!("{}k", hz / 1000.) } else { hz.to_string() }
}

struct Glide {
    now: f32,
    rate: f32,
}

impl Glide {
    fn new(now: f32, ms: f32) -> Self {
        Self { now, rate: 1. - (-1000. / (ms * SR)).exp() }
    }

    fn to(&mut self, target: f32) -> f32 {
        let next = self.now + (target - self.now) * self.rate;
        let arrived = next == self.now || (next - target).abs() < 1e-4;
        self.now = if arrived { target } else { next };
        self.now
    }
}

#[derive(Clone, Copy, Default)]
struct Band {
    a: [f32; 3],
    k: f32,
    s: [f32; 2],
}

impl Band {
    fn new(hz: f32, q: f32) -> Self {
        let g = (PI * hz / SR).tan();
        let k = 1. / q;
        let a1 = 1. / (1. + g * (g + k));
        Self { a: [a1, g * a1, g * g * a1], k, s: [0.; 2] }
    }

    fn level(&mut self, x: f32) -> f32 {
        let [a1, a2, a3] = self.a;
        let v = x - self.s[1];
        let band = a1 * self.s[0] + a2 * v;
        let low = self.s[1] + a2 * self.s[0] + a3 * v;
        self.s = [2. * band - self.s[0], 2. * low - self.s[1]];
        (band * self.k).abs()
    }
}

#[derive(Clone, Copy, Default)]
struct Bell {
    c: [f32; 5],
    s: [Frame; 2],
}

impl Bell {
    fn tune(&mut self, hz: f32, db: f32) {
        let (a, w) = (10f32.powf(db / 40.), TAU * hz / SR);
        let alpha = w.sin() / 2.;
        let a0 = 1. + alpha / a;
        self.c = [(1. + alpha * a) / a0, -2. * w.cos() / a0, (1. - alpha * a) / a0, -2. * w.cos() / a0, (1. - alpha / a) / a0];
    }

    fn run(&mut self, x: Frame) -> Frame {
        let c = self.c;
        std::array::from_fn(|ch| {
            let y = c[0] * x[ch] + self.s[0][ch];
            self.s[0][ch] = c[1] * x[ch] - c[3] * y + self.s[1][ch];
            self.s[1][ch] = c[2] * x[ch] - c[4] * y;
            y
        })
    }
}

pub struct Rack {
    eq: [(Bell, Glide); BANDS.len()],
    limit: f32,
    bars: [(Band, f32); BARS],
    pub draws: bool,
}

fn bar_hz(i: usize) -> f32 {
    45. * (14_000f32 / 45.).powf(i as f32 / (BARS - 1) as f32)
}

impl Rack {
    pub fn new() -> Self {
        Self {
            eq: std::array::from_fn(|_| (Bell::default(), Glide::new(0., 30.))),
            limit: 1.,
            bars: std::array::from_fn(|i| (Band::new(bar_hz(i), 6.), 0.)),
            draws: true,
        }
    }

    pub fn bars(&self) -> [f32; BARS] {
        self.bars.map(|(_, level)| ((20. * (level + 1e-6).log10() + 54.) / 48.).clamp(0., 1.))
    }

    pub fn run(&mut self, x: Frame, curve: &Curve) -> Frame {
        let mut y = x;
        for ((bell, glide), (hz, want)) in self.eq.iter_mut().zip(BANDS.iter().zip(curve)) {
            let before = glide.now;
            let db = glide.to(*want);
            if db == 0. {
                bell.s = Default::default();
                continue;
            }
            if db != before {
                bell.tune(*hz, db);
            }
            y = bell.run(y);
        }
        self.finish(y)
    }

    fn finish(&mut self, x: Frame) -> Frame {
        const CEILING: f32 = 0.98;
        let peak = x[0].abs().max(x[1].abs());
        let want = if peak > 1. { CEILING / peak } else { 1. };
        self.limit = if want < self.limit { want } else { (self.limit + (1. - self.limit) * 0.0002).min(1.) };
        if self.limit > 0.999 {
            self.limit = 1.;
        }
        let y = x.map(|v| if v.is_finite() { (v * self.limit).clamp(-1., 1.) } else { 0. });
        if !self.draws {
            return y;
        }
        let mono = (y[0] + y[1]) / 2.;
        for (filter, level) in &mut self.bars {
            let band = filter.level(mono);
            *level = if band > *level { *level + (band - *level) * 0.02 } else { *level * 0.9998 };
        }
        y
    }
}

#[cfg(test)]
fn core_share(seconds: f32, mut run: impl FnMut()) -> f32 {
    let mut once = || {
        let t = std::time::Instant::now();
        run();
        t.elapsed().as_secs_f32() / seconds
    };
    (0..5).map(|_| once()).fold(f32::MAX, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, seconds: f32) -> Vec<Frame> {
        (0..(seconds * SR) as usize).map(|n| [(TAU * hz * n as f32 / SR).sin() * 0.4; 2]).collect()
    }

    fn play(rack: &mut Rack, sound: &[Frame], curve: &Curve) -> Vec<Frame> {
        sound.iter().map(|x| rack.run(*x, curve)).collect()
    }

    fn level(sound: &[Frame]) -> f32 {
        let half = &sound[sound.len() / 2..];
        (half.iter().map(|x| x[0] * x[0]).sum::<f32>() / half.len() as f32).sqrt()
    }

    fn change_db(hz: f32, curve: &Curve) -> f32 {
        let sound = tone(hz, 1.);
        20. * (level(&play(&mut Rack::new(), &sound, curve)) / level(&sound)).log10()
    }

    #[test]
    fn a_flat_curve_leaves_the_sound_untouched() {
        let sound = tone(700., 0.5);
        assert_eq!(play(&mut Rack::new(), &sound, &Curve::default()), sound);
    }

    #[test]
    fn a_curve_leaves_no_trace_once_it_is_flat_again() {
        let mut rack = Rack::new();
        play(&mut rack, &tone(300., 0.5), &[6.; BANDS.len()]);
        play(&mut rack, &vec![[0.; 2]; 2 * RATE], &Curve::default());
        let sound = tone(700., 0.2);
        assert!(play(&mut rack, &sound, &Curve::default()) == sound);
    }

    #[test]
    fn each_equalizer_band_reaches_its_level() {
        for (i, hz) in BANDS.into_iter().enumerate() {
            for db in [-12., 6.] {
                let mut curve = Curve::default();
                curve[i] = db;
                assert!((change_db(hz, &curve) - db).abs() < 0.5, "{hz} Hz at {db} dB");
            }
        }
    }

    #[test]
    fn the_loudest_curve_stays_inside_the_limit() {
        let loud: Vec<Frame> = tone(80., 3.).iter().map(|x| [x[0] * 2.5, -x[1] * 2.5]).collect();
        let out = play(&mut Rack::new(), &loud, &[EQ_MAX; BANDS.len()]);
        assert!(out.iter().flatten().all(|v| v.is_finite() && v.abs() <= 1.));
        let mut rack = Rack::new();
        rack.run([f32::NAN; 2], &Curve::default());
        assert!(rack.run([0.1; 2], &Curve::default())[0].is_finite());
    }

    #[test]
    fn the_bars_follow_the_pitch() {
        let mut rack = Rack::new();
        play(&mut rack, &tone(1000., 0.5), &Curve::default());
        let bars = rack.bars();
        let tallest = (0..BARS).max_by(|a, b| bars[*a].total_cmp(&bars[*b])).unwrap();
        assert!((bar_hz(tallest) / 1000.).log2().abs() < 0.3, "{} Hz", bar_hz(tallest));
    }

    #[test]
    fn the_rack_is_far_faster_than_the_music() {
        let sound = tone(200., 2.);
        let share = core_share(2., || drop(play(&mut Rack::new(), &sound, &[3.; BANDS.len()])));
        println!("the rack uses {:.1} % of one core", share * 100.);
        assert!(share < 0.8);
    }
}
