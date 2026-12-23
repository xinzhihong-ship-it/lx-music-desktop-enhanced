//! Rodio source that renders its input through the plugin chain ahead of the audio callback.
//! The callback never waits on a plugin: a stalled chain yields dry audio instead.
use rodio::{source::SeekError, Source};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

pub(crate) const BLOCK: usize = 512;

pub(crate) enum Outcome {
    /// Processed audio with the current chain latency in samples.
    Wet(usize),
    /// The chain is loading, busy, or gone. The block was left untouched.
    Dry,
}

pub(crate) trait Processor: Send + Sync {
    /// Called once per track before any audio, with the track's sample rate.
    fn prepare(&self, rate: u32);
    /// `pcm` is planar stereo. `slack` is the audio still queued for playback.
    fn process(&self, rate: u32, pcm: &mut [f32], slack: Duration) -> Outcome;
    /// Forget reverb tails and delay lines after a jump.
    fn reset(&self);
    fn buffer_frames(&self) -> usize;
}

#[derive(Default)]
struct Queue {
    blocks: VecDeque<Vec<f32>>,
    seek: Option<Duration>,
    seek_result: Option<std::result::Result<(), SeekError>>,
    ended: bool,
    closed: bool,
}
#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

pub(crate) struct Chain {
    shared: Arc<Shared>,
    rate: u32,
    duration: Option<Duration>,
    block: Vec<f32>,
    cursor: usize,
}

struct Worker<S> {
    input: S,
    channels: usize,
    rate: u32,
    processor: Arc<dyn Processor>,
    shared: Arc<Shared>,
    capacity: usize,
    /// Output samples still to be dropped so that latency does not shift the lyrics.
    skip: usize,
    latency: usize,
    wet: bool,
    tail: Option<usize>,
    /// Remaining fade-in frames after dry and processed audio met.
    fade: usize,
    started: bool,
}

const FADE: usize = 64;

impl<S: Source + Send + 'static> Worker<S> {
    /// Fill one planar stereo block. Returns the number of real frames.
    fn read(&mut self, pcm: &mut [f32]) -> usize {
        let (left, right) = pcm.split_at_mut(BLOCK);
        for i in 0..BLOCK {
            let Some(l) = self.input.next() else {
                left[i..].fill(0.);
                right[i..].fill(0.);
                return i;
            };
            left[i] = l;
            right[i] = if self.channels == 2 {
                self.input.next().unwrap_or(l)
            } else {
                l
            };
        }
        BLOCK
    }

    fn render(&mut self) -> Option<Vec<f32>> {
        let mut pcm = vec![0f32; BLOCK * 2];
        let mut frames = match self.tail {
            Some(0) => return None,
            Some(n) => n.min(BLOCK),
            None => self.read(&mut pcm),
        };
        if let Some(n) = &mut self.tail {
            *n -= frames;
        } else if frames < BLOCK {
            // The chain still owes its latency after the last input sample.
            let owed = if self.wet { self.latency } else { 0 };
            let extra = owed.min(BLOCK - frames);
            frames += extra;
            self.tail = Some(owed - extra);
        }
        let queued = self.shared.queue.lock().unwrap().blocks.len() * BLOCK;
        let slack = Duration::from_secs_f64(queued as f64 / self.rate as f64);
        let was_wet = self.wet;
        match self.processor.process(self.rate, &mut pcm, slack) {
            Outcome::Wet(latency) => {
                if !self.wet {
                    self.skip = latency;
                } else if latency > self.latency {
                    self.skip += latency - self.latency;
                }
                self.latency = latency;
                self.wet = true;
            }
            Outcome::Dry => {
                self.wet = false;
                self.skip = 0;
            }
        }
        if was_wet != self.wet && self.started {
            self.fade = FADE;
        }
        let drop = self.skip.min(frames);
        self.skip -= drop;
        for i in drop..frames {
            if self.fade == 0 {
                break;
            }
            let gain = (FADE - self.fade) as f32 / FADE as f32;
            pcm[i] *= gain;
            pcm[BLOCK + i] *= gain;
            self.fade -= 1;
        }
        self.started |= drop < frames;
        Some(
            (drop..frames)
                .flat_map(|i| [pcm[i], pcm[BLOCK + i]])
                .collect(),
        )
    }

    fn run(mut self) {
        self.processor.prepare(self.rate);
        loop {
            let mut queue = self.shared.queue.lock().unwrap();
            let seek = loop {
                if queue.closed {
                    return;
                }
                if let Some(pos) = queue.seek.take() {
                    break Some(pos);
                }
                if !queue.ended && queue.blocks.len() < self.capacity {
                    break None;
                }
                queue = self.shared.changed.wait(queue).unwrap();
            };
            drop(queue);
            if let Some(pos) = seek {
                let result = self.input.try_seek(pos);
                if result.is_ok() {
                    self.processor.reset();
                    self.tail = None;
                    self.skip = if self.wet { self.latency } else { 0 };
                }
                let mut queue = self.shared.queue.lock().unwrap();
                if result.is_ok() {
                    queue.blocks.clear();
                    queue.ended = false;
                }
                queue.seek_result = Some(result);
                drop(queue);
                self.shared.changed.notify_all();
                continue;
            }
            let block = self.render();
            let mut queue = self.shared.queue.lock().unwrap();
            // A jump requested meanwhile makes this block obsolete.
            if queue.seek.is_none() {
                match block {
                    Some(b) if b.is_empty() => {}
                    Some(b) => queue.blocks.push_back(b),
                    None => queue.ended = true,
                }
            }
            drop(queue);
            self.shared.changed.notify_all();
        }
    }
}

impl Chain {
    /// Returns the input unchanged when it is not mono or stereo.
    pub fn new<S: Source + Send + 'static>(
        input: S,
        processor: Arc<dyn Processor>,
    ) -> std::result::Result<Self, S> {
        let channels = input.channels() as usize;
        if !(1..=2).contains(&channels) {
            return Err(input);
        }
        let rate = input.sample_rate();
        let duration = input.total_duration();
        let shared = Arc::new(Shared::default());
        let worker = Worker {
            input,
            channels,
            rate,
            capacity: (processor.buffer_frames() / BLOCK).max(2),
            processor,
            shared: shared.clone(),
            skip: 0,
            latency: 0,
            wet: false,
            tail: None,
            fade: 0,
            started: false,
        };
        let spawned = std::thread::Builder::new()
            .name("lx-effects".into())
            .spawn(move || worker.run());
        if spawned.is_err() {
            shared.queue.lock().unwrap().ended = true;
        }
        Ok(Self {
            shared,
            rate,
            duration,
            block: Vec::new(),
            cursor: 0,
        })
    }
}
impl Drop for Chain {
    fn drop(&mut self) {
        self.shared.queue.lock().unwrap().closed = true;
        self.shared.changed.notify_all();
    }
}
impl Iterator for Chain {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.cursor >= self.block.len() {
            let mut queue = self.shared.queue.lock().unwrap();
            if queue.blocks.is_empty() && !queue.ended {
                queue = self
                    .shared
                    .changed
                    .wait_timeout_while(queue, Duration::from_millis(8), |q| {
                        q.blocks.is_empty() && !q.ended
                    })
                    .unwrap()
                    .0;
            }
            self.cursor = 0;
            match queue.blocks.pop_front() {
                Some(block) => self.block = block,
                None if queue.ended => {
                    self.block.clear();
                    return None;
                }
                // Keep the output running while the first block is on its way.
                None => {
                    self.block.clear();
                    self.block.resize(128, 0.);
                }
            }
            drop(queue);
            self.shared.changed.notify_all();
        }
        self.cursor += 1;
        Some(self.block[self.cursor - 1])
    }
}
impl Source for Chain {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        2
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }
    fn try_seek(&mut self, pos: Duration) -> std::result::Result<(), SeekError> {
        let mut queue = self.shared.queue.lock().unwrap();
        queue.seek_result = None;
        queue.seek = Some(pos);
        self.shared.changed.notify_all();
        let (mut queue, _) = self
            .shared
            .changed
            .wait_timeout_while(queue, Duration::from_secs(4), |q| q.seek_result.is_none())
            .unwrap();
        let result = queue.seek_result.take().unwrap_or(Ok(()));
        drop(queue);
        if result.is_ok() {
            self.block.clear();
            self.cursor = 0;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// Halves the level and delays by a fixed latency, like a lookahead limiter.
    struct Delay {
        latency: usize,
        line: Mutex<VecDeque<[f32; 2]>>,
        broken: AtomicBool,
        resets: AtomicUsize,
    }
    impl Delay {
        fn new(latency: usize) -> Arc<Self> {
            Arc::new(Self {
                latency,
                line: Mutex::new(vec![[0.; 2]; latency].into()),
                broken: AtomicBool::new(false),
                resets: AtomicUsize::new(0),
            })
        }
    }
    impl Processor for Delay {
        fn prepare(&self, rate: u32) {
            assert_eq!(rate, 48000);
        }
        fn process(&self, _: u32, pcm: &mut [f32], _: Duration) -> Outcome {
            if self.broken.load(Ordering::Relaxed) {
                return Outcome::Dry;
            }
            let mut line = self.line.lock().unwrap();
            for i in 0..BLOCK {
                line.push_back([pcm[i] * 0.5, pcm[BLOCK + i] * 0.5]);
                let [l, r] = line.pop_front().unwrap();
                pcm[i] = l;
                pcm[BLOCK + i] = r;
            }
            Outcome::Wet(self.latency)
        }
        fn reset(&self) {
            self.resets.fetch_add(1, Ordering::Relaxed);
            *self.line.lock().unwrap() = vec![[0.; 2]; self.latency].into();
        }
        fn buffer_frames(&self) -> usize {
            2048
        }
    }
    /// Frame number encoded as the sample value.
    fn ramp(frames: usize, channels: u16) -> SamplesBuffer {
        let data: Vec<f32> = (0..frames)
            .flat_map(|i| {
                let v = (i + 1) as f32 / 65536.;
                [v, -v].into_iter().take(channels as usize)
            })
            .collect();
        SamplesBuffer::new(channels, 48000, data)
    }
    fn render(chain: &mut Chain, frames: usize) -> Vec<[f32; 2]> {
        // Skip silence that only appears while the first block renders.
        let mut out = Vec::new();
        while out.len() < frames {
            let Some(l) = chain.next() else { break };
            let r = chain.next().unwrap();
            if !out.is_empty() || l != 0. {
                out.push([l, r]);
            }
        }
        out
    }

    #[test]
    fn latency_is_compensated_and_no_audio_is_lost() {
        for latency in [0, 64, 700, 1500] {
            let mut chain = Chain::new(ramp(5000, 2), Delay::new(latency)).ok().unwrap();
            let out = render(&mut chain, usize::MAX);
            assert_eq!(out.len(), 5000, "{latency}");
            let last = out.last().unwrap();
            assert_eq!(*last, [5000. / 65536. / 2., -5000. / 65536. / 2.]);
            assert_eq!(chain.next(), None);
        }
    }

    #[test]
    fn mono_becomes_stereo_and_surround_is_untouched() {
        let mut chain = Chain::new(ramp(2000, 1), Delay::new(0)).ok().unwrap();
        assert_eq!(chain.channels(), 2);
        let out = render(&mut chain, 1500);
        assert_eq!(out[1200][0], out[1200][1]);
        let surround = SamplesBuffer::new(6, 48000, vec![0.1; 600]);
        assert!(Chain::new(surround, Delay::new(0)).is_err());
    }

    #[test]
    fn seek_discards_stale_audio_even_after_the_end() {
        let delay = Delay::new(300);
        let mut chain = Chain::new(ramp(48000, 2), delay.clone()).ok().unwrap();
        render(&mut chain, 900);
        for frame in [24000usize, 4800] {
            chain
                .try_seek(Duration::from_secs_f64(frame as f64 / 48000.))
                .unwrap();
            let first = render(&mut chain, 200)[150][0] * 65536. * 2.;
            assert!((first - (frame + 151) as f32).abs() < 3., "{first} {frame}");
        }
        assert_eq!(delay.resets.load(Ordering::Relaxed), 2);
        assert!(render(&mut chain, usize::MAX).len() > 40000);
        chain.try_seek(Duration::ZERO).unwrap();
        assert!(render(&mut chain, 100).len() == 100);
    }

    #[test]
    fn failed_chain_continues_dry() {
        let delay = Delay::new(0);
        let mut chain = Chain::new(ramp(48000, 2), delay.clone()).ok().unwrap();
        render(&mut chain, 1000);
        delay.broken.store(true, Ordering::Relaxed);
        let out = render(&mut chain, 8000);
        assert!((out[7999][0] * 65536. - 9000.).abs() < 3.);
    }
}
