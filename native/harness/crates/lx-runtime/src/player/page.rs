//! What a page plays, heard from the output device chosen here. The web views of Mac and Linux do not let a page
//! choose one, so the page in the window of the app hands its sound over and is silent itself.
use super::{Output, Speaker};
use crate::{film, Result};
use std::{
    sync::{mpsc, Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

type Frame = [f32; 2];
struct Queue {
    frames: std::collections::VecDeque<Frame>,
    /// Enough is there to go on.
    runs: bool,
    heard: Instant,
    gone: bool,
}
type Shared = Arc<Mutex<Queue>>;
fn open(queue: &Shared) -> MutexGuard<'_, Queue> {
    queue.lock().unwrap_or_else(|e| e.into_inner())
}
/// The place of a page: who sends, how fast, and what waits.
static ROOMS: Mutex<Vec<(u64, u32, Shared)>> = Mutex::new(Vec::new());
/// Kept back, so that a late piece is not heard. More than the second one is thrown away: it would be behind the picture.
const LEAST: f32 = 0.045;
const MOST: f32 = 0.2;
/// Nothing came for so long: the device is given back.
const IDLE: Duration = Duration::from_secs(2);

struct Tap {
    queue: Shared,
    rate: u32,
    now: std::vec::IntoIter<Frame>,
    right: Option<f32>,
}
impl Tap {
    fn more(&mut self) -> bool {
        let mut q = open(&self.queue);
        if q.gone {
            return false;
        }
        let some = |seconds: f32| (self.rate as f32 * seconds) as usize;
        if q.frames.len() > some(MOST) {
            let over = q.frames.len() - some(LEAST);
            q.frames.drain(..over);
        }
        q.runs = !q.frames.is_empty() && (q.runs || q.frames.len() >= some(LEAST));
        let count = if q.runs { q.frames.len().min(128) } else { 0 };
        let mut next: Vec<Frame> = q.frames.drain(..count).collect();
        next.resize(128, [0.; 2]);
        drop(q);
        self.now = next.into_iter();
        true
    }
}
impl Iterator for Tap {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        if self.now.len() == 0 && !self.more() {
            return None;
        }
        let [left, right] = self.now.next()?;
        self.right = Some(right);
        Some(left)
    }
}
impl rodio::Source for Tap {
    fn current_span_len(&self) -> Option<usize> { None }
    fn channels(&self) -> rodio::ChannelCount { 2 }
    fn sample_rate(&self) -> rodio::SampleRate { self.rate }
    fn total_duration(&self) -> Option<Duration> { None }
}

fn begin(queue: Shared, rate: u32, told: mpsc::Sender<std::result::Result<(), String>>) {
    let start = |device: &str| -> Result<Speaker> {
        let speaker = Speaker::open(device)?;
        speaker.mixer().add(Tap { queue: queue.clone(), rate, now: Vec::new().into_iter(), right: None });
        Ok(speaker)
    };
    let mut device = film::chosen_output();
    let mut speaker = match start(&device) {
        Ok(s) => s,
        Err(e) => {
            let _ = told.send(Err(e.to_string()));
            return;
        }
    };
    let _ = told.send(Ok(()));
    loop {
        std::thread::sleep(Duration::from_millis(100));
        if open(&queue).heard.elapsed() > IDLE {
            break;
        }
        let wanted = film::chosen_output();
        if speaker.left() == Some(true) {
            break;
        }
        if wanted != device {
            // The old one falls silent first, or both would take from the same place.
            drop(speaker);
            let Ok(new) = start(&wanted) else { break };
            (speaker, device) = (new, wanted);
        }
    }
    open(&queue).gone = true;
    ROOMS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, _, q)| !Arc::ptr_eq(q, &queue));
}
/// The next piece from a page: two channels of 16 bits, one after the other. Fails where it cannot be heard, and the page
/// plays it itself.
pub fn play(from: u64, rate: u32, bytes: &[u8]) -> Result<()> {
    if !(8000..=192_000).contains(&rate) || bytes.len() > rate as usize * 4 {
        return Err("声音格式不对".into());
    }
    // Without a chosen device it goes to the usual one: a page hears of the change a moment later and stops sending.
    let find = || ROOMS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|r| r.0 == from && r.1 == rate).map(|r| r.2.clone());
    let queue = match find() {
        Some(q) => q,
        None => {
            let queue = Arc::new(Mutex::new(Queue { frames: Default::default(), runs: false, heard: Instant::now(), gone: false }));
            {
                let mut rooms = ROOMS.lock().unwrap_or_else(|e| e.into_inner());
                if rooms.len() >= 8 {
                    return Err("同时出声的视频太多".into());
                }
                rooms.push((from, rate, queue.clone()));
            }
            let (told, done) = mpsc::channel();
            let mine = queue.clone();
            std::thread::spawn(move || begin(mine, rate, told));
            let ok = done.recv_timeout(Duration::from_secs(4)).map_err(|_| "输出设备没有反应".to_owned()).and_then(|r| r);
            if let Err(why) = ok {
                open(&queue).gone = true;
                ROOMS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, _, q)| !Arc::ptr_eq(q, &queue));
                return Err(why.into());
            }
            queue
        }
    };
    let sample = |b: &[u8]| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.;
    let mut q = open(&queue);
    if q.gone {
        // Its device went away a moment ago, and nobody takes anything from here any more.
        drop(q);
        ROOMS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, _, q)| !Arc::ptr_eq(q, &queue));
        return play(from, rate, bytes);
    }
    q.heard = Instant::now();
    q.frames.extend(bytes.chunks_exact(4).map(|b| [sample(b), sample(&b[2..])]));
    Ok(())
}

#[test]
fn a_late_piece_is_waited_for_and_too_much_is_dropped() {
    let queue = Arc::new(Mutex::new(Queue { frames: Default::default(), runs: false, heard: Instant::now(), gone: false }));
    let mut tap = Tap { queue: queue.clone(), rate: 1000, now: Vec::new().into_iter(), right: None };
    let mut take = |n: usize| (0..n).map(|_| tap.next().unwrap()).collect::<Vec<_>>();
    open(&queue).frames.extend([[0.5, -0.5]; 30]);
    assert!(take(256).iter().all(|s| *s == 0.), "not enough yet");
    open(&queue).frames.extend([[0.5, -0.5]; 30]);
    let heard = take(256);
    assert_eq!((heard[0], heard[1], heard[119], heard[120]), (0.5, -0.5, -0.5, 0.));
    // Far behind: only the last of it.
    open(&queue).frames.extend((0..500).map(|i| [i as f32; 2]));
    assert_eq!(take(2)[0], 455.);
    open(&queue).gone = true;
    assert!(play(1, 7, &[]).is_err());
}
