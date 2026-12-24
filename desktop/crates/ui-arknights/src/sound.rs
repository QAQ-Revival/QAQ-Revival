//! Plays one sound at a time: a clip, or an intro with the loop that follows it for as long as
//! it is left playing.

use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use anyhow::{Context as _, Result};
use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, SampleRate, Source};

/// A sound in memory. Decoding takes a moment, so do it on a worker.
pub struct Sound {
    samples: Vec<f32>,
    channels: ChannelCount,
    rate: SampleRate,
    /// The sample the loop begins at.
    turn: Option<usize>,
}

fn decoder(file: &Path) -> Result<Decoder<std::io::BufReader<File>>> {
    let opened = File::open(file).with_context(|| file.display().to_string())?;
    Decoder::try_from(opened).with_context(|| file.display().to_string())
}

/// Brings a clip to the channels and the rate of the one before it.
fn convert(samples: &[f32], from: (ChannelCount, SampleRate), to: (ChannelCount, SampleRate)) -> Vec<f32> {
    let (own, wanted) = (usize::from(from.0.get()), usize::from(to.0.get()));
    let frames = samples.len() / own;
    if frames == 0 {
        return Vec::new();
    }
    let step = f64::from(from.1.get()) / f64::from(to.1.get());
    let count = (frames as f64 / step).round() as usize;
    let mut converted = Vec::with_capacity(count * wanted);
    for frame in 0..count {
        let place = frame as f64 * step;
        let before = (place as usize).min(frames - 1);
        let (after, share) = ((before + 1).min(frames - 1), place.fract() as f32);
        for channel in 0..wanted {
            // A channel the clip lacks repeats its last one.
            let channel = channel.min(own - 1);
            let value = |frame: usize| samples[frame * own + channel];
            converted.push(value(before) * (1. - share) + value(after) * share);
        }
    }
    converted
}

impl Sound {
    /// Reads a clip, or an intro and its loop.
    pub fn load(files: &[PathBuf]) -> Result<Self> {
        let (first, rest) = files.split_first().context("no sound")?;
        let first = decoder(first)?;
        let (channels, rate) = (first.channels(), first.sample_rate());
        let mut samples: Vec<f32> = first.collect();
        let turn = (!rest.is_empty()).then_some(samples.len());
        for file in rest {
            let next = decoder(file)?;
            let form = (next.channels(), next.sample_rate());
            let own: Vec<f32> = next.collect();
            samples.extend(if form == (channels, rate) { own } else { convert(&own, form, (channels, rate)) });
        }
        Ok(Self { samples, channels, rate, turn })
    }

    fn seconds(&self, samples: usize) -> f64 {
        samples as f64 / f64::from(self.channels.get()) / f64::from(self.rate.get())
    }

    /// The whole length, intro and loop together.
    pub fn length(&self) -> f64 {
        self.seconds(self.samples.len())
    }

    /// Where the loop begins.
    pub fn marker(&self) -> Option<f64> {
        self.turn.map(|turn| self.seconds(turn))
    }
}

#[derive(Default)]
struct Shared {
    at: AtomicUsize,
    paused: AtomicBool,
    stopped: AtomicBool,
    ended: AtomicBool,
}

struct Playing {
    sound: Arc<Sound>,
    shared: Arc<Shared>,
}

impl Iterator for Playing {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.shared.stopped.load(Ordering::Relaxed) {
            return None;
        }
        if self.shared.paused.load(Ordering::Relaxed) {
            return Some(0.);
        }
        let mut at = self.shared.at.fetch_add(1, Ordering::Relaxed);
        if at >= self.sound.samples.len() {
            let Some(turn) = self.sound.turn.filter(|turn| *turn < self.sound.samples.len()) else {
                self.shared.ended.store(true, Ordering::Relaxed);
                return None;
            };
            at = turn;
            self.shared.at.store(at + 1, Ordering::Relaxed);
        }
        self.sound.samples.get(at).copied()
    }
}

impl Source for Playing {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.sound.channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.sound.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// A sound that is being played. It ends when this is dropped.
pub struct Player {
    sound: Arc<Sound>,
    shared: Arc<Shared>,
    /// The sound device, open while something plays.
    _device: MixerDeviceSink,
}

impl Player {
    pub fn start(sound: Sound) -> Result<Self> {
        let sound = Arc::new(sound);
        let shared = Arc::<Shared>::default();
        let mut device = DeviceSinkBuilder::open_default_sink()?;
        device.log_on_drop(false);
        device.mixer().add(Playing { sound: sound.clone(), shared: shared.clone() });
        Ok(Self { sound, shared, _device: device })
    }

    pub fn sound(&self) -> &Sound {
        &self.sound
    }

    /// Seconds from the start of the intro.
    pub fn position(&self) -> f64 {
        self.sound.seconds(self.shared.at.load(Ordering::Relaxed).min(self.sound.samples.len()))
    }

    pub fn seek(&self, seconds: f64) {
        let frame = (seconds.max(0.) * f64::from(self.sound.rate.get())) as usize;
        let at = frame * usize::from(self.sound.channels.get());
        self.shared.at.store(at.min(self.sound.samples.len()), Ordering::Relaxed);
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(Ordering::Relaxed)
    }

    pub fn has_ended(&self) -> bool {
        self.shared.ended.load(Ordering::Relaxed)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(name: &str, channels: u16, rate: u32, seconds: f64) -> PathBuf {
        let frames = (seconds * f64::from(rate)) as u32;
        let size = frames * u32::from(channels) * 2;
        let mut file = Vec::new();
        file.extend(b"RIFF");
        file.extend((36 + size).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(channels.to_le_bytes());
        file.extend(rate.to_le_bytes());
        file.extend((rate * u32::from(channels) * 2).to_le_bytes());
        file.extend((channels * 2).to_le_bytes());
        file.extend(16u16.to_le_bytes());
        file.extend(b"data");
        file.extend(size.to_le_bytes());
        file.extend((0..frames * u32::from(channels)).flat_map(|at| ((at % 2000) as i16).to_le_bytes()));
        let path = std::env::temp_dir().join(format!("qaqr-sound-{}-{name}.wav", std::process::id()));
        std::fs::write(&path, file).unwrap();
        path
    }

    #[test]
    fn a_loop_follows_its_intro_in_full() {
        let intro = wave("intro", 2, 44100, 0.5);
        for (name, channels, rate) in [("same", 2, 44100), ("mono", 1, 44100), ("rate", 2, 48000)] {
            let turn = wave(name, channels, rate, 3.);
            let sound = Sound::load(&[intro.clone(), turn.clone()]).unwrap();
            assert!((sound.marker().unwrap() - 0.5).abs() < 0.01, "{name}");
            assert!((sound.length() - 3.5).abs() < 0.01, "{name}: {}", sound.length());
            std::fs::remove_file(turn).unwrap();
        }
        assert_eq!(Sound::load(std::slice::from_ref(&intro)).unwrap().marker(), None);
        std::fs::remove_file(intro).unwrap();
    }

    /// Reads real clips named in `QAQR_SOUNDS`, divided by `|`, and says how long they are.
    #[test]
    #[ignore = "needs clips of the game"]
    fn real_clips() {
        let files: Vec<PathBuf> = std::env::var("QAQR_SOUNDS").unwrap().split('|').map(PathBuf::from).collect();
        let sound = Sound::load(&files).unwrap();
        eprintln!("{:.2} s, loop at {:?}", sound.length(), sound.marker());
    }
}
