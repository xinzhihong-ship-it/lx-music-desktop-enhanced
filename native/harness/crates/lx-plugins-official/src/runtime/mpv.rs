//! Fetching MPV for the engine `audio.mpv-adapter`, and changing to that engine afterwards.
use lx_contract::{jobs, DownloadTaskDto, JobDto, MpvAction, MpvDto, PluginGate, MPV_ENGINE};
use lx_runtime::mpv::{install, installed};

#[derive(Default)]
pub(super) struct Mpv {
    /// The engine in use when it began. If it is another one by then, the user changed their mind.
    then: Option<String>,
    ready: bool,
    /// It was fetched for the music. Videos use it without changing the engine.
    music: bool,
}
impl Mpv {
    pub fn apply(&mut self, action: &MpvAction, gate: &dyn PluginGate, options: &lx_contract::OptionsDto) -> Result<String, String> {
        let then_use = match action {
            MpvAction::Install { then_use } => *then_use,
            MpvAction::Again => self.music,
            MpvAction::Stop => {
                install::stop();
                return Ok("已取消安装 MPV".into());
            }
        };
        self.music = then_use;
        let then = then_use.then(|| gate.active_in_group("audio-engine").unwrap_or_default());
        if installed() {
            self.ready = then.is_some();
            return Ok("这台电脑已经有 MPV 了".into());
        }
        if install::size().is_none() {
            return Err(dto(&install::state()).offer);
        }
        install::start(|url| lx_contract::Lines::of(options).to(url, "").into_iter().map(|w| w.1).collect()).map_err(|e| e.to_string())?;
        self.then = then.or(self.then.take());
        Ok(if self.then.is_some() { "正在下载 MPV，装好后自动切换" } else { "正在下载 MPV" }.into())
    }
    pub fn poll(&mut self, gate: &dyn PluginGate) -> Option<String> {
        let end = install::ended()?;
        let then = self.then.take();
        if let Err(why) = end {
            return Some(why);
        }
        self.ready = then.is_some_and(|before| gate.active_in_group("audio-engine").unwrap_or_default() == before && before != MPV_ENGINE);
        Some(if self.ready { "MPV 已装好，正在切换" } else { "MPV 已装好" }.into())
    }
    pub fn take_engine(&mut self) -> Option<String> {
        std::mem::take(&mut self.ready).then(|| MPV_ENGINE.into())
    }
}

/// How the fetching stands. Read once for each picture, so that the card and the settings tell the same.
pub(super) use install::state as now;

pub(super) fn dto(now: &install::State) -> MpvDto {
    if installed() {
        return MpvDto { found: true, ..Default::default() };
    }
    let note = match now.stage {
        _ if !now.running => now.error.clone(),
        install::Stage::Fetching => format!("{}% · {}", now.percent, jobs::progress(now.done, now.total, now.speed)),
        install::Stage::Again => format!("连接中断，正在重试 · {}%", now.percent),
        install::Stage::Unpacking => "正在解开 MPV".into(),
        install::Stage::Trying => "正在检查 MPV 能否运行".into(),
    };
    let offer = match (install::size(), install::by_hand()) {
        (Some(size), _) => format!("从 mpv 官方下载，约 {size} MB，只放进播放器自己的数据文件夹。装好后自动切换，下载时可以继续听歌。"),
        (None, "") => "没有适合这个系统的官方安装包。用软件包管理器安装 mpv 后，再选择一次".into(),
        (None, line) => format!("没有适合这个系统的官方安装包。在终端运行 {line}，装好后再选择一次"),
    };
    MpvDto {
        found: false,
        megabytes: install::size().unwrap_or(0),
        line: if install::size().is_none() { install::by_hand().into() } else { String::new() },
        offer,
        installing: now.running,
        percent: now.percent,
        failed: !now.error.is_empty(),
        note,
    }
}

/// What the card on every page shows.
pub(super) fn jobs(now: &install::State, songs: &[DownloadTaskDto]) -> Vec<JobDto> {
    let mut all = vec![];
    let mpv = |title: &str, detail: String, state: &str| JobDto { id: "mpv".into(), title: title.into(), detail, percent: now.percent, state: state.into() };
    if now.running {
        all.push(match now.stage {
            install::Stage::Fetching => mpv("正在下载 MPV", jobs::progress(now.done, now.total, now.speed), "running"),
            install::Stage::Again => mpv("正在下载 MPV", "连接中断，正在重试".into(), "running"),
            install::Stage::Unpacking => mpv("正在安装 MPV", "正在解开 MPV".into(), "running"),
            install::Stage::Trying => mpv("正在安装 MPV", "正在检查 MPV 能否运行".into(), "running"),
        });
    } else if !now.error.is_empty() {
        all.push(mpv("MPV 没有装好", now.error.clone(), "failed"));
    } else if install::just_ready() {
        all.push(mpv("MPV 已装好", String::new(), "done"));
    }
    let running: Vec<_> = songs.iter().filter(|t| t.state == "running").collect();
    if let Some(first) = running.first() {
        let waiting = songs.iter().filter(|t| t.state == "queued").count();
        let speed: u64 = running.iter().map(|t| t.speed).sum();
        let detail = if speed > 0 { format!("{} · {}/s", first.title, jobs::amount(speed)) } else { first.title.clone() };
        let percent = running.iter().map(|t| u32::from(t.progress_pct)).sum::<u32>() / running.len() as u32;
        all.push(JobDto { id: "songs".into(), title: format!("正在下载 {} 首歌", running.len() + waiting), detail, percent: percent as u8, state: "running".into() });
    }
    all
}

#[test]
fn songs_on_their_way_are_one_job() {
    let song = |state: &str, percent, speed| DownloadTaskDto { id: 1, title: "歌".into(), artist: String::new(), state: state.into(), progress_pct: percent, note: String::new(), speed, quality: String::new(), path: String::new() };
    assert!(jobs(&now(), &[song("done", 100, 0), song("paused", 20, 0), song("failed", 0, 0)]).is_empty());
    let all = jobs(&now(), &[song("running", 40, 1_500_000), song("running", 60, 1_000_000), song("queued", 0, 0), song("done", 100, 0)]);
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].title.as_str(), all[0].percent, all[0].detail.as_str()), ("正在下载 3 首歌", 50, "歌 · 2.5 MB/s"));
}
