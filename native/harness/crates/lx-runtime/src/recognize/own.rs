//! What this player and the programs it started (MPV) play, without the sound of other programs. Windows 10 2004
//! and later; `tap.rs` does the same on macOS.
use crate::{record::Feed, Result};
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

extern "C" {
    fn lx_listen_open(process: u32, rate: u32, why: *mut i32) -> *mut c_void;
    fn lx_listen_read(l: *mut c_void, wait: u32, out: *mut f32, room: u32, ago: *mut u64) -> i32;
    fn lx_listen_close(l: *mut c_void);
}

pub(super) struct Own {
    stop: Arc<AtomicBool>,
    work: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Own {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(work) = self.work.take() {
            let _ = work.join();
        }
    }
}

/// Fails when the system cannot tell programs apart.
/// `process` with everything it started.
pub(super) fn start(process: u32, rate: u32, feed: Arc<Mutex<Feed>>, failed: mpsc::Sender<String>) -> Result<Own> {
    let stop = Arc::new(AtomicBool::new(false));
    let (stopped, (tx, opened)) = (stop.clone(), mpsc::channel());
    let work = std::thread::Builder::new().name("lx-listen".into()).spawn(move || unsafe {
        let mut why = 0;
        let device = lx_listen_open(process, rate, &mut why);
        let _ = tx.send(why);
        if device.is_null() {
            return;
        }
        feed.lock().unwrap_or_else(|e| e.into_inner()).ready(rate, 2);
        let mut sound = vec![0f32; rate as usize * 2];
        while !stopped.load(Ordering::Relaxed) {
            let mut ago = 0;
            let n = lx_listen_read(device, 50, sound.as_mut_ptr(), rate, &mut ago);
            if n < 0 {
                let _ = failed.send("播放设备已更换".into());
                break;
            }
            if n > 0 {
                let long = Duration::from_secs_f64(f64::from(n) / f64::from(rate));
                // Without a clock the piece has just ended.
                let ago = Some(Duration::from_nanos(ago.saturating_mul(100))).filter(|a| !a.is_zero() && *a < Duration::from_secs(1)).unwrap_or(long);
                let at = Instant::now().checked_sub(ago).unwrap_or_else(Instant::now);
                feed.lock().unwrap_or_else(|e| e.into_inner()).push(at, &sound[..n as usize * 2]);
            }
        }
        lx_listen_close(device);
    })?;
    let own = Own { stop, work: Some(work) };
    match opened.recv() {
        Ok(0..) => Ok(own),
        Ok(why) => Err(format!("无法单独录播放器的声音（{why:08X}）").into()),
        Err(_) => Err("录音已中断".into()),
    }
}

/// Plays a quiet tone and hears it, but not as the sound of another program. Needs a sound card, so it is run by
/// hand: `cargo test -p lx-runtime hears_only -- --ignored`.
#[test]
#[ignore]
fn hears_only_the_program_it_should() {
    use rodio::Source;
    let mut other = std::process::Command::new("ping").args(["-n", "9", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    let (tx, failed) = mpsc::channel();
    let feeds = [std::process::id(), other.id()].map(|process| {
        let feed = Arc::new(Mutex::new(Feed::new(Duration::ZERO)));
        let own = start(process, 48000, feed.clone(), tx.clone()).unwrap();
        feed.lock().unwrap().begin(Instant::now());
        (own, feed)
    });
    let output = rodio::OutputStreamBuilder::open_default_stream().unwrap();
    let sink = rodio::Sink::connect_new(output.mixer());
    sink.append(rodio::source::SineWave::new(440.).amplify(0.003).take_duration(Duration::from_secs(2)));
    std::thread::sleep(Duration::from_millis(1500));
    let heard = feeds.map(|(own, feed)| {
        drop(own);
        let heard = feed.lock().unwrap().heard();
        heard
    });
    let _ = other.kill();
    println!("{heard:?}");
    assert_eq!(failed.try_recv().ok(), None);
    assert!((0.0005..0.02).contains(&heard[0].0) && (0.9..1.8).contains(&heard[0].1));
    assert_eq!(heard[1].0, 0.);
}
