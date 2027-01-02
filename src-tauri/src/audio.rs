//! Microphone and system sound, mixed to one stereo track of 48 000 samples a second.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

const RATE: f64 = 48000.0;
type Queue = Arc<Mutex<VecDeque<[f32; 2]>>>;

/// Turns what a device gives into stereo at 48 000.
struct Feed {
    queue: Queue,
    channels: usize,
    step: f64,
    at: f64,
    last: [f32; 2],
}

impl Feed {
    fn new(queue: Queue, channels: usize, rate: f64) -> Self {
        Self { queue, channels: channels.max(1), step: rate / RATE, at: 0.0, last: [0.0; 2] }
    }

    fn push(&mut self, data: impl Iterator<Item = f32>) {
        let mut q = self.queue.lock().unwrap();
        let mut frame = Vec::with_capacity(self.channels);
        for v in data {
            frame.push(v);
            if frame.len() < self.channels {
                continue;
            }
            let now = [frame[0], *frame.get(1).unwrap_or(&frame[0])];
            frame.clear();
            while self.at < 1.0 {
                let k = self.at as f32;
                q.push_back([self.last[0] + (now[0] - self.last[0]) * k, self.last[1] + (now[1] - self.last[1]) * k]);
                self.at += self.step;
            }
            self.at -= 1.0;
            self.last = now;
        }
        // Never more than 0.4 seconds behind the picture.
        let extra = q.len().saturating_sub((RATE * 0.4) as usize);
        q.drain(..extra);
    }
}

#[derive(Default)]
pub struct Mixer {
    queues: Vec<Queue>,
    #[cfg(not(target_os = "linux"))]
    _streams: Vec<cpal::Stream>,
    #[cfg(target_os = "linux")]
    _streams: Vec<crate::platform::Ear>,
    /// A Mac gives what it plays in the same way as what it shows.
    #[cfg(target_os = "macos")]
    _ear: Option<crate::platform::Ear>,
}

impl Mixer {
    /// Answers also what could not be opened, to tell the person.
    #[cfg(not(target_os = "linux"))]
    pub fn open(mic: bool, system: bool) -> (Self, Vec<&'static str>) {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use cpal::{Sample, SampleFormat};
        let host = cpal::default_host();
        let (mut m, mut missing) = (Self::default(), vec![]);
        for (on, is_mic, name) in [(mic, true, "microphone"), (system, false, "system sound")] {
            if !on {
                continue;
            }
            #[cfg(target_os = "macos")]
            if !is_mic {
                let queue = Queue::default();
                let mut f = Feed::new(queue.clone(), 2, RATE);
                m._ear = crate::platform::Ear::open(move |d| f.push(d.iter().copied()));
                if m._ear.is_some() { m.queues.push(queue) } else { missing.push(name) }
                continue;
            }
            let run = || -> Option<(Queue, cpal::Stream)> {
                // Listening to an output device gives what it plays.
                let dev = if is_mic { host.default_input_device()? } else { host.default_output_device()? };
                let c = if is_mic { dev.default_input_config().ok()? } else { dev.default_output_config().ok()? };
                let queue = Queue::default();
                let mut f = Feed::new(queue.clone(), c.channels() as usize, c.sample_rate() as f64);
                let bad = |e| eprintln!("sound: {e}");
                let stream = match c.sample_format() {
                    SampleFormat::F32 => dev.build_input_stream(c.into(), move |d: &[f32], _: &_| f.push(d.iter().copied()), bad, None),
                    SampleFormat::I16 => dev.build_input_stream(c.into(), move |d: &[i16], _: &_| f.push(d.iter().map(|s| s.to_sample::<f32>())), bad, None),
                    SampleFormat::I32 => dev.build_input_stream(c.into(), move |d: &[i32], _: &_| f.push(d.iter().map(|s| s.to_sample::<f32>())), bad, None),
                    _ => return None,
                }
                .ok()?;
                stream.play().ok()?;
                Some((queue, stream))
            };
            match run() {
                Some((q, s)) => {
                    m.queues.push(q);
                    m._streams.push(s);
                }
                None => missing.push(name),
            }
        }
        (m, missing)
    }

    #[cfg(target_os = "linux")]
    pub fn open(mic: bool, system: bool) -> (Self, Vec<&'static str>) {
        let (mut m, mut missing) = (Self::default(), vec![]);
        for (on, is_mic, name) in [(mic, true, "microphone"), (system, false, "system sound")] {
            let queue = Queue::default();
            let mut f = Feed::new(queue.clone(), 2, RATE);
            match on.then(|| crate::platform::Ear::open(is_mic, move |d| f.push(d.iter().copied()))) {
                Some(Some(s)) => {
                    m.queues.push(queue);
                    m._streams.push(s);
                }
                Some(None) => missing.push(name),
                None => {}
            }
        }
        (m, missing)
    }

    /// Exactly `n` stereo samples. Silence where a device gave nothing, which system sound does when nothing plays.
    pub fn take(&self, n: usize) -> Vec<i16> {
        let mut out = vec![0f32; n * 2];
        for q in &self.queues {
            let mut q = q.lock().unwrap();
            let have = q.len().min(n);
            for (o, s) in out.chunks_exact_mut(2).zip(q.drain(..have)) {
                o[0] += s[0];
                o[1] += s[1];
            }
        }
        out.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
    }

    pub fn clear(&self) {
        self.queues.iter().for_each(|q| q.lock().unwrap().clear());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_the_rate_and_fills_with_silence() {
        let q = Queue::default();
        let mut f = Feed::new(q.clone(), 1, 24000.0);
        f.push((0..240).map(|i| i as f32 / 1000.0));
        let n = q.lock().unwrap().len();
        assert!((479..=481).contains(&n), "{n}");
        let m = Mixer { queues: vec![q.clone(), q], ..Default::default() };
        let out = m.take(1000);
        assert_eq!(out.len(), 2000);
        assert_eq!((out[1998], out[200] > 0, out[200] == out[201]), (0, true, true));
    }
}
