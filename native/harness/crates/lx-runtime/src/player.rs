use crate::{
    bridge::Bridge,
    library::{Song, Source as Origin, View},
    Result,
};
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use serde_json::json;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::Duration,
};

pub mod page;

pub const MODES: [(&str, &str); 5] = [
    ("list", "顺序播放"),
    ("listLoop", "列表循环"),
    ("random", "随机播放"),
    ("singleLoop", "单曲循环"),
    ("none", "播完停止"),
];
/// Optional plugin policy. The returned lease lasts for the selected
/// song's actual load, independent of UI polling or listener snapshots.
pub type LoadPriority = fn(&Song) -> Option<Box<dyn Send>>;

#[derive(Clone)]
pub struct Settings {
    priority: Option<LoadPriority>,
    pub sound: crate::sound::Sound,
    pub device: String,
    pub volume: u8,
    pub speed: u16,
    pub mode: usize,
    pub mpv: bool,
    /// The plugin that plays instead.
    pub own: Option<String>,
    pub folia: bool,
    /// Browsers play instead of this computer.
    pub web: bool,
    dav:Option<std::sync::Arc<crate::dav::Access>>,
    effects: Option<crate::vst3::Rack>,
    /// Takes the voice out, before anything else happens to the song.
    remover: Option<crate::vst3::voice::Remover>,
    /// Play songs that have a video with their picture, at most in this quality.
    video: Option<String>,
    /// Second at which the next song starts.
    from: f64,
    /// Why there is only sound.
    note: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    /// A song that was fetched before it is needed.
    ready: std::sync::Arc<std::sync::Mutex<Option<(String, Ready)>>>,
}
enum Ready {
    Coming(crate::transfer::Pending),
    /// Just played and still here.
    Here(AudioFile),
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            priority: None,
            volume: 70,
            speed: 100,
            mode: 0,
            mpv: false,
            own: None,
            folia: false,
            web: false,
            dav:None,
            effects: None,
            remover: None,
            video: None,
            from: 0.,
            note: Default::default(),
            ready: Default::default(),
            device: String::new(),
            sound: Default::default(),
        }
    }
}
impl Settings {
    /// Other programs read files, which have to be complete.
    fn whole(&self) -> bool {
        self.mpv || self.own.is_some()
    }
    /// Without the voice when that is wanted, sound effects, then the VST3 rack when it has enabled effects.
    fn feed(&self, sink: &Sink, input: Decoder<std::io::BufReader<crate::video::SoundOnly<Track>>>) {
        match &self.remover {
            Some(remover) => match crate::vst3::Chain::new(input, remover.processor()) {
                Ok(chain) => self.lay(sink, chain),
                Err(input) => self.lay(sink, input),
            },
            None => self.lay(sink, input),
        }
    }
    fn lay<S: Source + Send + 'static>(&self, sink: &Sink, input: S) {
        let input = self.sound.apply(input);
        match &self.effects {
            Some(rack) => match crate::vst3::Chain::new(input, rack.processor()) {
                Ok(chain) => sink.append(chain),
                Err(input) => sink.append(input),
            },
            None => sink.append(input),
        }
    }
    fn ready(&self) -> std::sync::MutexGuard<'_, Option<(String, Ready)>> {
        self.ready.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn next(&self, i: usize, n: usize, auto: bool) -> Option<usize> {
        match self.mode {
            2 if n > 1 => {
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .subsec_nanos() as usize;
                Some((i + 1 + (seed / 100) % (n - 1)) % n)
            }
            3 if auto => Some(i),
            4 if auto => None,
            0 if auto && i + 1 >= n => None,
            _ => Some((i + 1) % n),
        }
    }
}
pub enum Command {
    Dav(Option<std::sync::Arc<crate::dav::Access>>),
    /// Route playback through the rack, or `None` for the direct path.
    Effects(Option<crate::vst3::Rack>),
    /// Take the voice out of the songs, or leave it.
    Remover(Option<crate::vst3::voice::Remover>),
    Engine { mpv: bool, own: Option<String>, folia: bool, web: bool },
    /// A page tells about the song it plays.
    Heard(crate::browser::Report),
    /// Start MPV again where it is, with other arguments.
    Restart,
    Device(String),
    Mode(usize),
    Sound(crate::sound::Config),
    Speed(u16),
    /// Show the video of songs that have one, at most in this quality. `None` for sound only.
    Video(Option<String>),
    /// Fetch the current online song again, after a change of the preferred quality.
    Reload,
    Play(View, usize, bool),
    /// Restoring a position is one playback decision. No separate seek may
    /// invalidate the result of opening the file.
    PlayAt { view: View, index: usize, start_ms: u64 },
    /// Fetch the song that comes next.
    Prepare(Box<Song>),
    Toggle,
    Pause(bool),
    PauseLocal { browser: bool, current: Box<dyn Fn() -> bool + Send>, done: Sender<()> },
    Next,
    Previous,
    Seek(f64),
    Volume(u8),
    Stop,
}
impl Command {
    fn starts_song(&self) -> bool {
        matches!(self, Command::Play(..) | Command::PlayAt { .. })
    }
    /// Only external playback decisions advance the version. Reports from
    /// browsers, changes of volume and internal seeks during a reload do not.
    fn changes_playback(&self) -> bool {
        use Command::*;
        self.starts_song() || matches!(self, Seek(_) | Pause(_) | Toggle | PauseLocal { .. } | Next | Previous | Stop)
    }
}

/// One producer for playback commands. The worker counts the same commands
/// in FIFO order, so an old finish cannot win a race with a new seek or pause.
pub struct Controller {
    commands: Sender<Command>,
    version: std::cell::Cell<u64>,
}
impl Controller {
    pub fn send(&self, command: Command) -> std::result::Result<(), mpsc::SendError<Command>> {
        let change = command.changes_playback();
        self.commands.send(command)?;
        if change {
            self.version.set(self.version() + 1);
        }
        Ok(())
    }
    pub fn version(&self) -> u64 {
        self.version.get()
    }
    pub fn accepts(&self, report: &std::result::Result<Status, (u64, String)>) -> bool {
        report.as_ref().map_or_else(|e| e.0, |s| s.version) == self.version()
    }
}
// Existing effects, equalizer and voice plugins borrow the settings channel.
impl std::ops::Deref for Controller {
    type Target = Sender<Command>;
    fn deref(&self) -> &Self::Target {
        &self.commands
    }
}

#[derive(Debug)]
pub struct Status {
    pub song: Option<std::sync::Arc<Song>>,
    pub name: String,
    pub playing: bool,
    /// Explicit pause wins over an outstanding load, including for system keys.
    pub paused: bool,
    pub buffering: bool,
    pub index: Option<usize>,
    pub position: f64,
    pub duration: f64,
    pub volume: u8,
    pub remote: bool,
    pub finished: bool,
    /// The song is known and started, but more of it has to arrive first.
    pub waiting: bool,
    pub place: Option<crate::transfer::Place>,
    /// What the file really is.
    pub spec: Option<crate::quality::Spec>,
    /// The file that plays, once all of it is on this computer.
    pub file: Option<std::path::PathBuf>,
    pub video: Option<Video>,
    /// Why there is no picture.
    pub video_note: Option<String>,
    /// The sound moved to another device.
    pub moved: Option<Moved>,
    /// Set while browsers play instead of this computer.
    pub browser: Option<crate::browser::Task>,
    /// Latest external playback decision processed by the worker.
    pub version: u64,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    /// The old device is gone, not just no longer the usual one.
    pub gone: bool,
    /// The chosen device is gone, so the usual one is used.
    pub fell_back: bool,
}
/// The picture that plays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Video {
    pub quality: String,
    pub qualities: Vec<String>,
    /// Unknown until the first picture.
    pub size: (u32, u32),
}
impl Status {
    pub fn loading(&self) -> bool {
        !self.paused && (self.buffering || self.waiting)
    }
}
impl Default for Status {
    fn default() -> Self {
        Self {
            name: String::new(),
            song: None,
            playing: false,
            paused: false,
            buffering: false,
            index: None,
            position: 0.,
            duration: 0.,
            volume: 70,
            remote: false, finished:false,
            waiting: false,
            place: None,
            spec: None,
            file: None,
            video: None,
            video_note: None,
            moved: None,
            browser: None,
            version: 0,
        }
    }
}

pub fn devices() -> Result<Vec<String>> {
    Ok(crate::recognize::once(own_names()?.iter().filter_map(|n| crate::recognize::title(n, false))))
}
/// As the system names them.
fn own_names() -> Result<Vec<String>> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    #[cfg(target_os = "linux")]
    quiet_alsa();
    Ok(rodio::cpal::default_host()
        .output_devices()?
        .filter_map(|d| d.name().ok())
        .collect())
}
/// ALSA prints a screenful for every device it does not find. What matters comes back as an error too.
#[cfg(target_os = "linux")]
fn quiet_alsa() {
    use std::ffi::{c_char, c_int};
    type Fixed = unsafe extern "C" fn(*const c_char, c_int, *const c_char, c_int, *const c_char);
    type Handler = unsafe extern "C" fn(*const c_char, c_int, *const c_char, c_int, *const c_char, ...);
    extern "C" {
        fn snd_lib_error_set_handler(handler: Option<Handler>) -> c_int;
    }
    unsafe extern "C" fn nothing(_: *const c_char, _: c_int, _: *const c_char, _: c_int, _: *const c_char) {}
    static ONCE: std::sync::Once = std::sync::Once::new();
    // The caller cleans up what it passes, so leaving the rest unread is fine.
    ONCE.call_once(|| unsafe {
        snd_lib_error_set_handler(Some(std::mem::transmute::<Fixed, Handler>(nothing)));
    });
}
trait Output: Sized {
    fn open(name: &str) -> Result<Self>;
    fn mixer(&self) -> &rodio::mixer::Mixer;
    /// Whether the sound should come from another device now, and whether this one is gone.
    fn left(&self) -> Option<bool> {
        None
    }
    /// Nothing is to be heard for a while.
    fn rest(&self, _: bool) {}
}

/// A device that plays, and whether it still is the one to use.
struct Speaker {
    stream: OutputStream,
    /// Between the songs and the device, where the system does not let a program record itself.
    #[cfg(not(any(windows, target_os = "macos")))]
    mixer: rodio::mixer::Mixer,
    /// Name of the usual device when it was opened, `None` for a chosen one.
    usual: Option<String>,
    lost: std::sync::Arc<std::sync::atomic::AtomicBool>,
    looked: std::cell::Cell<std::time::Instant>,
}
fn usual_device() -> Option<String> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    rodio::cpal::default_host().default_output_device()?.name().ok()
}
impl Output for Speaker {
    fn open(name: &str) -> Result<Self> {
        use rodio::cpal::traits::{DeviceTrait, HostTrait};
        #[cfg(target_os = "linux")]
        quiet_alsa();
        let lost = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let report = {
            let lost = lost.clone();
            move |e: rodio::cpal::StreamError| {
                if matches!(e, rodio::cpal::StreamError::DeviceNotAvailable) {
                    lost.store(true, std::sync::atomic::Ordering::Release);
                }
            }
        };
        let mut stream = if name.is_empty() {
            OutputStreamBuilder::from_default_device().and_then(|b| b.with_error_callback(report.clone()).open_stream_or_fallback()).or_else(|e| {
                // If Windows default device is unset, gracefully try the first enumerated output device
                if let Ok(mut devs) = rodio::cpal::default_host().output_devices() {
                    if let Some(dev) = devs.next() {
                        if let Ok(builder) = OutputStreamBuilder::from_device(dev) {
                            return builder.with_error_callback(report.clone()).open_stream_or_fallback();
                        }
                    }
                }
                Err(e)
            })
        } else {
            let device = rodio::cpal::default_host()
                .output_devices()?
                .find(|d| d.name().is_ok_and(|s| crate::recognize::title(&s, false).is_some_and(|t| t == name)))
                .ok_or("输出设备不可用，请重新选择系统默认设备")?;
            OutputStreamBuilder::from_device(device)?.with_error_callback(report).open_stream_or_fallback()
        }
        .map_err(|e| match e {
            rodio::StreamError::NoDevice => "未找到音频输出，请连接设备后重试".to_owned(),
            _ => format!("打开音频输出失败 · {e}"),
        })?;
        stream.log_on_drop(false);
        let usual = name.is_empty().then(usual_device).flatten();
        #[cfg(not(any(windows, target_os = "macos")))]
        let mixer = {
            let (mixer, source) = rodio::mixer::mixer(stream.config().channel_count(), stream.config().sample_rate());
            stream.mixer().add(crate::tee::Tee::new(source));
            mixer
        };
        Ok(Self {
            #[cfg(not(any(windows, target_os = "macos")))]
            mixer,
            stream, usual, lost, looked: std::time::Instant::now().into() })
    }
    fn mixer(&self) -> &rodio::mixer::Mixer {
        #[cfg(any(windows, target_os = "macos"))]
        return self.stream.mixer();
        #[cfg(not(any(windows, target_os = "macos")))]
        &self.mixer
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn rest(&self, on: bool) {
        if !rodio::cpal::rest_outputs(on) {
            self.lost.store(true, std::sync::atomic::Ordering::Release);
        }
    }
    fn left(&self) -> Option<bool> {
        if self.looked.get().elapsed() < Duration::from_secs(1) {
            return None;
        }
        self.looked.set(std::time::Instant::now());
        if self.lost.load(std::sync::atomic::Ordering::Acquire) {
            return Some(true);
        }
        let old = self.usual.as_ref()?;
        let new = usual_device()?;
        (new != *old).then(|| !own_names().is_ok_and(|all| all.contains(old)))
    }
}

/// The bytes of a song, complete or still arriving.
enum Track {
    File(File),
    Growing(crate::transfer::Growing),
    Online(Box<crate::video::Online>),
}
impl Read for Track {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::File(f) => f.read(buf),
            Self::Growing(f) => f.read(buf),
            Self::Online(f) => f.read(buf),
        }
    }
}
impl Seek for Track {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::File(f) => f.seek(to),
            Self::Growing(f) => f.seek(to),
            Self::Online(f) => f.seek(to),
        }
    }
}
pub(crate) struct AudioFile {
    path: std::path::PathBuf,
    _buffer: Option<crate::transfer::Buffer>,
    online: Option<String>,
}
type Decoded = Decoder<std::io::BufReader<crate::video::SoundOnly<Track>>>;
impl AudioFile {
    fn local(path: std::path::PathBuf) -> Self {
        Self {
            path,
            _buffer: None,
            online: None,
        }
    }
    fn spec(&self) -> Result<Option<crate::quality::Spec>> {
        if self.online.is_some() { return Ok(None) }
        let Ok(file) = File::open(&self.path) else { return Ok(None) };
        let Ok(meta) = file.metadata() else { return Ok(None) };
        if let Some(buffer) = &self._buffer {
            let length = buffer.flow.look().total.unwrap_or(meta.len());
            return Ok(crate::quality::of_file(file, length));
        }
        crate::quality::playback_spec(file, meta.len(), &self.path)
    }
    /// For a browser, complete or not.
    pub fn bytes(&self) -> Result<crate::browser::Sound> {
        if let Some(url) = &self.online { return crate::video::online_sound(url) }
        let mime = crate::browser::mime(&self.path);
        if let Some((track, length)) = self._buffer.as_ref().map(|b| b.growing()).transpose()?.flatten() {
            return Ok(crate::browser::Sound { bytes: Box::new(track), length, mime });
        }
        let file = File::open(&self.path)?;
        Ok(crate::browser::Sound { length: file.metadata()?.len(), bytes: Box::new(file), mime })
    }
    pub fn whole(&self) -> Option<std::path::PathBuf> {
        if self.online.is_some() || self._buffer.as_ref().is_some_and(|b| !b.arrived()) {
            return None;
        }
        Some(self.path.clone())
    }
    fn decoder(&self) -> Result<Decoded> {
        if let Some(url) = &self.online {
            let remote = crate::video::Online::open(url)?;
            let size = remote.length;
            let sound = crate::video::SoundOnly::new(Track::Online(Box::new(remote)))?;
            return Ok(Decoder::builder().with_data(std::io::BufReader::new(sound)).with_byte_len(size).with_seekable(true).build()?);
        }
        if let Some((track, size)) = self._buffer.as_ref().map(|b| b.growing()).transpose()?.flatten() {
            return Ok(Decoder::builder().with_data(std::io::BufReader::new(crate::video::SoundOnly::new(Track::Growing(track))?)).with_byte_len(size).with_seekable(true).build()?);
        }
        let file = File::open(&self.path)?;
        let size = file.metadata()?.len();
        Ok(Decoder::builder().with_data(std::io::BufReader::new(crate::video::SoundOnly::new(Track::File(file))?)).with_byte_len(size).with_seekable(true).build()?)
    }
}
struct Local<O> {
    file: AudioFile,
    spec: Option<crate::quality::Spec>,
    sink: std::sync::Arc<Sink>,
    stream: O,
    view: View,
    index: usize,
    song: std::sync::Arc<Song>,
    duration: f64,
    /// The user stopped it.
    paused: bool,
    /// Stopped until more of the song has arrived.
    held: bool,
    /// Second to go to as soon as it has arrived.
    want: Option<f64>,
    /// The output takes no more sound.
    stuck: bool,
}
impl<O: Output> Local<O> {
    fn position(&self) -> f64 {
        self.want.unwrap_or_else(|| self.sink.get_pos().as_secs_f64() * self.sink.speed() as f64)
    }
    fn pause(&mut self, on: bool) {
        self.paused = on;
        self.set_sink();
    }
    fn set_sink(&self) {
        if self.paused || self.held {
            self.sink.pause()
        } else {
            self.sink.play()
        }
        self.stream.rest(self.paused || self.held);
    }
    fn seek(&mut self, to: f64) -> Result<()> {
        self.want = Some(to);
        self.supply()
    }
    /// Keeps the sound ahead of the network: the decoder must not run into bytes that are not here yet.
    fn supply(&mut self) -> Result<()> {
        if let Some(buffer) = &self.file._buffer {
            let state = buffer.flow.look();
            if state.end != Some(Ok(())) {
                let share = state.total.map_or(0., |t| state.have as f64 / t.max(1) as f64);
                // Bytes and seconds do not grow evenly, so leave some room.
                let reach = share * self.duration * 0.97 - 0.5;
                let ahead = if self.held || self.want.is_some() { 4. } else { 1.5 };
                let short = reach < self.position() + ahead || self.want.is_some() && !buffer.plain_seek();
                if let (true, Some(Err(error))) = (short, state.end) {
                    return Err(error.into());
                }
                if short != self.held {
                    self.held = short;
                    self.set_sink();
                }
                if short {
                    return Ok(());
                }
            }
        }
        if let Some(to) = self.want {
            self.go(to)?;
            self.want = None;
        }
        self.held = false;
        self.set_sink();
        Ok(())
    }
    /// The answer comes from whoever takes the sound away, so an output that rests has to be woken for it,
    /// and one that is gone must not be waited for.
    fn go(&mut self, to: f64) -> Result<()> {
        self.stream.rest(false);
        let (sink, to) = (self.sink.clone(), Duration::from_secs_f64(to.clamp(0., self.duration) / self.sink.speed() as f64));
        let (tell, answer) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tell.send(sink.try_seek(to).map_err(|e| e.to_string()));
        });
        match answer.recv_timeout(Duration::from_secs(5)) {
            Ok(done) => Ok(done?),
            Err(_) => {
                self.stuck = true;
                Err("声音输出没有回应，请重新播放".into())
            }
        }
    }
    /// Reopen the current file at the same position, on another device or signal path.
    fn rebuild(&mut self, stream: Option<O>, cfg: &Settings) -> Result<()> {
        let decoder = self.file.decoder()?;
        let position = self.position();
        let sink = Sink::connect_new(stream.as_ref().unwrap_or(&self.stream).mixer());
        sink.pause();
        sink.set_volume(self.sink.volume());
        sink.set_speed(self.sink.speed());
        cfg.feed(&sink, decoder);
        self.sink.stop();
        self.sink = sink.into();
        self.stuck = false;
        if let Some(stream) = stream {
            self.stream = stream;
        }
        self.want = (position > 0.).then_some(position);
        self.supply()
    }
}
struct External {
    session: crate::mpv::Session,
    /// `None` when MPV reads the video itself.
    _file: Option<AudioFile>,
    video: Option<crate::video::Stream>,
    spec: Option<crate::quality::Spec>,
    view: View,
    index: usize,
    song: std::sync::Arc<Song>,
}
/// A song that browsers play.
struct Web {
    file: std::sync::Arc<AudioFile>,
    spec: Option<crate::quality::Spec>,
    view: View,
    index: usize,
    song: std::sync::Arc<Song>,
    duration: f64,
    speed: f64,
    paused: bool,
    task: crate::browser::Task,
    /// Where it was when a page spoke last.
    position: f64,
    heard: std::time::Instant,
    ended: bool,
    /// It goes out as plain samples.
    samples: bool,
}
impl Web {
    /// Pages speak every second. One that is silent for longer has been closed.
    const PATIENCE: Duration = Duration::from_secs(5);
    fn number() -> u64 {
        static LAST: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
        // Not the numbers of an earlier run, which pages may still know.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        *last = now.max(*last + 1);
        *last
    }
    fn offer(&mut self) {
        let sound = Self::number();
        self.task = crate::browser::Task { sound, intent: sound, jump: 0, heard: false };
        crate::browser::offer(self.task.sound, &self.file, self.samples);
    }
    fn is_heard(&self) -> bool {
        self.task.heard && self.heard.elapsed() < Self::PATIENCE
    }
    fn position(&self) -> f64 {
        let since = if self.is_heard() && !self.paused { self.heard.elapsed().as_secs_f64() * self.speed } else { 0. };
        let at = self.position + since;
        if self.duration > 0. { at.min(self.duration) } else { at }
    }
    fn go(&mut self, to: f64) {
        self.position = to;
        self.heard = std::time::Instant::now();
        self.task.jump += 1;
        self.task.heard = false;
        // A matching end may already have arrived, before advance() ran.
        self.ended = false;
    }
    fn pause(&mut self, on: bool) {
        self.position = self.position();
        self.heard = std::time::Instant::now();
        if on != self.paused {
            self.task.intent = Self::number();
            self.task.heard = false;
            self.ended = false;
        }
        self.paused = on;
    }
    fn hear(&mut self, report: &crate::browser::Report) -> Result<()> {
        // A jump invalidates the whole report, including end, failure, clock
        // and duration. Older pages omit intent but still acknowledge jumps.
        if self.ended || report.sound != self.task.sound || report.jump != self.task.jump
            || (report.intent != 0 && report.intent != self.task.intent)
        {
            return Ok(());
        }
        // pause() froze the clock and go() can still move it explicitly.
        // A page can acknowledge this pause before its audio element has
        // loaded, with currentTime still zero even for a nonzero seek.
        if self.paused {
            return Ok(());
        }
        if report.failed {
            if self.samples || self.file.online.is_some() {
                return Err("浏览器无法播放这首歌".into());
            }
            self.position = self.position();
            self.samples = true;
            self.offer();
            return Ok(());
        }
        if report.duration.is_finite() && report.duration > 0. {
            self.duration = report.duration;
        }
        if report.position.is_finite() {
            self.position = report.position.max(0.);
        }
        self.heard = std::time::Instant::now();
        self.task.heard = report.sounding;
        self.ended = report.ended;
        Ok(())
    }
}
impl Drop for Web {
    fn drop(&mut self) {
        crate::browser::withdraw(self.task.sound);
    }
}
struct PendingPause {
    ticket: u64,
    done: Sender<()>,
    // Check the original session and absolute deadline again when the engine
    // replies. Waiting in the command queue does not extend the deadline.
    current: Box<dyn Fn() -> bool + Send>,
}
/// A song that an engine of a plugin plays.
struct Own {
    plugin: String,
    /// The start of it that was told to play.
    run: Option<u64>,
    turn: u64,
    file: AudioFile,
    spec: Option<crate::quality::Spec>,
    view: View,
    index: usize,
    song: std::sync::Arc<Song>,
    duration: f64,
    speed: f64,
    paused: bool,
    // A plugin can act asynchronously. A command alone does not mean it fell silent.
    quiet: Option<PendingPause>,
    /// Where it was when the plugin spoke last.
    position: f64,
    heard: std::time::Instant,
    /// It said something about this song.
    begun: bool,
    ended: bool,
}
impl Own {
    /// How long a plugin may take to begin.
    const PATIENCE: Duration = Duration::from_secs(20);
    fn tell(&self, op: &str, value: serde_json::Value) {
        crate::foreign::tell(&self.plugin, json!({ "op": op, "turn": self.turn, "value": value }));
    }
    fn position(&self) -> f64 {
        let since = if self.begun && !self.paused { self.heard.elapsed().as_secs_f64() * self.speed } else { 0. };
        let at = self.position + since;
        if self.duration > 0. { at.min(self.duration) } else { at }
    }
    fn at(&mut self, position: f64) {
        self.position = position;
        self.heard = std::time::Instant::now();
    }
    fn pause(&mut self, on: bool) {
        self.at(self.position());
        self.paused = on;
        if !on { self.quiet = None; }
        self.tell("pause", json!(on));
    }
    fn hear(&mut self) -> Result<()> {
        if crate::foreign::run_of(&self.plugin) != self.run {
            return Err("播放引擎插件已停止".into());
        }
        let mut confirmed = false;
        self.quiet.take_if(|q| !(q.current)());
        for report in crate::foreign::news(&self.plugin) {
            // Said about the song before.
            if report["turn"] != self.turn {
                continue;
            }
            // Old engines can report a terminal event after a pause. Do not let
            // it start the following song while a handoff is pending or complete.
            if (self.paused || self.quiet.is_some()) && (report["ended"] == true || report["error"].is_string()) {
                continue;
            }
            if let Some(ticket) = report["quiet"].as_u64() {
                if !self.quiet.as_ref().is_some_and(|q| q.ticket == ticket && (q.current)()) { continue; }
                confirmed = true;
            }
            if let Some(why) = report["error"].as_str() {
                return Err(why.chars().take(200).collect::<String>().into());
            }
            let number = |name: &str| report[name].as_f64().filter(|n| n.is_finite() && *n >= 0.);
            if let Some(length) = number("duration") {
                self.duration = length;
            }
            let position = number("position").unwrap_or_else(|| self.position());
            self.at(position);
            if let Some(on) = report["paused"].as_bool() {
                self.paused = on;
                if !on { confirmed = false; }
            }
            self.begun = true;
            self.ended |= report["ended"] == true;
        }
        if confirmed && self.paused {
            if let Some(q) = self.quiet.take() { let _ = q.done.send(()); }
        }
        if !self.begun && self.heard.elapsed() > Self::PATIENCE {
            return Err("播放引擎插件没有回应".into());
        }
        Ok(())
    }
}
impl Drop for Own {
    fn drop(&mut self) {
        self.tell("stop", json!(null));
    }
}
enum Request {
    Sound(crate::transfer::Pending),
    Online(Receiver<std::result::Result<(AudioFile, Decoded), String>>),
    Picture(Receiver<std::result::Result<crate::video::Stream, String>>),
}
enum Player<O> {
    Mpv(Box<External>),
    Web(Box<Web>),
    Own(Box<Own>),
    Idle,
    Local(Box<Local<O>>),
    Remote(Bridge),
    Loading {
        priority: Option<Box<dyn Send>>,
        request: Request,
        view: View,
        index: usize,
        song: Box<Song>,
        paused: bool,
        /// Seconds to start from.
        seek: f64,
    },
}

impl<O: Output> Player<O> {
    fn start(&mut self, view: View, index: usize, full: bool, settings: &Settings) -> Result<()> {
        let song = view.song(index)?;
        let priority = settings.priority.and_then(|acquire| acquire(&song));
        if let Some(quality) = settings.video.as_ref().filter(|_| !full && !settings.web && crate::video::ready() && crate::video::available(&song)) {
            if let Self::Remote(b) = self {
                b.control("pause", None)?
            }
            let (tx, result) = mpsc::channel();
            let (wanted, quality) = (song.clone(), quality.clone());
            std::thread::spawn(move || tx.send(crate::video::find(&wanted, &quality).map_err(|e| e.to_string())));
            *self = Self::Loading { priority, request: Request::Picture(result), view, index, song: Box::new(song), paused: false, seek: settings.from };
            return Ok(());
        }
        if song.is_local() && !(full && matches!(song.source, Origin::List { .. })) {
            let path = song.local_path()?;
            // File systems on removable or network drives can block. Probe on
            // the player thread, never in the kernel's status projection.
            if let Origin::File(_) = &song.source {
                let gone = !path.is_file();
                crate::missing::note(&path, gone);
                if gone {
                    return Err("本地文件已移动或不存在".into());
                }
            }
            let file = AudioFile::local(path);
            return self.play_file(view, index, song, file, settings);
        }
        if !full {
            if let Some(path) = crate::download::saved(&song) {
                return self.play_file(view, index, song, AudioFile::local(path), settings);
            }
        }
        if let Some(url) = crate::video::mp4_link(&song) {
            if let Self::Remote(b) = self { b.control("pause", None)? }
            let file = AudioFile { online: Some(url), ..AudioFile::local(Default::default()) };
            if settings.web || settings.mpv || settings.own.is_some() {
                return self.play_file(view, index, song, file, settings);
            }
            let (tx, result) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(file.decoder().map(|decoder| (file, decoder)).map_err(|e| e.to_string()));
                crate::pulse::wake();
            });
            *self = Self::Loading { priority, request: Request::Online(result), view, index, song: Box::new(song), paused: false, seek: settings.from };
            return Ok(());
        }
        let direct = matches!(&song.source,Origin::Online(v) if v["source"]=="https");
        if !direct && (full || (settings.folia && !settings.whole() && !settings.web && !crate::lx_source::has_active_scripts())) {
            match Self::relay(&view, &song) {
                Ok(bridge) => {
                    *self = Self::Remote(bridge);
                    return Ok(());
                }
                Err(e) if full => return Err(e),
                Err(_) => {}
            }
        }
        {
            if let Self::Remote(b) = self {
                b.control("pause", None)?
            }
            let ready = settings.ready().take().filter(|(key, _)| *key == song.key());
            let request = match ready {
                Some((_, Ready::Here(file))) => return self.play_file(view, index, song, file, settings),
                Some((_, Ready::Coming(request))) => request,
                None => crate::transfer::buffer(&song, settings.dav.clone(), !settings.whole())?,
            };
            *self = Self::Loading {
                priority,
                request: Request::Sound(request),
                view,
                index,
                song: Box::new(song),
                paused: false,
                seek: settings.from,
            };
            Ok(())
        }
    }
    fn relay(view: &View, song: &Song) -> Result<Bridge> {
        let bridge = Bridge::connect()?;
        match &song.source {
            Origin::List { list, id, .. } => {
                bridge.rpc("play", json!({"target":"list","listId":list,"musicId":id}))?;
            }
            Origin::Online(v) => {
                let mut entries = Vec::new();
                if view.len() <= 1000 {
                    for offset in (0..view.len()).step_by(crate::library::PAGE) {
                        for row in view.page(offset)? {
                            if let Origin::Online(info) = row.source {
                                if info["source"] != "https" {
                                    entries.push(info)
                                }
                            }
                        }
                    }
                }
                if entries.len() != view.len() {
                    entries = vec![v.clone()]
                }
                bridge.rpc(
                    "play",
                    json!({"target":"queue","musicInfos":entries,"musicId":v["id"]}),
                )?;
            }
            _ => return Err("不支持此播放来源".into()),
        }
        Ok(bridge)
    }
    fn play_file(
        &mut self,
        view: View,
        index: usize,
        song: Song,
        file: AudioFile,
        settings: &Settings,
    ) -> Result<()> {
        let spec = file.spec()?;
        if settings.web {
            // The page knows the length later, and may read files that this program cannot.
            let clock = || song.length.split(':').try_fold(0., |sum, part| Some(sum * 60. + part.trim().parse::<f64>().ok()?));
            let duration = if file.online.is_some() { clock().unwrap_or_default() } else {
                file.decoder().ok().and_then(|d| d.total_duration()).map(|d| d.as_secs_f64()).or_else(clock).unwrap_or_default()
            };
            if let Self::Remote(bridge) = self {
                bridge.control("pause", None)?
            }
            let mut web = Web {
                file: std::sync::Arc::new(file),
                spec,
                view,
                index,
                song: std::sync::Arc::new(song),
                duration,
                speed: settings.speed as f64 / 100.,
                paused: false,
                task: Default::default(),
                position: settings.from,
                heard: std::time::Instant::now(),
                ended: false,
                samples: false,
            };
            web.offer();
            *self = Self::Web(Box::new(web));
            return Ok(());
        }
        if let Some(plugin) = settings.own.clone() {
            if file.online.is_some() { return Err("此引擎需要本地文件，请切换到内置引擎或 MPV 在线播放视频".into()) }
            if !crate::foreign::wait(&plugin) {
                return Err("这个播放引擎插件没有运行，请在插件中心查看原因".into());
            }
            // Not over the network, and in a form other programs understand.
            let path = file.path.canonicalize()?.to_string_lossy().trim_start_matches(r"\\?\").to_owned();
            let duration = file.decoder().ok().and_then(|d| d.total_duration()).map(|d| d.as_secs_f64()).unwrap_or_default();
            if let Self::Remote(bridge) = self {
                bridge.control("pause", None)?
            }
            let turn = Web::number();
            let run = crate::foreign::run_of(&plugin);
            let own = Own { plugin, run, turn, file, spec, view, index, song: std::sync::Arc::new(song), duration, speed: settings.speed as f64 / 100., paused: false, quiet: None, position: settings.from, heard: std::time::Instant::now(), begun: false, ended: false };
            let song = json!({ "name": own.song.name, "singer": own.song.artist, "album": own.song.album });
            crate::foreign::tell(&own.plugin, json!({ "op": "load", "turn": turn, "path": path, "position": settings.from, "volume": settings.volume, "speed": own.speed, "device": settings.device, "paused": false, "duration": duration, "song": song }));
            *self = Self::Own(Box::new(own));
            return Ok(());
        }
        // Few of the containers of videos are known to the native decoder.
        let film = crate::video::is_video(&file.path);
        if settings.mpv || film && crate::mpv::installed() {
            self.release();
            let input = file.online.as_deref().map(crate::mpv::Input::Online).unwrap_or(crate::mpv::Input::Sound(&file.path));
            let mut session = crate::mpv::Session::open(input, settings.from, settings.volume, settings.speed, &settings.device)?;
            session.sound(&settings.sound.config())?;
            *self = Self::Mpv(Box::new(External{session,_file:Some(file),video:None,spec,view,index,song:std::sync::Arc::new(song)}));
            return Ok(());
        }
        let decoder = file.decoder().map_err(|e| if film { crate::mpv::missing().into() } else { e })?;
        self.play_native(view, index, song, file, decoder, spec, settings)
    }
    fn play_native(&mut self, view: View, index: usize, song: Song, file: AudioFile, decoder: Decoded, spec: Option<crate::quality::Spec>, settings: &Settings) -> Result<()> {
        let volume = settings.volume;
        let speed = settings.speed as f32 / 100.;
        let duration = decoder
            .total_duration()
            .map(|t| t.as_secs_f64())
            .unwrap_or_default();
        if let Self::Local(old) = self {
            old.sink.stop();
            old.sink = Sink::connect_new(old.stream.mixer()).into();
            old.sink.set_volume(volume as f32 / 100.);
            old.sink.set_speed(speed);
            settings.feed(&old.sink, decoder);
            old.song = std::sync::Arc::new(song);
            old.view = view;
            old.index = index;
            old.duration = duration;
            old.file = file;
            old.spec = spec;
            (old.paused, old.held, old.want, old.stuck) = (false, false, None, false);
            // It may have rested with the last song.
            old.set_sink();
        } else {
            let stream = O::open(&settings.device)?;
            if let Self::Remote(bridge) = self {
                bridge.control("pause", None)?
            }
            let sink = Sink::connect_new(stream.mixer());
            sink.set_volume(volume as f32 / 100.);
            sink.set_speed(speed);
            settings.feed(&sink, decoder);
            *self = Self::Local(Box::new(Local {
                file,
                spec,
                stream,
                sink: sink.into(),
                view,
                index,
                song: std::sync::Arc::new(song),
                duration,
                paused: false,
                held: false,
                want: None,
                stuck: false,
            }));
        }
        Ok(())
    }
    /// The next MPV cannot open a device that the last one has to itself.
    fn release(&mut self) {
        if crate::mpv::extras().exclusive && matches!(self, Self::Mpv(_)) {
            *self = Self::Idle;
        }
    }
    /// Start at a second, or be ready there.
    fn begin(&mut self, view: View, index: usize, at: f64, stopped: bool, cfg: &Settings) -> Result<()> {
        self.start(view, index, false, &Settings { from: at, ..cfg.clone() })?;
        if stopped {
            self.command(Command::Pause(true), &mut cfg.clone())?;
        }
        self.catch_up(at, cfg)
    }
    /// Native decoding and the remote bridge open at the beginning. The
    /// other engines already receive the starting position on load.
    fn catch_up(&mut self, at: f64, cfg: &Settings) -> Result<()> {
        if at > 0. && matches!(self, Self::Local(_) | Self::Remote(_)) {
            self.command(Command::Seek(at), &mut cfg.clone())?;
        }
        Ok(())
    }
    /// Fetch the song again and go on where it was. Files on this computer stay as they are,
    /// unless `all` or they play with their picture.
    fn reload(&mut self, cfg: &Settings, all: bool) -> Result<()> {
        {
            let (view, index, at, stopped) = match self {
                Self::Local(p) if all || p.file.online.is_some() || p.file._buffer.is_some() => {
                    (p.view.clone(), p.index, p.position(), p.paused)
                }
                Self::Mpv(p) if all || p.video.is_some() || p._file.as_ref().is_some_and(|f| f.online.is_some() || f._buffer.is_some()) => (p.view.clone(), p.index, p.session.position, p.session.paused),
                Self::Web(p) if all || p.file.online.is_some() || p.file._buffer.is_some() => (p.view.clone(), p.index, p.position(), p.paused),
                Self::Own(p) if all || p.file._buffer.is_some() => (p.view.clone(), p.index, p.position(), p.paused),
                Self::Loading { view, index, seek, paused, .. } => (view.clone(), *index, *seek, *paused),
                _ => return Ok(()),
            };
            self.begin(view, index, at, stopped, cfg)?;
        }
        Ok(())
    }
    fn command(&mut self, cmd: Command, cfg: &mut Settings) -> Result<()> {
        use Command::*;
        if let Play(view, index, full) = cmd {
            return self.start(view, index, full, cfg);
        }
        if let PlayAt { view, index, start_ms } = cmd {
            return self.begin(view, index, start_ms as f64 / 1000., false, cfg);
        }
        if let Volume(v) = cmd {
            cfg.volume = v.min(100)
        }
        match cmd {
            PauseLocal { browser, current, done } => {
                if !current() { return Ok(()); }
                // A paused download can still be buffering. Inspect the actual player
                // in command order, not a UI snapshot of the previous turn.
                let local = match self {
                    Self::Idle | Self::Remote(_) => false,
                    Self::Web(p) => {
                        if browser && p.ended { return Ok(()); }
                        browser
                    }
                    Self::Own(p) => {
                        let ticket = Web::number();
                        p.quiet = Some(PendingPause { ticket, done, current });
                        crate::foreign::tell(&p.plugin, json!({ "op":"pause", "turn":p.turn, "value":true, "quiet":ticket }));
                        return Ok(());
                    }
                    // An engine that hasn't received its load cannot confirm a pause.
                    Self::Loading { .. } if cfg.own.is_some() => return Ok(()),
                    Self::Loading { .. } => !cfg.web || browser,
                    _ => true,
                };
                if local {
                    self.command(Pause(true), cfg)?;
                    if self.status(cfg.volume)?.playing { return Ok(()); }
                }
                let _ = done.send(());
                return Ok(());
            }
            Dav(access)=>{cfg.dav=access;return Ok(());}
            Engine {mpv,own,folia,web} => {
                if mpv != cfg.mpv || own != cfg.own || web != cfg.web || (!folia && matches!(self,Self::Remote(_))) {
                    if let Self::Remote(bridge)=self {let _=bridge.control("pause",None);}
                    *self=Self::Idle;
                }
                cfg.mpv=mpv;
                cfg.own=own;
                cfg.folia=folia;
                cfg.web=web;
                return Ok(());
            }
            Effects(rack) => {
                let changed = rack.is_some() != cfg.effects.is_some();
                cfg.effects = rack;
                if let (true, Self::Local(p)) = (changed, self) {
                    p.rebuild(None, cfg)?;
                }
                return Ok(());
            }
            Remover(remover) => {
                let changed = remover.is_some() != cfg.remover.is_some();
                cfg.remover = remover;
                if let (true, Self::Local(p)) = (changed, self) {
                    p.rebuild(None, cfg)?;
                }
                return Ok(());
            }
            Sound(config) => {
                cfg.sound.set(config);
                if let Self::Mpv(p) = self {
                    p.session.sound(&cfg.sound.config())?;
                }
                return Ok(());
            }
            Device(name) => {
                if let Self::Mpv(p)=self {p.session.device(&name)?;}
                if let Self::Own(p) = self {
                    p.tell("device", json!(name));
                }
                if let Self::Local(p) = self {
                    p.rebuild(Some(O::open(&name)?), cfg)?;
                }
                cfg.device = name;
                return Ok(());
            }
            Mode(i) if i < MODES.len() => {
                if let Self::Remote(b) = self {
                    b.rpc("control", json!({"action":"playMode","value":MODES[i].0}))?;
                }
                cfg.mode = i;
            }
            Speed(v) => {
                let v = v.clamp(50, 200);
                let speed = v as f64 / 100.;
                match self {
                    Self::Mpv(p) => p.session.send(json!(["set_property","speed",speed]))?,
                    Self::Web(p) => {
                        p.pause(p.paused);
                        p.speed = speed;
                    }
                    Self::Own(p) => {
                        p.at(p.position());
                        p.speed = speed;
                        p.tell("speed", json!(speed));
                    }
                    Self::Remote(b) => b.control("rate", Some(speed))?,
                    Self::Local(p) => {
                        let old = p.sink.speed();
                        let time = p.position();
                        p.sink.set_speed(speed as f32);
                        if let Err(err) = p.seek(time) {
                            p.sink.set_speed(old);
                            return Err(err);
                        }
                    }
                    _ => {}
                }
                cfg.speed = v;
            }
            Restart => return if matches!(self, Self::Mpv(_)) { self.reload(cfg, true) } else { Ok(()) },
            Reload => {
                cfg.ready().take();
                return self.reload(cfg, false);
            }
            Prepare(song) => {
                if crate::video::mp4_link(&song).is_some() {
                    cfg.ready().take();
                    return Ok(());
                }
                let key = song.key();
                if song.is_local() || crate::download::saved(&song).is_some() || cfg.ready().as_ref().is_some_and(|r| r.0 == key) {
                    return Ok(());
                }
                // One that cannot be had now is asked for again when its turn comes.
                *cfg.ready() = crate::transfer::buffer(&song, cfg.dav.clone(), !cfg.whole()).ok().map(|p| (key, Ready::Coming(p)));
                return Ok(());
            }
            Video(wanted) => {
                if std::mem::replace(&mut cfg.video, wanted) == cfg.video {
                    return Ok(());
                }
                let song = match self {
                    Self::Local(p) => p.song.clone(),
                    Self::Mpv(p) => p.song.clone(),
                    Self::Loading { song, .. } => std::sync::Arc::new((**song).clone()),
                    _ => return Ok(()),
                };
                if crate::video::ready() && crate::video::available(&song) {
                    self.reload(cfg, true)?;
                }
                return Ok(());
            }
            _ => {}
        }
        if let Stop = cmd {
            if let Self::Remote(b) = self {
                b.control("pause", None)?
            }
            *self = Self::Idle;
            return Ok(());
        }
        match self {
            Self::Idle => {}
            Self::Web(p) => match cmd {
                Toggle => p.pause(!p.paused),
                Pause(on) => p.pause(on),
                Seek(t) if t.is_finite() => p.go(t.max(0.)),
                Heard(report) => {
                    if let Err(e) = p.hear(&report) {
                        *self = Self::Idle;
                        return Err(e);
                    }
                }
                Next | Previous => {
                    let i = if matches!(cmd, Next) { cfg.next(p.index, p.view.len(), false).unwrap_or(0) } else { p.index.checked_sub(1).unwrap_or(p.view.len() - 1) };
                    let view = p.view.clone();
                    self.start(view, i, false, cfg)?;
                }
                _ => {}
            },
            Self::Own(p) => match cmd {
                Toggle => p.pause(!p.paused),
                Pause(on) => p.pause(on),
                Seek(t) if t.is_finite() => {
                    p.at(t.max(0.));
                    p.tell("seek", json!(t.max(0.)));
                }
                Volume(_) => p.tell("volume", json!(cfg.volume)),
                Next | Previous => {
                    let i = if matches!(cmd, Next) { cfg.next(p.index, p.view.len(), false).unwrap_or(0) } else { p.index.checked_sub(1).unwrap_or(p.view.len() - 1) };
                    let view = p.view.clone();
                    self.start(view, i, false, cfg)?;
                }
                _ => {}
            },
            Self::Mpv(p) => match cmd {
                Toggle => p.session.pause(!p.session.paused)?,
                Pause(on) => p.session.pause(on)?,
                Seek(t) if t.is_finite() => p.session.seek(t.max(0.))?,
                Volume(_) => p.session.send(json!(["set_property","volume",crate::mpv::volume(cfg.volume as f64)]))?,
                Next | Previous => {
                    let i = if matches!(cmd,Next) {cfg.next(p.index,p.view.len(),false).unwrap_or(0)}
                        else {p.index.checked_sub(1).unwrap_or(p.view.len()-1)};
                    let view=p.view.clone();
                    self.start(view,i,false,cfg)?;
                }
                _=>{}
            },
            Self::Loading {
                priority, song, paused, index, view, seek, ..
            } => match cmd {
                Toggle | Pause(_) => {
                    let pause = if let Pause(on) = cmd { on } else { !*paused };
                    if pause != *paused {
                        *paused = pause;
                        *priority = if pause { None } else { cfg.priority.and_then(|acquire| acquire(song)) };
                    }
                }
                Seek(t) if t.is_finite() => *seek = t.max(0.),
                Previous | Next => {
                    let i = if matches!(cmd, Next) {
                        cfg.next(*index, view.len(), false).unwrap()
                    } else {
                        index.checked_sub(1).unwrap_or(view.len() - 1)
                    };
                    let v = view.clone();
                    self.start(v, i, false, cfg)?
                }
                _ => {}
            },
            Self::Local(p) => match cmd {
                Toggle => p.pause(!p.paused),
                Pause(on) => p.pause(on),
                Previous | Next => {
                    let i = if matches!(cmd, Next) {
                        cfg.next(p.index, p.view.len(), false).unwrap()
                    } else {
                        p.index.checked_sub(1).unwrap_or(p.view.len() - 1)
                    };
                    let view = p.view.clone();
                    self.start(view, i, false, cfg)?
                }
                Seek(t) if t.is_finite() => p.seek(t.clamp(0., p.duration))?,
                Volume(_) => p.sink.set_volume(cfg.volume as f32 / 100.),
                _ => {}
            },
            Self::Remote(b) => match cmd {
                Toggle => b.control("toggle", None)?,
                Pause(on) => b.control(if on { "pause" } else { "play" }, None)?,
                Next => b.control("next", None)?,
                Previous => b.control("prev", None)?,
                Seek(t) => b.control("seek", Some(t))?,
                Volume(_) => b.control("volume", Some(cfg.volume as f64 / 100.))?,
                _ => {}
            },
        }
        Ok(())
    }
    fn status(&self, volume: u8) -> Result<Status> {
        Ok(match self {
            Self::Idle => Status {
                volume,
                ..Status::default()
            },
            Self::Loading {
                request,
                song,
                paused,
                index,
                seek,
                ..
            } => Status {
                volume,
                playing: !*paused,
                paused: *paused,
                buffering: true,
                position: *seek,
                index: Some(*index),
                name: match request {
                    Request::Sound(r) => format!("缓冲 {}% · {}", r.percent.load(std::sync::atomic::Ordering::Relaxed), song.name),
                    Request::Picture(_) | Request::Online(_) => format!("正在打开视频 · {}", song.name),
                },
                ..Status::default()
            },
            Self::Mpv(p) => Status {
                name:p.song.name.clone(), song:Some(p.song.clone()), index:Some(p.index),
                playing:p.session.loaded && !p.session.paused && !p.session.ended,
                spec: p.spec,
                file: p._file.as_ref().and_then(AudioFile::whole),
                video: p.video.as_ref().map(|v| Video { quality: v.quality.clone(), qualities: v.qualities.clone(), size: p.session.size }),
                buffering:!p.session.loaded,position:p.session.position,duration:p.session.duration,
                volume,
                place: p._file.as_ref().and_then(|f| f._buffer.as_ref()).map(|b| b.place.clone()).filter(|p| p.other.is_some() || !p.quality.is_empty()),
                ..Status::default()
            },
            Self::Own(p) => Status {
                name: p.song.name.clone(),
                song: Some(p.song.clone()),
                index: Some(p.index),
                playing: p.begun && !p.paused && !p.ended,
                paused: p.paused,
                buffering: !p.begun,
                spec: p.spec,
                file: p.file.whole(),
                position: p.position(),
                duration: p.duration,
                volume,
                place: p.file._buffer.as_ref().map(|b| b.place.clone()).filter(|p| p.other.is_some() || !p.quality.is_empty()),
                ..Status::default()
            },
            Self::Web(p) => Status {
                name: p.song.name.clone(),
                song: Some(p.song.clone()),
                index: Some(p.index),
                playing: !p.paused,
                paused: p.paused,
                // Nobody hears it yet.
                waiting: !p.paused && !p.is_heard() && p.heard.elapsed() > Duration::from_millis(1500),
                spec: p.spec,
                file: p.file.whole(),
                position: p.position(),
                duration: p.duration,
                volume,
                place: p.file._buffer.as_ref().map(|b| b.place.clone()).filter(|p| p.other.is_some() || !p.quality.is_empty()),
                browser: Some(crate::browser::Task { heard: p.is_heard(), ..p.task }),
                ..Status::default()
            },
            Self::Local(p) => Status {
                name: p.song.name.clone(),
                buffering: false,
                index: Some(p.index),
                song: Some(p.song.clone()),
                playing: !p.paused && !p.sink.empty(),
                paused: p.paused,
                waiting: p.held,
                spec: p.spec,
                file: p.file.whole(),
                position: p.position(),
                duration: p.duration,
                volume,
                place: p.file._buffer.as_ref().map(|b| b.place.clone()).filter(|p| p.other.is_some() || !p.quality.is_empty()),
                ..Status::default()
            },
            Self::Remote(b) => {
                let v = b.rpc("state", json!({}))?;
                Status {
                    buffering: false,
                    index: None,
                    song: Song::from_info(v["musicInfo"].clone())
                        .ok()
                        .map(std::sync::Arc::new),
                    name: v["musicInfo"]["name"]
                        .as_str()
                        .unwrap_or("完整版播放")
                        .to_string(),
                    playing: v["isPlay"] == true,
                    position: v["positionMs"].as_f64().unwrap_or_default() / 1000.,
                    duration: v["durationMs"].as_f64().unwrap_or_default() / 1000.,
                    volume: (100. * v["volume"].as_f64().unwrap_or(1.)).round() as u8,
                    remote: true,
                    ..Status::default()
                }
            }
        })
    }
    /// Follows the usual device, and leaves one that is gone.
    fn follow(&mut self, cfg: &mut Settings) -> Option<Moved> {
        let Self::Local(p) = self else { return None };
        let gone = p.stream.left()?;
        let mut moved = Moved { gone, fell_back: false };
        let stream = O::open(&cfg.device).or_else(|e| {
            if cfg.device.is_empty() {
                return Err(e);
            }
            moved.fell_back = true;
            O::open("")
        });
        // Without any device it stays quiet and looks again.
        p.rebuild(Some(stream.ok()?), cfg).ok()?;
        if moved.fell_back {
            cfg.device.clear();
        }
        Some(moved)
    }
    /// A video that does not open is no reason to skip the song.
    fn only_sound(&mut self, view: View, index: usize, at: f64, stopped: bool, why: Box<dyn std::error::Error>, cfg: &Settings) -> Result<()> {
        *cfg.note.lock().unwrap_or_else(|e| e.into_inner()) = Some(why.to_string());
        *self = Self::Idle;
        self.begin(view, index, at, stopped, &Settings { video: None, ..cfg.clone() })
    }
    fn advance(&mut self, cfg: &Settings) -> Result<()> {
        // Keep the result pending until an explicit resume. Consuming a failed
        // load here would retry or skip a song after we confirmed silence.
        // A successful one must not briefly start an output either.
        if matches!(self, Self::Loading { paused: true, .. }) { return Ok(()); }
        if let Self::Loading { request, .. } = self {
            enum Arrived {
                Sound(crate::transfer::Buffer),
                Online(AudioFile, Decoded),
                Picture(crate::video::Stream),
            }
            let result = match request {
                Request::Sound(r) => r.take().map(|v| v.map(Arrived::Sound)),
                Request::Online(r) => r.try_recv().map(|v| v.map(|(file, decoder)| Arrived::Online(file, decoder))),
                Request::Picture(r) => r.try_recv().map(|v| v.map(Arrived::Picture)),
            };
            let result = match result {
                Ok(value) => value,
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(_) => Err("音频传输意外结束".into()),
            };
            let picture = matches!(request, Request::Picture(_));
            let Self::Loading {
                priority: _priority,
                view,
                index,
                song,
                paused,
                seek,
                ..
            } = std::mem::replace(self, Self::Idle)
            else {
                unreachable!()
            };
            let again = picture.then(|| view.clone());
            let from = Settings { from: seek, ..cfg.clone() };
            let opened = result.map_err(Into::into).and_then(|arrived| match arrived {
                Arrived::Sound(buffer) => {
                    let file = AudioFile {
                        path: buffer.path.clone(),
                        _buffer: Some(buffer),
                        online: None,
                    };
                    self.play_file(view, index, *song, file, &from)
                }
                Arrived::Online(file, decoder) => self.play_native(view, index, *song, file, decoder, None, &from),
                Arrived::Picture(stream) => {
                    let screen = crate::video::screen().ok_or("视频窗口已关闭")?;
                    self.release();
                    let session = crate::mpv::Session::open(crate::mpv::Input::Picture(&stream, screen), from.from, cfg.volume, cfg.speed, &cfg.device)?;
                    *self = Self::Mpv(Box::new(External { session, _file: None, video: Some(stream), spec: None, view, index, song: std::sync::Arc::new(*song) }));
                    Ok(())
                }
            });
            match (opened, again) {
                (Err(e), Some(view)) => return self.only_sound(view, index, seek, paused, e, cfg),
                (done, _) => done?,
            }
            if paused {
                self.command(Command::Pause(true), &mut cfg.clone())?;
            }
            // A shorter file than before is no reason to stop.
            let _ = self.catch_up(seek, cfg);
            return Ok(());
        }
        if let Self::Web(p) = self {
            if p.ended {
                let next = cfg.next(p.index, p.view.len(), true);
                let view = p.view.clone();
                *self = Self::Idle;
                if let Some(i) = next {
                    return self.start(view, i, false, cfg);
                }
            }
        }
        if let Self::Own(p) = self {
            if let Err(e) = p.hear() {
                *self = Self::Idle;
                return Err(e);
            }
            if p.ended {
                let next = cfg.next(p.index, p.view.len(), true);
                let view = p.view.clone();
                *self = Self::Idle;
                if let Some(i) = next {
                    return self.start(view, i, false, cfg);
                }
            }
        }
        if let Self::Mpv(p) = self {
            if let Err(err) = p.session.poll() {
                if p.video.is_some() {
                    let (view, index, at, stopped) = (p.view.clone(), p.index, p.session.position, p.session.paused);
                    return self.only_sound(view, index, at, stopped, err, cfg);
                }
                *self=Self::Idle;
                return Err(err);
            }
            if p.session.ended {
                let next=cfg.next(p.index,p.view.len(),true);
                let view=p.view.clone();
                *self=Self::Idle;
                if let Some(i)=next {return self.start(view,i,false,cfg);}
            }
        }
        if let Self::Local(p) = self {
            if p.paused { return Ok(()); }
            if let Err(err) = p.supply() {
                *self = Self::Idle;
                return Err(err);
            }
            if p.sink.empty() {
                if let Some(next) = cfg.next(p.index, p.view.len(), true) {
                    let view = p.view.clone();
                    return self.start(view, next, false, cfg);
                }
                let _old = std::mem::replace(self, Self::Idle);
                // It may be played again right away.
                if let Self::Local(p) = _old {
                    let mut ready = cfg.ready();
                    if ready.is_none() && p.file._buffer.is_some() {
                        *ready = Some((p.song.key(), Ready::Here(p.file)));
                    }
                }
            }
        }
        Ok(())
    }
}

pub fn spawn(
    notify: impl Fn() + Send + 'static,
) -> (
    Controller,
    Receiver<std::result::Result<Status, (u64, String)>>,
) {
    spawn_with_priority(notify, None)
}

pub fn spawn_with_priority(
    notify: impl Fn() + Send + 'static,
    priority: Option<LoadPriority>,
) -> (
    Controller,
    Receiver<std::result::Result<Status, (u64, String)>>,
) {
    let (commands, rx) = mpsc::channel::<Command>();
    let (tx, events) = mpsc::channel();
    std::thread::spawn(move || {
        let mut player = Player::<Speaker>::Idle;
        let mut cfg = Settings { priority, ..Settings::default() };
        let mut version = 0;
        loop {
            let timeout = match player {
                Player::Idle => Duration::from_secs(3600),
                Player::Loading { paused: true, .. } => Duration::from_secs(3600),
                Player::Loading { .. } => Duration::from_millis(80),
                Player::Web(ref p) => if p.ended { Duration::ZERO } else { Duration::from_millis(1000) },
                Player::Local(_) | Player::Mpv(_) | Player::Own(_) => Duration::from_millis(200),
                Player::Remote(_) => Duration::from_millis(900),
            };
            let mut starting = false;
            let mut finished = false;
            let result = match rx.recv_timeout(timeout) {
                Ok(cmd) => {
                    starting = cmd.starts_song();
                    version += cmd.changes_playback() as u64;
                    player.command(cmd, &mut cfg)
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    // Report a natural end to the plugin runtime. It owns the queue and skip rules.
                    let was_active=matches!(player,Player::Local(_)|Player::Mpv(_)|Player::Web(_)|Player::Own(_));
                    let mut single = cfg.clone();
                    single.mode=4;
                    let result=player.advance(&single);
                    finished=was_active && result.is_ok() && matches!(player,Player::Idle);
                    result
                },
            };
            let moved = player.follow(&mut cfg);
            if let Err(e) = result {
                if starting || matches!(&player,Player::Local(p) if p.sink.empty() || p.stuck) {
                    player = Player::Idle
                }
                if tx.send(Err((version, e.to_string()))).is_err() {
                    break;
                }
            }
            let status = player.status(cfg.volume).map(|mut s| {
                s.finished = finished;
                s.moved = moved;
                s.version = version;
                s.video_note = cfg.note.lock().unwrap_or_else(|e| e.into_inner()).take();
                s
            });
            if status.is_err() {
                player = Player::Idle
            }
            if tx.send(status.map_err(|e| (version, e.to_string()))).is_err() {
                break;
            }
            notify();
        }
    });
    (Controller { commands, version: Default::default() }, events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;
    use rodio::mixer::{mixer, Mixer, MixerSource};
    use std::sync::Arc;

    // Exercise the production decoder, sink, queue and gain path without
    // requiring a speaker or writing samples to the system audio device.
    struct Offline(Mixer, MixerSource);

    #[test]
    fn playback_decisions_invalidate_queued_finishes_and_errors() {
        let (controller, events) = spawn(|| {});
        let (done, _confirmation) = mpsc::channel();
        let receive = || events.recv_timeout(Duration::from_secs(3)).unwrap();
        for command in [
            Command::Seek(9.),
            Command::Toggle,
            Command::Pause(true),
            Command::Pause(false),
            Command::PauseLocal { browser: true, current: Box::new(|| true), done },
            Command::Stop,
        ] {
            let version = controller.version();
            let finished = Ok(Status { finished: true, version, ..Default::default() });
            let failure = Err((version, "old error".into()));
            assert!(controller.accepts(&finished) && controller.accepts(&failure));
            controller.send(command).unwrap();
            assert_eq!(controller.version(), version + 1);
            assert!(!controller.accepts(&finished) && !controller.accepts(&failure));
            assert!(controller.accepts(&receive()));
        }
        let before = controller.version();
        for command in [Command::Volume(0), Command::Heard(Default::default())] {
            controller.send(command).unwrap();
            assert!(controller.accepts(&receive()));
            assert_eq!(controller.version(), before);
        }
        // No file is opened. The real worker returns the failed start and its
        // idle status, both stamped with the new play request.
        let empty = Library::Songs(Arc::new(vec![])).search("").unwrap();
        for cmd in [Command::Play(empty.clone(), 0, false), Command::PlayAt { view: empty, index: 0, start_ms: 4310 }] {
            let previous = controller.version();
            controller.send(cmd).unwrap();
            let failed = receive();
            assert_eq!(controller.version(), previous + 1);
            assert!(failed.is_err() && controller.accepts(&failed));
            assert!(controller.accepts(&receive()));
            controller.send(Command::Seek(1.)).unwrap();
            assert!(!controller.accepts(&failed));
            assert!(controller.accepts(&receive()));
        }
    }

    #[test]
    fn browser_checks_the_whole_report_before_any_side_effect() {
        use crate::browser::{Report, Task};
        let song = Song::from_file("silence.wav".into());
        let view = Library::Songs(Arc::new(vec![song.clone()])).search("").unwrap();
        let mut web = Web {
            file: Arc::new(AudioFile::local("silence.wav".into())),
            view, index: 0, song: Arc::new(song), spec: None, samples: false,
            duration: 30., speed: 1., position: 9., paused: false, ended: false,
            task: Task { sound: 7, intent: 8, jump: 2, heard: false },
            heard: std::time::Instant::now(),
        };
        let task = web.task;
        let clock = web.heard;
        let current = Report {
            sound: task.sound, intent: task.intent, jump: task.jump, position: 20.,
            duration: 42., sounding: true, ..Default::default()
        };
        for (sound, intent, jump) in [(6, 8, 2), (7, 7, 2), (7, 8, 1), (7, 0, 1), (7, 8, 3)] {
            for (failed, ended) in [(false, false), (true, false), (false, true)] {
                web.hear(&Report { sound, intent, jump, failed, ended, ..current.clone() }).unwrap();
                assert_eq!((web.task, web.heard, web.position, web.duration), (task, clock, 9., 30.));
                assert!(!web.ended && !web.samples);
            }
        }
        web.hear(&current).unwrap();
        assert_eq!((web.task.heard, web.position, web.duration), (true, 20., 42.));
        web.hear(&Report { intent: 0, ended: true, ..current.clone() }).unwrap();
        assert!(web.ended);
        web.go(3.);
        assert!(!web.ended && !web.task.heard);
        web.hear(&Report { jump: web.task.jump, ended: true, ..current }).unwrap();
        assert!(web.ended);
        web.pause(true);
        assert!(!web.ended && !web.task.heard);
        web.go(9.);
        let paused = web.task;
        web.hear(&Report {
            sound: paused.sound, intent: paused.intent, jump: paused.jump,
            duration: 1., sounding: true, ..Default::default()
        }).unwrap();
        assert_eq!((web.position(), web.duration, web.task), (9., 42., paused));
        web.pause(false);
        web.hear(&Report {
            sound: web.task.sound, intent: web.task.intent, jump: web.task.jump, position: 10.,
            ..Default::default()
        }).unwrap();
        assert_eq!(web.position(), 10.);
    }

    #[test]
    fn local_pause_needs_the_engines_report_for_this_song() {
        let plugin = "test.pause-confirmation";
        let (tx, commands) = mpsc::channel();
        crate::foreign::add(plugin, Arc::new(move |v| { let _ = tx.send(v); }));
        let song = Song::from_file(Default::default());
        let view = Library::Songs(Arc::new(vec![song.clone()])).search("").unwrap();
        let mut p = Player::<Offline>::Own(Box::new(Own {
            plugin: plugin.into(), run: crate::foreign::run_of(plugin), turn: 28,
            file: AudioFile::local(Default::default()), spec: None, view, index: 0, song: Arc::new(song),
            duration: 90., speed: 1., paused: false, quiet: None,
            position: 3., heard: std::time::Instant::now(), begun: true, ended: false,
        }));
        let mut cfg = Settings { own: Some(plugin.into()), ..Settings::default() };
        let ask = || {
            let (done, confirmation) = mpsc::channel();
            (Command::PauseLocal { browser: false, current: Box::new(|| true), done }, confirmation)
        };
        let (command, confirmation) = ask();
        p.command(command, &mut cfg).unwrap();
        let request = commands.try_recv().unwrap();
        let ticket = request["quiet"].as_u64().unwrap();
        assert_eq!(request, json!({"op":"pause", "turn":28, "value":true, "quiet":ticket}));
        assert_eq!(confirmation.try_recv(), Err(mpsc::TryRecvError::Empty));
        crate::foreign::say(plugin, json!({"turn":27, "paused":true, "quiet":ticket}));
        crate::foreign::say(plugin, json!({"turn":28, "ended":true}));
        crate::foreign::say(plugin, json!({"turn":28, "error":"old"}));
        crate::foreign::say(plugin, json!({"turn":28, "paused":true, "quiet":ticket - 1}));
        crate::foreign::say(plugin, json!({"turn":28, "position":3.25}));
        crate::foreign::say(plugin, json!({"turn":28, "paused":true}));
        p.advance(&cfg).unwrap();
        assert_eq!(confirmation.try_recv(), Err(mpsc::TryRecvError::Empty));
        crate::foreign::say(plugin, json!({"turn":28, "paused":true, "quiet":ticket}));
        p.advance(&cfg).unwrap();
        confirmation.try_recv().unwrap();
        crate::foreign::say(plugin, json!({"turn":28, "ended":true}));
        crate::foreign::say(plugin, json!({"turn":28, "error":"late"}));
        p.advance(&cfg).unwrap();
        assert!(matches!(&p, Player::Own(own) if own.paused && !own.ended));
        let (command, confirmed) = ask();
        p.command(command, &mut cfg).unwrap();
        let next = commands.try_recv().unwrap()["quiet"].as_u64().unwrap();
        assert_ne!(ticket, next);
        crate::foreign::say(plugin, json!({"turn":28, "paused":true, "quiet":ticket}));
        p.advance(&cfg).unwrap();
        assert_eq!(confirmed.try_recv(), Err(mpsc::TryRecvError::Empty));
        crate::foreign::say(plugin, json!({"turn":28, "paused":true, "quiet":next}));
        p.advance(&cfg).unwrap();
        confirmed.try_recv().unwrap();
        p.command(Command::Pause(false), &mut cfg).unwrap();
        let (command, aborted) = ask();
        p.command(command, &mut cfg).unwrap();
        p.command(Command::Pause(false), &mut cfg).unwrap();
        assert_eq!(aborted.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        let active = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let pending = active.clone();
        let current = Box::new(move || pending.load(std::sync::atomic::Ordering::Acquire));
        let (done, expired) = mpsc::channel();
        p.command(Command::PauseLocal { browser: false, current, done }, &mut cfg).unwrap();
        let old = commands.try_iter().filter_map(|v| v["quiet"].as_u64()).last().unwrap();
        active.store(false, std::sync::atomic::Ordering::Release);
        crate::foreign::say(plugin, json!({"turn":28, "paused":true, "quiet":old}));
        p.advance(&cfg).unwrap();
        assert!(matches!(&p, Player::Own(own) if !own.paused));
        assert_eq!(expired.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        crate::foreign::withdraw(plugin);
    }
    #[test]
    fn local_pause_respects_browser_output_and_stale_turns() {
        let mut p = Player::<Offline>::Idle;
        let mut cfg = Settings { web: true, ..Settings::default() };
        let song = crate::transfer::direct("https://example.invalid/movie.mp4").unwrap();
        let view = Library::Songs(Arc::new(vec![song])).search("").unwrap();
        p.command(Command::Play(view, 0, false), &mut cfg).unwrap();
        let mut pause = |browser, valid| {
            let (done, confirmation) = mpsc::channel();
            let current = Box::new(move || valid);
            p.command(Command::PauseLocal { browser, current, done }, &mut cfg).unwrap();
            assert_eq!(confirmation.try_recv().is_ok(), valid);
            p.status(cfg.volume).unwrap().playing
        };
        assert!(pause(false, true));
        assert!(pause(true, false));
        assert!(!pause(true, true));
        assert!(!pause(true, true));
        let Player::Web(web) = &mut p else { panic!("expected browser output") };
        let mut report = crate::browser::Report { sound: web.task.sound, ended: true, ..Default::default() };
        web.hear(&report).unwrap();
        assert!(!web.ended);
        report.ended = false;
        report.failed = true;
        web.hear(&report).unwrap();
        assert!(!web.ended && web.paused);
        let previous = web.task.intent;
        assert!(previous > web.task.sound);
        web.pause(true);
        assert_eq!(web.task.intent, previous);
        web.pause(false);
        assert!(web.task.intent > previous);
        report.ended = true;
        report.failed = false;
        report.intent = previous;
        web.hear(&report).unwrap();
        assert!(!web.ended);
        report.intent = web.task.intent;
        web.hear(&report).unwrap();
        assert!(web.ended);
    }
    #[test]
    fn catalog_priority_follows_the_actual_loading_session() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        static ACTIVE: AtomicUsize = AtomicUsize::new(0);
        struct Ticket;
        impl Drop for Ticket {
            fn drop(&mut self) { ACTIVE.fetch_sub(1, SeqCst); }
        }
        let mut cfg = Settings { priority: Some(|_| {
            ACTIVE.fetch_add(1, SeqCst);
            Some(Box::new(Ticket))
        }), ..Settings::default() };
        let make = || crate::transfer::direct(&crate::transfer::tests::server(crate::transfer::tests::wave(), false)).unwrap();
        let view = Library::Songs(Arc::new(vec![make(), make(), make()])).search("").unwrap();
        let mut p = Player::<Offline>::Idle;
        p.command(Command::Play(view.clone(), 0, false), &mut cfg).unwrap();
        assert_eq!(ACTIVE.load(SeqCst), 1);
        p.command(Command::Pause(true), &mut cfg).unwrap();
        assert_eq!(ACTIVE.load(SeqCst), 0);
        p.command(Command::Toggle, &mut cfg).unwrap();
        assert_eq!(ACTIVE.load(SeqCst), 1);
        p.command(Command::Play(view.clone(), 1, false), &mut cfg).unwrap();
        assert_eq!(ACTIVE.load(SeqCst), 1);
        let Player::Loading { request, .. } = &mut p else { panic!("expected a pending read") };
        let (tx, rx) = mpsc::channel();
        *request = Request::Online(rx);
        tx.send(Err("failed".into())).unwrap();
        assert!(p.advance(&cfg).is_err());
        assert_eq!(ACTIVE.load(SeqCst), 0);
        p.command(Command::Play(view, 2, false), &mut cfg).unwrap();
        assert_eq!(ACTIVE.load(SeqCst), 1);
        drop(p);
        assert_eq!(ACTIVE.load(SeqCst), 0);
    }

    #[test]
    fn repeated_local_pause_stays_paused_while_loading() {
        let song = crate::transfer::direct(&crate::transfer::tests::server(crate::transfer::tests::wave(), false)).unwrap();
        let view = Library::Songs(Arc::new(vec![song])).search("").unwrap();
        let mut p = Player::<Offline>::Idle;
        let mut cfg = Settings::default();
        p.command(Command::Play(view, 0, false), &mut cfg).unwrap();
        assert!(matches!(p, Player::Loading { .. }));
        let before = p.status(cfg.volume).unwrap();
        assert!(before.playing && before.loading());
        for _ in 0..2 {
            let (done, confirmation) = mpsc::channel();
            p.command(Command::PauseLocal { browser: false, current: Box::new(|| true), done }, &mut cfg).unwrap();
            confirmation.try_recv().unwrap();
            let status = p.status(cfg.volume).unwrap();
            assert!(status.buffering && !status.playing);
            assert!(status.paused && !status.loading());
        }
        let (tx, rx) = mpsc::channel();
        let Player::Loading { request, .. } = &mut p else { panic!("expected pending download") };
        *request = Request::Online(rx);
        tx.send(Err("late failure".into())).unwrap();
        p.advance(&cfg).unwrap();
        assert!(matches!(p, Player::Loading { paused: true, .. }));
        p.command(Command::Pause(false), &mut cfg).unwrap();
        let resumed = p.status(cfg.volume).unwrap();
        assert!(!resumed.paused && resumed.playing && resumed.loading());
        assert_eq!(p.advance(&cfg).unwrap_err().to_string(), "late failure");
    }
    #[test]
    fn browser_does_not_prefetch_or_convert_a_direct_movie_to_a_file() {
        let mut player = Player::<Offline>::Idle;
        let mut cfg = Settings { web: true, ..Settings::default() };
        // No origin is available: prepare and play must not start a transfer.
        let song = crate::transfer::direct("https://example.invalid/movie.mp4").unwrap();
        player.command(Command::Prepare(Box::new(song.clone())), &mut cfg).unwrap();
        assert!(cfg.ready().is_none());
        let view = Library::Songs(Arc::new(vec![song])).search("").unwrap();
        player.command(Command::Play(view, 0, false), &mut cfg).unwrap();
        let Player::Web(web) = &mut player else { panic!("expected immediate web playback") };
        let sound = web.task.sound;
        assert!(web.file.whole().is_none() && web.file._buffer.is_none());
        assert!(web.hear(&crate::browser::Report { sound, failed: true, ..Default::default() }).is_err());
        assert!(!web.samples);
        drop(player);
        assert!(crate::browser::find(sound).is_none());
    }

    impl Output for Offline {
        fn open(_: &str) -> Result<Self> {
            let (m, s) = mixer(1, 8000);
            Ok(Self(m, s))
        }
        fn mixer(&self) -> &Mixer {
            &self.0
        }
    }
    /// The output of a phone: it takes nothing while it rests, and one that is gone never does again.
    struct Phone(Mixer, Arc<std::sync::atomic::AtomicU8>);
    static GONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    impl Output for Phone {
        fn open(_: &str) -> Result<Self> {
            use std::sync::atomic::Ordering::SeqCst;
            let (m, mut s) = mixer(1, 8000);
            let rests = Arc::new(std::sync::atomic::AtomicU8::new(0));
            let look = Arc::downgrade(&rests);
            std::thread::spawn(move || {
                while let Some(rests) = look.upgrade() {
                    if rests.load(SeqCst) == 0 && !GONE.load(SeqCst) {
                        s.by_ref().take(80).for_each(drop);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            Ok(Self(m, rests))
        }
        fn mixer(&self) -> &Mixer {
            &self.0
        }
        fn rest(&self, on: bool) {
            self.1.store(on as u8, std::sync::atomic::Ordering::SeqCst);
        }
    }
    /// A song that is stopped lets the output of a phone rest. Going to a second, fetching it again after a
    /// source was added, and the next song must not wait for it.
    #[test]
    fn a_resting_output_stops_nobody() {
        use crate::transfer::{direct, tests::{server, wave}};
        let (done, waits) = mpsc::channel();
        std::thread::spawn(move || {
            let song = |v: Vec<u8>| { let mut s = direct(&server(v, false)).unwrap(); s.length = "00:01".into(); s };
            let arrive = |p: &mut Player<Phone>, cfg: &Settings| for _ in 0..300 {
                std::thread::sleep(Duration::from_millis(10));
                p.advance(cfg).unwrap();
                if matches!(p, Player::Local(_)) { break }
            };
            let mut cfg = Settings::default();
            let mut p = Player::<Phone>::Idle;
            let view = Library::Songs(Arc::new(vec![song(wave())])).search("").unwrap();
            p.command(Command::Play(view, 0, false), &mut cfg).unwrap();
            arrive(&mut p, &cfg);
            p.command(Command::Pause(true), &mut cfg).unwrap();
            done.send("paused").unwrap();
            p.command(Command::Seek(0.5), &mut cfg).unwrap();
            let status = p.status(70).unwrap();
            assert!(!status.playing && (0.45..0.55).contains(&status.position), "{status:?}");
            assert!(matches!(&p, Player::Local(l) if l.stream.1.load(std::sync::atomic::Ordering::SeqCst) == 1), "awake for nothing");
            done.send("went on").unwrap();
            // The next song is here already, and takes over an output that rests.
            let next = Library::Songs(Arc::new(vec![song(wave())])).search("").unwrap();
            let file = crate::transfer::buffer(&next.song(0).unwrap(), None, true).unwrap().wait(Duration::from_secs(5)).unwrap();
            let file = AudioFile { path: file.path.clone(), _buffer: Some(file), online: None };
            p.play_file(next.clone(), 0, next.song(0).unwrap(), file, &cfg).unwrap();
            std::thread::sleep(Duration::from_millis(60));
            assert!(p.status(70).unwrap().position > 0., "the next song does not start");
            done.send("next").unwrap();
            GONE.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = p.command(Command::Seek(0.2), &mut cfg);
            done.send("gone").unwrap();
        });
        for what in ["paused", "went on", "next", "gone"] {
            assert_eq!(waits.recv_timeout(Duration::from_secs(8)), Ok(what), "waits for ever before: {what}");
        }
    }
    fn render(p: &mut Player<Offline>, samples: usize) -> f32 {
        let Player::Local(local) = p else {
            panic!("no local output")
        };
        local.stream.1.by_ref().take(samples).last().unwrap()
    }
    #[test]
    fn network_audio_to_mixer_and_stop() -> Result<()> {
        use crate::transfer::{
            direct,
            tests::{server, wave},
        };
        let song = direct(&server(wave(), false))?;
        let view = Library::Songs(Arc::new(vec![song])).search("")?;
        let mut p = Player::<Offline>::Idle;
        let mut cfg = Settings::default();
        p.command(Command::Play(view.clone(), 0, false), &mut cfg)?;
        assert!(matches!(p, Player::Loading { .. }));
        for _ in 0..300 {
            std::thread::sleep(Duration::from_millis(10));
            p.advance(&cfg)?;
            if matches!(p, Player::Local(_)) {
                break;
            }
        }
        let status = p.status(70)?;
        assert!(status.playing && !status.remote);
        assert!(render(&mut p, 123).abs() > 0.);
        p.command(Command::Stop, &mut cfg)?;
        assert!(matches!(p, Player::Idle));
        Ok(())
    }
    /// Sends the first part, then waits for a word before the rest. `false` breaks the connection.
    fn slow_server(body: Vec<u8>, first: usize) -> (String, mpsc::Sender<bool>) {
        use std::io::{BufRead, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/slow.wav", listener.local_addr().unwrap());
        let (go, wait) = mpsc::channel();
        std::thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            let _ = std::io::BufReader::new(&stream).lines().map_while(|l| l.ok()).take_while(|l| !l.is_empty()).count();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            stream.write_all(&body[..first]).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            // WinHTTP hands over full blocks of 64 KiB only.
            let _ = stream.write_all(&body[first..first + 70_000]);
            if wait.recv() == Ok(true) {
                let _ = stream.write_all(&body[first + 70_000..]);
            }
        });
        (url, go)
    }
    #[test]
    fn plays_while_the_rest_arrives() -> Result<()> {
        // 60 seconds of a square wave.
        let mut raw = std::io::Cursor::new(Vec::new());
        let spec = hound::WavSpec { channels: 1, sample_rate: 8000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut wav = hound::WavWriter::new(&mut raw, spec)?;
        for n in 0..480_000 {
            wav.write_sample(if n % 2 == 0 { 16384i16 } else { -16384 })?;
        }
        wav.finalize()?;
        let body = raw.into_inner();
        for whole in [true, false] {
            let (url, go) = slow_server(body.clone(), 300_000);
            let mut song = crate::transfer::direct(&url)?;
            song.length = "01:00".into();
            let view = Library::Songs(Arc::new(vec![song])).search("")?;
            let mut p = Player::<Offline>::Idle;
            let mut cfg = Settings::default();
            p.command(Command::Play(view, 0, false), &mut cfg)?;
            for _ in 0..500 {
                std::thread::sleep(Duration::from_millis(10));
                p.advance(&cfg)?;
                if matches!(p, Player::Local(_)) {
                    break;
                }
            }
            let status = p.status(70)?;
            assert!(status.playing && !status.waiting && (status.duration - 60.).abs() < 0.1, "{status:?}");
            assert!(render(&mut p, 8000).abs() > 0.);
            p.advance(&cfg)?;
            // Beyond what is here: silence at the new position until it arrives.
            p.command(Command::Seek(40.), &mut cfg)?;
            render(&mut p, 100);
            let status = p.status(70)?;
            assert!(status.playing && status.waiting && status.position == 40.);
            assert_eq!(render(&mut p, 500), 0.);
            p.command(Command::Toggle, &mut cfg)?;
            assert!(!p.status(70)?.playing);
            p.command(Command::Toggle, &mut cfg)?;
            go.send(whole)?;
            let mut error = None;
            for _ in 0..500 {
                std::thread::sleep(Duration::from_millis(10));
                // `try_seek` answers only while somebody pulls sound, which happens further down.
                if whole {
                    if matches!(&p, Player::Local(l) if l.file._buffer.as_ref().unwrap().flow.look().end.is_some()) {
                        break;
                    }
                    continue;
                }
                if let Err(e) = p.advance(&cfg) {
                    error = Some(e.to_string());
                    break;
                }
            }
            if !whole {
                assert!(error.is_some() && matches!(p, Player::Idle), "{error:?}");
                continue;
            }
            std::thread::scope(|s| {
                let Player::Local(local) = &mut p else { panic!() };
                let mut out = local.stream.1.by_ref().take(0);
                assert!(out.next().is_none());
                let mixer = std::mem::replace(&mut local.stream.1, mixer(1, 8000).1);
                let (stop, stopped) = mpsc::channel::<()>();
                let sound = s.spawn(move || {
                    let mut mixer = mixer;
                    let mut last = 0f32;
                    while stopped.try_recv() == Err(mpsc::TryRecvError::Empty) {
                        last = mixer.by_ref().take(80).last().unwrap();
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    last
                });
                p.advance(&cfg).unwrap();
                let status = p.status(70).unwrap();
                assert!(!status.waiting && (39.9..42.).contains(&status.position), "{}", status.position);
                std::thread::sleep(Duration::from_millis(60));
                stop.send(()).unwrap();
                assert!(sound.join().unwrap().abs() > 0.1);
            });
        }
        Ok(())
    }
    #[test]
    fn native_decode_gain_pause_resume_and_queue() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "lx-pcm-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir(&dir)?;
        let paths = vec![dir.join("甲.wav"), dir.join("乙.wav")];
        let mut wav = b"RIFF".to_vec();
        wav.extend(16036u32.to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(8000u32.to_le_bytes());
        wav.extend(16000u32.to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(16000u32.to_le_bytes());
        wav.extend([0, 64].repeat(8000)); // mono PCM16, amplitude 0.5
        for path in &paths {
            std::fs::write(path, &wav)?;
        }
        let view = Library::Files(Arc::new(paths.clone())).search("")?;
        let mut p = Player::<Offline>::Idle;
        let mut v = Settings {
            volume: 100,
            ..Default::default()
        };
        p.command(Command::Play(view, 0, false), &mut v)?;
        assert!((render(&mut p, 800) - 0.5).abs() < 0.001);
        assert!(p.status(v.volume)?.position > 0.05);
        p.command(Command::Volume(50), &mut v)?;
        assert!((render(&mut p, 500) - 0.25).abs() < 0.001);
        p.command(Command::Toggle, &mut v)?;
        assert_eq!(render(&mut p, 500), 0.);
        assert!(!p.status(v.volume)?.playing);
        p.command(Command::Toggle, &mut v)?;
        assert!((render(&mut p, 500) - 0.25).abs() < 0.001);
        p.command(Command::Next, &mut v)?;
        assert_eq!(p.status(v.volume)?.name, "乙");
        p.command(Command::Previous, &mut v)?;
        assert_eq!(p.status(v.volume)?.name, "甲");
        render(&mut p, 9000);
        p.advance(&v)?;
        assert_eq!(p.status(v.volume)?.name, "乙");
        p.command(Command::Stop, &mut v)?;
        assert!(!p.status(v.volume)?.playing);
        for file in paths {
            std::fs::remove_file(file)?;
        }
        std::fs::remove_dir(dir)?;
        Ok(())
    }
}

#[test]
fn playback_modes() {
    let mut s = Settings::default();
    assert_eq!(s.next(1, 2, true), None);
    s.mode = 1;
    assert_eq!(s.next(1, 2, true), Some(0));
    s.mode = 2;
    assert_ne!(s.next(2, 4, true), Some(2));
    assert_eq!(s.next(0, 1, true), Some(0));
    s.mode = 3;
    assert_eq!(s.next(1, 2, true), Some(1));
    assert_eq!(s.next(1, 2, false), Some(0));
    s.mode = 4;
    assert_eq!(s.next(0, 2, true), None);
}
