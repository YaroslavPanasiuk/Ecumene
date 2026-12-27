//! The sounds of a game. They are made here, so that there are no files to install.

use std::f32::consts::TAU;
use std::num::NonZero;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use gtk::glib;
use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink};

/// Samples per second.
const RATE: u32 = 44_100;

/// The loudest sample, where 1 is as loud as can be.
const PEAK: f32 = 0.25;

/// How long the audio device stays open without a sound. Longer than any sound.
const QUIET: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Right,
    Mistake,
    Lost,
    /// Every question was answered.
    Everything,
}

/// A tone: its frequency in Hz, when it starts and how long it lasts, both in seconds.
type Note = (f32, f32, f32);

impl Sound {
    fn notes(self) -> &'static [Note] {
        match self {
            Self::Right => &[(659.3, 0.0, 0.18), (987.8, 0.08, 0.3)],
            Self::Mistake => &[(233.1, 0.0, 0.22), (185.0, 0.14, 0.35)],
            Self::Lost => &[(392.0, 0.0, 0.3), (311.1, 0.2, 0.3), (261.6, 0.4, 0.7)],
            Self::Everything => {
                &[(523.3, 0.0, 0.3), (659.3, 0.12, 0.3), (784.0, 0.24, 0.3), (1046.5, 0.36, 0.8)]
            }
        }
    }

    /// One channel.
    fn samples(self) -> Vec<f32> {
        let index = |seconds: f32| (seconds * RATE as f32) as usize;
        let end = self.notes().iter().map(|(_, start, length)| index(start + length)).max();
        let mut out = vec![0.0; end.unwrap_or(0) + 1];
        for &(pitch, start, length) in self.notes() {
            for (i, sample) in out[index(start)..].iter_mut().take(index(length)).enumerate() {
                let time = i as f32 / RATE as f32;
                *sample += tone(pitch, time) * loudness(time, length);
            }
        }
        let loudest = out.iter().fold(0.0_f32, |max, sample| max.max(sample.abs()));
        out.iter_mut().for_each(|sample| *sample *= PEAK / loudest);
        out
    }
}

/// A little warmer than a pure tone.
fn tone(pitch: f32, time: f32) -> f32 {
    let wave = |multiple: f32| (TAU * pitch * multiple * time).sin();
    wave(1.0) + 0.25 * wave(2.0) + 0.08 * wave(3.0)
}

/// Rises quickly and fades like a struck bell. It starts and ends at 0, or there would be clicks.
fn loudness(time: f32, length: f32) -> f32 {
    const RISE: f32 = 0.008;
    let left = (1.0 - time / length).max(0.0);
    (time / RISE).min(1.0) * left * left
}

/// Plays sounds on a thread of its own, because opening an audio device takes a while.
#[derive(Default)]
pub struct Player {
    thread: std::cell::OnceCell<Sender<Sound>>,
}

impl Player {
    /// Returns at once. Without an audio device nothing is heard.
    pub fn play(&self, sound: Sound) {
        let sender = self.thread.get_or_init(|| {
            let (sender, sounds) = mpsc::channel();
            let started = thread::Builder::new().name("sounds".into()).spawn(move || run(&sounds));
            if let Err(error) = started {
                glib::g_warning!("ecumene", "no sounds: {error}");
            }
            sender
        });
        let _ = sender.send(sound); // Fails if the thread could not start, which has been reported.
    }
}

/// Ends when the player is gone.
fn run(sounds: &Receiver<Sound>) {
    let mut device: Option<MixerDeviceSink> = None;
    loop {
        let next = match &device {
            Some(_) => sounds.recv_timeout(QUIET),
            None => sounds.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let sound = match next {
            Ok(sound) => sound,
            Err(RecvTimeoutError::Timeout) => {
                device = None;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if device.is_none() {
            device = open();
        }
        if let Some(device) = &device {
            let (one, rate) = (NonZero::<u16>::MIN, NonZero::new(RATE).expect("not 0"));
            device.mixer().add(SamplesBuffer::new(one, rate, sound.samples()));
        }
    }
}

fn open() -> Option<MixerDeviceSink> {
    match DeviceSinkBuilder::open_default_sink() {
        Ok(mut device) => {
            device.log_on_drop(false);
            Some(device)
        }
        Err(error) => {
            glib::g_warning!("ecumene", "cannot play sounds: {error}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Sound; 4] = [Sound::Right, Sound::Mistake, Sound::Lost, Sound::Everything];

    #[test]
    fn sounds_are_short_and_soft() {
        for sound in ALL {
            let samples = sound.samples();
            let seconds = samples.len() as f32 / RATE as f32;
            assert!((0.2..1.5).contains(&seconds), "{sound:?} takes {seconds} s");
            assert!(samples.iter().all(|s| s.is_finite() && s.abs() <= 0.5), "{sound:?}");
        }
    }

    #[test]
    fn sounds_begin_and_end_in_silence() {
        for sound in ALL {
            let samples = sound.samples();
            let (first, last) = (samples[0], samples[samples.len() - 1]);
            assert!(first.abs() < 0.001 && last.abs() < 0.001, "{sound:?}: {first}, {last}");
        }
    }

    #[test]
    fn sounds_differ() {
        for (i, a) in ALL.iter().enumerate() {
            assert!(ALL[i + 1..].iter().all(|b| a.samples() != b.samples()), "{a:?}");
        }
    }

    #[test]
    #[ignore = "needs an audio device"]
    fn sounds_can_be_played() {
        let device = open().expect("an audio device");
        for sound in ALL {
            let (one, rate) = (NonZero::<u16>::MIN, NonZero::new(RATE).unwrap());
            device.mixer().add(SamplesBuffer::new(one, rate, sound.samples()));
            thread::sleep(Duration::from_millis(1300));
        }
    }
}
