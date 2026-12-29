use std::fs::File;
use std::io::BufReader;
use std::num::NonZero;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow};
use rodio::source::{EmptyCallback, SeekError, UniformSourceIterator};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Source};

use super::line::Line;
use super::{Shelf, Song};
use crate::effects;
use crate::effects::dsp::{BARS, Curve, RATE, Rack};
use crate::player::{Command, Event, Options, PlaybackState, Position, QueueEntry, Status};

const SHOWN_NEXT: usize = 30;
/// A silent output is given back, so the computer can sleep and a new speaker is picked up.
const IDLE: Duration = Duration::from_secs(20);
const LOOK: Duration = Duration::from_millis(250);
/// A phone may sleep longer between two bites of sound.
const CALM: rodio::cpal::BufferSize = rodio::cpal::BufferSize::Fixed(RATE as u32 / 10);
const BARS_EVERY: usize = RATE / 60;
/// How often the volume moves while one song fades into the next.
const STEP: Duration = Duration::from_millis(30);

static FADE: AtomicU8 = AtomicU8::new(0);

/// For so many seconds the end of a song and the start of the next one sound together. 0 turns it off.
pub fn fade(seconds: u8) {
    FADE.store(seconds, Ordering::Relaxed);
}

/// Whether the next song should come in now. A short song would be nothing but fading, so it plays to its end.
fn fades_now(at: Duration, long: Duration, fade: Duration) -> bool {
    !fade.is_zero() && long >= fade * 4 && at < long && long - at <= fade
}

/// How loud the new and the old song are on the way. Together they sound equally loud all the time.
fn levels(part: f32) -> (f32, f32) {
    let turn = part.clamp(0., 1.) * std::f32::consts::FRAC_PI_2;
    (turn.sin(), turn.cos())
}

/// The song that is on its way out.
struct Leaving {
    sound: rodio::Player,
    long: Duration,
}

pub enum Order {
    Play { songs: Vec<Song>, first: String },
    /// The same songs in a new order, while one of them plays.
    Reorder(Vec<Song>),
    Do(Command),
    Forget(Vec<String>),
    Ended(u64),
    Broken(u64),
}

/// Runs the equalizer over the sound and feeds the bars that dance to it.
struct Shaped<S> {
    sound: S,
    rack: Box<Rack>,
    curve: Curve,
    held: Option<f32>,
    since: usize,
}

impl<S: Source> Shaped<S> {
    fn new(sound: S) -> Self {
        Self { sound, rack: Box::new(Rack::new()), curve: effects::curve(), held: None, since: 0 }
    }
}

impl<S: Source> Iterator for Shaped<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.held.take() {
            return Some(right);
        }
        let left = self.sound.next()?;
        let right = self.sound.next().unwrap_or(left);
        self.since += 1;
        if self.since >= BARS_EVERY {
            self.since = 0;
            self.curve = effects::curve();
            self.rack.draws = effects::watched();
            if self.rack.draws {
                effects::show(self.rack.bars());
            }
        }
        let [left, right] = self.rack.run([left, right], &self.curve);
        self.held = Some(right);
        Some(left)
    }
}

impl<S: Source> Source for Shaped<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.sound.channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.sound.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.sound.total_duration()
    }

    fn try_seek(&mut self, to: Duration) -> Result<(), SeekError> {
        self.held = None;
        self.sound.try_seek(to)
    }
}

fn open(song: &Song) -> Result<impl Source + Send + 'static> {
    let file = File::open(&song.path).with_context(|| format!("{} is not where it was", song.name))?;
    let size = file.metadata()?.len();
    let kind = song.path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let decoder = Decoder::builder()
        .with_data(BufReader::with_capacity(256 * 1024, file))
        .with_byte_len(size)
        .with_hint(&kind)
        .with_seekable(true)
        .build()
        .map_err(|e| anyhow!("{} could not be played: {e}", song.name))?;
    let (two, rate) = (NonZero::new(2).expect("two"), NonZero::new(RATE as u32).expect("rate"));
    Ok(Shaped::new(UniformSourceIterator::new(decoder, two, rate)))
}

struct Deck {
    line: Line,
    out: Option<MixerDeviceSink>,
    sound: Option<rodio::Player>,
    leaving: Option<Leaving>,
    /// Every song gets a number, so news about an earlier one changes nothing.
    turn: u64,
    quiet_since: Option<Instant>,
    playing: bool,
    volume: u8,
    orders: Sender<Order>,
    shelf: Shelf,
    tell: async_channel::Sender<Event>,
}

/// Loudness is heard in steps, not in a straight line.
fn gain(volume: u8) -> f32 {
    (f32::from(volume.min(100)) / 100.).powi(2)
}

impl Deck {
    fn send(&self, event: Event) {
        let _ = self.tell.try_send(event);
    }

    fn position(&self) -> Position {
        let ms = self.sound.as_ref().map_or(0., |s| s.get_pos().as_secs_f64() * 1000.);
        Position { position_ms: ms, timestamp_ms: crate::now_ms(), speed: if self.playing { 1. } else { 0. } }
    }

    fn tell_state(&self) {
        let item = self.line.now().map(Song::entity);
        let status = match (&item, self.playing) {
            (None, _) => Status::Idle,
            (_, true) => Status::Playing,
            _ => Status::Paused,
        };
        self.send(Event::PlaybackState(PlaybackState {
            status,
            item,
            context: None,
            position: self.position(),
            volume: f64::from(self.volume),
            is_active: true,
            options: Options { shuffle: false, repeat: self.line.repeat },
        }));
        self.show_outside();
        self.tell_queue();
    }

    /// Android keeps the music playing in the background only while its own controls show it.
    #[cfg(target_os = "android")]
    fn show_outside(&self) {
        crate::web_player::show_file(self.line.now().map(|s| crate::phone::Showing {
            title: &s.name,
            artist: &s.artist,
            cover: s.cover.as_deref().and_then(super::cover_path),
            long_ms: s.duration_ms,
            at_ms: self.position().position_ms as u64,
            playing: self.playing,
            web: false,
        }));
    }

    #[cfg(not(target_os = "android"))]
    fn show_outside(&self) {}

    fn tell_queue(&self) {
        let entry = |(asked, song): (bool, &Song)| QueueEntry { uid: song.uri.clone(), source: if asked { "queue" } else { "context" }.into(), item: song.entity() };
        self.send(Event::QueueChanged { upcoming: self.line.upcoming(SHOWN_NEXT).into_iter().map(entry).collect() });
    }

    fn output(&mut self) -> Result<&MixerDeviceSink> {
        if self.out.is_none() {
            let (turn, orders) = (self.turn, self.orders.clone());
            let mut out = DeviceSinkBuilder::from_default_device()
                .map(|b| if crate::MOBILE { b.with_buffer_size(CALM) } else { b })
                .map(|b| b.with_error_callback(move |_| drop(orders.send(Order::Broken(turn)))))
                .and_then(DeviceSinkBuilder::open_stream)
                .or_else(|_| DeviceSinkBuilder::open_default_sink())
                .map_err(|e| anyhow!("No speaker or headphones to play on: {e}"))?;
            out.log_on_drop(false);
            self.out = Some(out);
        }
        self.out.as_ref().context("no output")
    }

    fn load(&mut self, from: Duration) -> Result<()> {
        self.sound = None;
        self.turn += 1;
        let song = self.line.now().cloned().context("Nothing to play")?;
        let source = open(&song)?;
        let sound = rodio::Player::connect_new(self.output()?.mixer());
        sound.set_volume(if self.leaving.is_some() { 0. } else { gain(self.volume) });
        if !self.playing {
            sound.pause();
        }
        sound.append(source);
        if !from.is_zero() {
            let _ = sound.try_seek(from);
        }
        let (turn, orders) = (self.turn, self.orders.clone());
        sound.append(EmptyCallback::new(Box::new(move || drop(orders.send(Order::Ended(turn))))));
        self.sound = Some(sound);
        Ok(())
    }

    /// Plays the song the line points at. Songs that cannot be played are passed over, once around at most.
    fn start(&mut self) {
        self.leaving = None;
        self.begin();
    }

    fn begin(&mut self) {
        let mut first_trouble = None;
        for _ in 0..=SHOWN_NEXT {
            match self.load(Duration::ZERO) {
                Ok(()) => break,
                Err(e) => {
                    first_trouble.get_or_insert(e.to_string());
                    if self.out.is_none() || !self.line.next(false) {
                        self.playing = false;
                        break;
                    }
                }
            }
        }
        if self.sound.is_none() {
            self.leaving = None;
        }
        if let Some(message) = first_trouble {
            self.send(Event::Error { message });
        }
        self.tell_state();
    }

    /// Begins the next song while this one still plays, and turns one up and the other down.
    fn blend(&mut self) {
        let Some(sound) = &self.sound else { return };
        if let Some(old) = &self.leaving {
            let part = sound.get_pos().as_secs_f32() / old.long.as_secs_f32();
            let (new, before) = levels(part);
            sound.set_volume(gain(self.volume) * new);
            old.sound.set_volume(gain(self.volume) * before);
            if part >= 1. {
                self.leaving = None;
            }
            return;
        }
        let fade = Duration::from_secs(FADE.load(Ordering::Relaxed).into());
        let long = Duration::from_millis(self.line.now().map_or(0, |s| s.duration_ms));
        if self.playing && fades_now(sound.get_pos(), long, fade) && self.line.goes_on() && self.line.next(true) {
            self.leaving = self.sound.take().map(|sound| Leaving { sound, long: fade });
            self.begin();
        }
    }

    fn end_blend(&mut self) {
        if self.leaving.take().is_some()
            && let Some(sound) = &self.sound
        {
            sound.set_volume(gain(self.volume));
        }
    }

    fn stop(&mut self) {
        (self.sound, self.leaving, self.playing) = (None, None, false);
        effects::show([0.; BARS]);
    }

    fn set_playing(&mut self, on: bool) {
        self.playing = on && self.line.now().is_some();
        if let Some(old) = &self.leaving {
            if self.playing { old.sound.play() } else { old.sound.pause() }
        }
        match &self.sound {
            Some(sound) if self.playing => sound.play(),
            Some(sound) => {
                sound.pause();
                effects::show([0.; BARS]);
            }
            None if self.playing => return self.start(),
            None => {}
        }
        self.tell_state();
    }

    fn advance(&mut self, by_itself: bool) {
        if self.line.next(by_itself) {
            self.playing = true;
            self.start();
        } else {
            self.stop();
            self.tell_state();
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Play { .. } => self.set_playing(true),
            Command::Pause => self.set_playing(false),
            Command::SkipNext => self.advance(false),
            Command::SkipPrev => {
                self.line.back(self.position().position_ms);
                self.start();
            }
            Command::AddToQueue { uri } => {
                if let Some(song) = self.shelf.songs().into_iter().find(|s| s.uri == uri) {
                    self.line.ask(song);
                    self.tell_queue();
                }
            }
            Command::Seek { position_ms } => {
                self.end_blend();
                if let Some(sound) = &self.sound {
                    let _ = sound.try_seek(Duration::from_millis(position_ms));
                }
                self.send(Event::PositionSync { position: self.position() });
                self.show_outside();
            }
            Command::SetVolume { volume } => {
                self.volume = volume;
                if let Some(sound) = self.sound.as_ref().filter(|_| self.leaving.is_none()) {
                    sound.set_volume(gain(volume));
                }
            }
            Command::SetRepeatContext { enabled } => self.repeat(enabled, crate::player::Repeat::Context),
            Command::SetRepeatTrack { enabled } => self.repeat(enabled, crate::player::Repeat::Track),
            Command::GetState | Command::GetQueue { .. } => self.tell_state(),
            // The app mixes the songs itself and sends them in the right order.
            Command::Activate | Command::SetShuffle { .. } => {}
        }
    }

    fn repeat(&mut self, on: bool, kind: crate::player::Repeat) {
        if on {
            self.line.repeat = kind;
        } else if self.line.repeat == kind {
            self.line.repeat = crate::player::Repeat::Off;
        }
    }

    fn take(&mut self, order: Order) {
        match order {
            Order::Play { songs, first } => {
                self.line.set(songs, &first);
                self.playing = true;
                self.start();
            }
            Order::Reorder(songs) => {
                self.line.reorder(songs);
                self.tell_queue();
            }
            Order::Do(command) => self.command(command),
            Order::Forget(uris) => {
                let before = self.line.now().map(|s| s.uri.clone());
                self.line.forget(&uris);
                if before.is_some_and(|b| uris.contains(&b)) {
                    self.stop();
                }
                self.tell_state();
            }
            Order::Ended(turn) if turn == self.turn && self.sound.is_some() => self.advance(true),
            Order::Ended(_) => {}
            // The headphones were pulled out or the speaker changed: go on from the same place on the new one.
            Order::Broken(turn) if turn <= self.turn && self.out.is_some() => {
                let at = self.sound.as_ref().map(|s| s.get_pos()).unwrap_or_default();
                (self.sound, self.leaving, self.out) = (None, None, None);
                if self.line.now().is_some() {
                    if let Err(e) = self.load(at) {
                        self.stop();
                        self.send(Event::Error { message: e.to_string() });
                    }
                    self.tell_state();
                }
            }
            Order::Broken(_) => {}
        }
    }

    fn rest(&mut self) {
        if self.playing {
            self.quiet_since = None;
        } else if self.out.is_some() && self.quiet_since.get_or_insert_with(Instant::now).elapsed() >= IDLE {
            self.quiet_since = None;
            // A paused song keeps its place and is opened again when it plays on.
            if self.sound.is_none() {
                self.out = None;
            }
        }
    }

    fn run(mut self, orders: Receiver<Order>) {
        loop {
            let wait = if self.leaving.is_some() && self.playing { STEP } else if self.out.is_some() { LOOK } else { Duration::from_secs(3600) };
            match orders.recv_timeout(wait) {
                Ok(order) => self.take(order),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.blend();
            self.rest();
        }
    }
}

pub fn spawn(shelf: Shelf, volume: u8, tell: async_channel::Sender<Event>) -> Sender<Order> {
    let (send, orders) = channel();
    let deck = Deck { line: Line::default(), out: None, sound: None, leaving: None, turn: 0, quiet_since: None, playing: false, volume, orders: send.clone(), shelf, tell };
    #[cfg(target_os = "android")]
    {
        let orders = send.clone();
        crate::phone::on_pressed(move |command| drop(orders.send(Order::Do(command))));
    }
    std::thread::Builder::new().name("files".into()).spawn(move || deck.run(orders)).expect("files thread");
    send
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(name: &str, seconds: f32) -> (std::path::PathBuf, Song) {
        let path = std::env::temp_dir().join(format!("rusty-player-{name}-{}.wav", std::process::id()));
        std::fs::write(&path, super::super::tags::tests::tone(seconds, 440.)).unwrap();
        (path.clone(), Song { uri: format!("file:{name}"), path, name: name.into(), duration_ms: (seconds * 1000.) as u64, ..Default::default() })
    }

    #[test]
    fn a_file_comes_out_in_stereo_at_the_right_speed_and_can_be_moved_in() {
        let (path, song) = wav("deck", 1.);
        let mut sound = open(&song).unwrap();
        assert_eq!((sound.channels().get(), sound.sample_rate().get() as usize), (2, RATE));
        let all: Vec<f32> = sound.by_ref().collect();
        assert!((all.len() as f32 / (2 * RATE) as f32 - 1.).abs() < 0.02, "{} samples", all.len());
        assert!(all.iter().any(|v| v.abs() > 0.1));
        let mut again = open(&song).unwrap();
        again.try_seek(Duration::from_millis(500)).unwrap();
        assert!((again.count() as f32 / (2 * RATE) as f32 - 0.5).abs() < 0.05);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_file_that_is_gone_says_so_by_name() {
        let song = Song { name: "Blue".into(), path: "nowhere.mp3".into(), ..Default::default() };
        assert_eq!(open(&song).err().unwrap().to_string(), "Blue is not where it was");
    }

    #[test]
    fn a_song_fades_only_near_its_end_and_only_when_it_is_long_enough() {
        let s = Duration::from_secs;
        assert!(!fades_now(s(100), s(200), s(5)) && fades_now(s(196), s(200), s(5)));
        assert!(!fades_now(s(199), s(200), s(0)), "it is off");
        assert!(!fades_now(s(8), s(10), s(5)), "too short");
        assert!(!fades_now(s(201), s(200), s(5)) && !fades_now(s(3), s(0), s(5)), "the length is not known");
        assert_eq!((levels(0.), levels(2.).0), ((0., 1.), 1.));
        let (new, old) = levels(0.5);
        assert!((new * new + old * old - 1.).abs() < 0.001, "equally loud in the middle");
    }

    #[test]
    fn the_volume_is_silent_at_zero_and_full_at_a_hundred() {
        assert_eq!([gain(0), gain(50), gain(100)], [0., 0.25, 1.]);
    }
}
