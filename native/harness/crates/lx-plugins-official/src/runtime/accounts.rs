//! Official plugin `integration.platform-accounts`.
use lx_contract::{AccountAction, AccountDto, AccountLoginDto, AccountPlaylistDto, AccountsDto, Artwork, PluginGate};
use lx_runtime::account::{Accounts, Scanning, Stage, PLATFORMS};
use lx_runtime::library::Song;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

pub(super) const ID: &str = "integration.platform-accounts";

/// A code image in the two forms the shells need.
type Code = (Arc<Artwork>, String);

#[derive(Default)]
pub(super) struct Platforms {
    accounts: Option<Accounts>,
    code: RefCell<Option<(usize, Code)>>,
}

/// A playlist on a platform.
#[derive(Clone)]
pub(super) struct Place {
    pub accounts: Accounts,
    pub account: String,
    pub source: String,
    pub playlist: String,
    pub dir: String,
    pub name: String,
}
impl Place {
    pub fn key(&self) -> String {
        format!("account:{}:{}", self.account, self.playlist)
    }
    /// Blocks; an empty playlist stands for the daily recommendations.
    pub fn read(&self) -> Result<Vec<Song>, String> {
        if self.playlist == DAILY {
            self.accounts.daily(&self.account)
        } else {
            self.accounts.tracks(&self.account, &self.playlist, &self.dir)
        }
        .map_err(|e| e.to_string())
    }
    /// Blocks. Songs of other platforms become the same ones of this platform.
    pub fn own_songs(&self, songs: &mut [Song]) -> Result<(), String> {
        for song in songs {
            if song.info().is_ok_and(|i| i["source"] == self.source.as_str()) {
                continue;
            }
            let name = label(&self.source);
            if self.source == "bili" {
                return Err(format!("{name}收藏夹只能收藏{name}的视频"));
            }
            *song = lx_runtime::catalog::surely_same(song, &self.source).ok_or_else(|| format!("在{name}没有找到「{}」的同一版本，没有收藏", song.name))?;
        }
        Ok(())
    }
    /// Blocks.
    pub fn change(&self, songs: &[Song], add: bool) -> Result<(), String> {
        self.accounts.change(&self.account, &self.playlist, &self.dir, songs, add).map_err(|e| e.to_string())
    }
}
const DAILY: &str = "daily";

pub(super) enum Outcome {
    Notice(String),
    Open(Place),
    Add(Place, Vec<String>),
}

fn label(source: &str) -> &'static str {
    PLATFORMS.iter().find(|p| p.0 == source).map_or("在线", |p| p.1)
}

impl Platforms {
    pub fn handle(&self) -> Option<Accounts> {
        self.accounts.clone()
    }
    pub fn poll(&mut self, gate: &dyn PluginGate, folder: Option<PathBuf>) {
        if gate.is_plugin_enabled(ID) {
            if self.accounts.is_none() {
                self.accounts = folder.map(|d| Accounts::open(d.join("accounts.json")));
            }
        } else {
            self.close();
        }
    }
    pub fn close(&mut self) {
        if let Some(accounts) = self.accounts.take() {
            accounts.close();
        }
        self.code.replace(None);
    }
    fn open(&self) -> Result<&Accounts, String> {
        self.accounts.as_ref().ok_or_else(|| "平台账号插件已停用，请在插件中心启用".into())
    }
    fn place(&self, id: &str, playlist: &str) -> Result<Place, String> {
        let accounts = self.open()?;
        let view = accounts.view();
        let (account, lists) = view.accounts.iter().find(|(a, _)| a.id == id).ok_or("账号不存在")?;
        let mut place = Place {
            accounts: accounts.clone(),
            account: id.into(),
            source: account.source.clone(),
            playlist: playlist.into(),
            dir: String::new(),
            name: format!("每日推荐 · {}", account.nickname),
        };
        if playlist != DAILY {
            let list = lists.items.iter().find(|p| p.id == playlist).ok_or("找不到该歌单，请先刷新")?;
            place.dir = list.dir.clone();
            place.name = list.name.clone();
        }
        Ok(place)
    }
    /// The platform playlist behind an open list, when songs can be removed from it.
    pub fn editable(&self, list: &str) -> Option<Place> {
        let (id, playlist) = list.strip_prefix("account:")?.split_once(':')?;
        let view = self.accounts.as_ref()?.view();
        let lists = &view.accounts.iter().find(|(a, _)| a.id == id)?.1;
        lists.items.iter().find(|p| p.id == playlist && p.editable)?;
        self.place(id, playlist).ok()
    }
    pub fn apply(&self, action: &AccountAction) -> Result<Outcome, String> {
        let accounts = self.open()?;
        let done = |text: &str| Ok(Outcome::Notice(text.into()));
        let fail = |e: Box<dyn std::error::Error>| e.to_string();
        match action {
            AccountAction::Scan { source, wechat } => {
                accounts.scan(source, *wechat).map_err(fail)?;
                done("")
            }
            AccountAction::Cookie { source, cookie } => {
                accounts.cookie(source, cookie).map_err(fail)?;
                done("")
            }
            AccountAction::Cancel => {
                accounts.cancel();
                done("")
            }
            AccountAction::Select { id } => {
                accounts.select(id).map_err(fail)?;
                done("")
            }
            AccountAction::Refresh { id } => {
                accounts.refresh(id);
                done("正在刷新平台歌单…")
            }
            AccountAction::Logout { id } => {
                accounts.logout(id).map_err(fail)?;
                done("已退出登录，本机保存的登录状态已删除")
            }
            AccountAction::Open { id, playlist } => self.place(id, playlist).map(Outcome::Open),
            AccountAction::Daily { id } => self.place(id, DAILY).map(Outcome::Open),
            AccountAction::Add { id, playlist, tracks } => {
                Ok(Outcome::Add(self.place(id, playlist)?, tracks.clone()))
            }
        }
    }
    fn login(&self, login: Scanning) -> AccountLoginDto {
        let code = login.image.as_ref().and_then(|image| {
            let mut cached = self.code.borrow_mut();
            let key = Arc::as_ptr(image) as usize;
            if cached.as_ref().is_none_or(|c| c.0 != key) {
                *cached = Some((key, encode(image)?));
            }
            cached.as_ref().map(|c| c.1.clone())
        });
        let (stage, message) = match login.stage {
            Stage::Starting => ("starting", String::new()),
            Stage::Waiting => ("waiting", String::new()),
            Stage::Scanned => ("scanned", String::new()),
            Stage::Expired => ("expired", String::new()),
            Stage::Failed(e) => ("failed", e),
            Stage::Done(name) => ("done", name),
        };
        let (picture, image) = code.map_or((None, String::new()), |c| (Some(c.0), c.1));
        AccountLoginDto {
            label: label(&login.source).into(),
            source: login.source,
            wechat: login.wechat,
            scan: login.scan,
            stage: stage.into(),
            message,
            image,
            picture,
        }
    }
    pub fn dto(&self) -> AccountsDto {
        let Some(accounts) = &self.accounts else {
            return AccountsDto::default();
        };
        accounts.ensure();
        let view = accounts.view();
        AccountsDto {
            enabled: true,
            accounts: view
                .accounts
                .into_iter()
                .map(|(a, lists)| AccountDto {
                    label: label(&a.source).into(),
                    daily: !["bili", "qs"].contains(&a.source.as_str()),
                    id: a.id,
                    source: a.source,
                    nickname: a.nickname,
                    avatar: a.avatar,
                    loading: lists.loading,
                    error: lists.error,
                    playlists: lists
                        .items
                        .into_iter()
                        .map(|p| AccountPlaylistDto {
                            id: p.id,
                            name: p.name,
                            author: p.author,
                            cover: p.cover,
                            count: p.count,
                            editable: p.editable,
                        })
                        .collect(),
                })
                .collect(),
            selected: view.selected,
            login: view.login.map(|l| self.login(l)),
        }
    }
}

fn encode(image: &lx_runtime::image::RgbaImage) -> Option<Code> {
    let png = lx_runtime::media::png_address(image)?;
    let mut bgra = image.as_raw().clone();
    bgra.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    Some((Arc::new(Artwork { width: image.width(), height: image.height(), bgra }), png))
}
