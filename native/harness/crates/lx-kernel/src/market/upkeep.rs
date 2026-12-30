//! New versions of the plugins that are here: looked for now and then, and installed one after another. One
//! that wants more than the version before it is never installed without the user.
use super::*;
use std::collections::{BTreeSet, VecDeque};

/// The window is there first.
const FIRST: Duration = Duration::from_secs(6);
const OFTEN: Duration = Duration::from_secs(3 * 3600);
const AGAIN: Duration = Duration::from_secs(3600);
/// How long to rest when there is nothing to look for.
const REST: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(super) struct Upkeep {
    since: Option<Instant>,
    rest: Option<Instant>,
    /// The user asked and waits for an answer.
    awaited: bool,
    /// The versions the user heard of.
    told: BTreeSet<(String, String)>,
    batch: Option<Batch>,
}
#[derive(Default)]
struct Batch {
    left: VecDeque<String>,
    /// The one that comes, or waits for the user.
    now: String,
    /// Nobody looks on: what has to be asked is left for later.
    quiet: bool,
    done: Vec<String>,
    kept: Vec<String>,
    failed: Vec<String>,
}
fn listed(names: &[String]) -> String {
    match names {
        [a, b, c, _, ..] => format!("「{a}」「{b}」「{c}」等 {} 个插件", names.len()),
        _ => names.iter().map(|n| format!("「{n}」")).collect(),
    }
}
/// Whether a version wants more than the one it takes the place of. Programs are new files with every version.
fn wants_more(old: &PluginManifest, new: &PluginManifest) -> bool {
    let more = |a: Vec<String>, b: Vec<String>| a.iter().any(|x| !b.contains(x));
    let other = |m: &PluginManifest| m.permissions.iter().filter(|p| !matches!(p, Permission::NetDomains(_) | Permission::Commands(_))).map(|p| format!("{p:?}")).collect::<Vec<_>>();
    more(domains(new), domains(old)) || more(commands(new), commands(old)) || more(other(new), other(old)) || !programs(new).is_empty()
}

impl Kernel {
    fn new_versions(&self) -> Vec<&MarketItem> {
        let fits = |i: &&MarketItem| {
            let here = self.records.get(&i.id).filter(|r| !r.built_in);
            here.is_some_and(|r| newer(&i.version, &r.manifest.version)) && !newer(&i.player, env!("CARGO_PKG_VERSION")) && i.sha256.len() == 64
        };
        self.market.index.plugins.iter().filter(fits).collect()
    }
    fn update_way(&self) -> String {
        self.runtime.as_ref().and_then(|rt| Some(rt.config(MARKET)["plugin_update"].as_str()?.to_owned())).unwrap_or_default()
    }
    /// How many are still to come.
    pub(super) fn updating(&self) -> usize {
        self.market.upkeep.batch.as_ref().map_or(0, |b| b.left.len() + usize::from(!b.now.is_empty()))
    }

    pub(super) fn keep_up(&mut self) {
        if !self.records.get(MARKET).is_some_and(|r| r.enabled) {
            self.market.upkeep.batch = None;
            return;
        }
        let m = &mut self.market;
        let since = *m.upkeep.since.get_or_insert_with(Instant::now);
        let due = m.state != "loading"
            && m.upkeep.rest.is_none_or(|at| at.elapsed() > REST)
            && m.at.map_or_else(|| since.elapsed() > FIRST || std::env::var_os("LX_UPDATE_SOON").is_some(), |at| at.elapsed() > if m.state == "failed" { AGAIN } else { OFTEN });
        if due {
            // Without a plugin of somebody else there is nothing to ask for.
            if self.records.values().any(|r| !r.built_in) && self.update_way() != "off" {
                let _ = self.change_market(MarketAction::Refresh { quiet: false });
            }
            self.market.upkeep.rest = Some(Instant::now());
        }
        self.next_update();
    }
    /// The user wants to know now.
    pub(super) fn check_versions(&mut self) -> Result<String, String> {
        self.market.upkeep.awaited = true;
        self.change_market(MarketAction::Refresh { quiet: false })
    }
    /// The list came, or did not.
    pub(super) fn heard_of_versions(&mut self, trouble: Option<&str>) {
        let awaited = std::mem::take(&mut self.market.upkeep.awaited);
        if let Some(why) = trouble {
            if awaited {
                self.set_notice(format!("没有查到插件的新版本：{why}"));
            }
            return;
        }
        let new: Vec<(String, String, String)> = self.new_versions().into_iter().map(|i| (i.id.clone(), i.version.clone(), i.name.clone())).collect();
        if new.is_empty() {
            if awaited {
                self.set_notice("插件都是最新的");
            }
            return;
        }
        let told = &mut self.market.upkeep.told;
        let unheard = new.iter().filter(|n| told.insert((n.0.clone(), n.1.clone()))).count() > 0;
        if self.update_way() == "auto" && unheard {
            return self.start_updates(true);
        }
        // Otherwise the card of `offers` asks.
        if awaited {
            let names: Vec<String> = new.into_iter().map(|n| n.2).collect();
            self.set_notice(format!("{}有新版本，可以在插件市场更新", listed(&names)));
        }
    }
    /// What is new and was not declined yet: every shell asks about it in a corner, over no page.
    pub(crate) fn offers(&self, market: &MarketDto, player: &lx_contract::UpdateDto, options: &OptionsDto) -> Vec<lx_contract::JobDto> {
        let ask = |id: &str, title: String, detail: String| lx_contract::JobDto { id: id.into(), title, detail, percent: 0, state: "ask".into() };
        let known = |id: &str, version: &str| self.market.declined.get(id).is_some_and(|v| v == version);
        let mut all = Vec::new();
        match player.state.as_str() {
            "found" if options.update == "tell" && !known("player", &player.title) => all.push(ask("player", format!("{} 可以更新了", player.title), if player.how.is_empty() { player.notes.replace('\n', " ") } else { player.how.clone() })),
            "loading" if options.update == "tell" => all.push(lx_contract::JobDto { id: "player".into(), title: format!("正在下载 {}", player.title), detail: format!("{} MB", player.megabytes), percent: player.percent, state: "running".into() }),
            "ready" if !known("player-ready", &player.title) && !player.note.is_empty() => all.push(ask("player-ready", format!("{} 还没有装上", player.title), player.note.clone())),
            "ready" if !known("player-ready", &player.title) => {
                let when = if player.kind == "android" { "点「安装」换上新版本" } else if options.update == "auto" { "退出时自动装上，也可以现在重启" } else { "重启就能用，播放会停几秒" };
                all.push(ask("player-ready", format!("{} 已经下载好", player.title), when.into()));
            }
            _ => {}
        }
        if options.plugin_update == "tell" && market.state == "ready" && market.updates > 0 && market.updating == 0 && market.busy.is_empty() && market.waiting.is_none() {
            let new: Vec<_> = market.items.iter().filter(|i| i.update && !i.too_old).collect();
            if !new.iter().all(|i| known(&i.item.id, &i.item.version)) {
                all.push(match new[..] {
                    [one] => ask("plugins", format!("「{}」有新版本 {}", one.item.name, one.item.version), if one.item.news.is_empty() { format!("{} → {}", one.installed, one.item.version) } else { one.item.news.clone() }),
                    _ => ask("plugins", format!("{} 个插件有新版本", new.len()), new.iter().map(|i| i.item.name.as_str()).collect::<Vec<_>>().join("、")),
                });
            }
        }
        all
    }
    pub(super) fn not_these(&mut self) -> Result<String, String> {
        let new: Vec<_> = self.new_versions().into_iter().map(|i| (i.id.clone(), i.version.clone())).collect();
        self.market.declined.extend(new);
        self.write_choices();
        Ok("ok".into())
    }
    pub(crate) fn not_this_player(&mut self) -> Result<String, String> {
        let update = self.snapshot("").update;
        let id = if update.state == "ready" { "player-ready" } else { "player" };
        self.market.declined.insert(id.into(), update.title);
        self.write_choices();
        Ok("ok".into())
    }
    pub(super) fn update_all(&mut self) -> Result<String, String> {
        match self.new_versions().len() {
            0 => Ok("插件都是最新的".into()),
            n => {
                self.start_updates(false);
                Ok(format!("正在更新 {n} 个插件"))
            }
        }
    }
    fn start_updates(&mut self, quiet: bool) {
        let left = self.new_versions().into_iter().map(|i| i.id.clone()).collect();
        self.market.upkeep.batch = Some(Batch { left, quiet, ..Default::default() });
        self.next_update();
    }
    /// The next one, once nothing is on its way and nothing waits for the user.
    fn next_update(&mut self) {
        while self.market.busy.is_empty() && self.market.waiting.is_none() {
            let Some(batch) = &mut self.market.upkeep.batch else { return };
            batch.now.clear();
            let Some(id) = batch.left.pop_front() else { break };
            batch.now = id.clone();
            if let Err(why) = self.fetch_item(&id) {
                self.not_updated(&id, &why);
            }
        }
        if self.market.busy.is_empty() && self.market.waiting.is_none() {
            let Some(b) = self.market.upkeep.batch.take() else { return };
            let mut news = Vec::new();
            if !b.done.is_empty() {
                news.push(format!("已更新{}", listed(&b.done)));
            }
            if !b.kept.is_empty() {
                news.push(format!("{}的新版本要更多权限，请在插件市场确认", listed(&b.kept)));
            }
            if !b.failed.is_empty() {
                news.push(format!("没有更新{}", b.failed.join("、")));
            }
            if !news.is_empty() {
                self.set_notice(news.join("；"));
            }
        }
    }
    fn not_updated(&mut self, name: &str, why: &str) {
        if let Some(b) = &mut self.market.upkeep.batch {
            b.failed.push(format!("「{name}」（{why}）"));
            // It is tried again when the list comes the next time.
            let id = b.now.clone();
            self.market.upkeep.told.retain(|t| t.0 != id);
        }
    }
    /// Something else is fetched instead: the one that was on its way comes after it.
    pub(super) fn step_aside(&mut self) {
        if let Some(b) = self.market.upkeep.batch.as_mut().filter(|b| !b.now.is_empty()) {
            let now = std::mem::take(&mut b.now);
            b.left.push_front(now);
        }
    }
    /// Without one that waits, `cancel` means all of them.
    pub(super) fn cancel_updates(&mut self) {
        if self.market.waiting.is_none() {
            self.market.upkeep.batch = None;
        }
    }
    /// Installing looks for news as well. The next one does not begin before this one is in place.
    pub(super) fn install_held(&mut self, waiting: &Waiting) -> Result<String, String> {
        let batch = self.market.upkeep.batch.take();
        let result = self.install(waiting);
        self.market.upkeep.batch = batch;
        result
    }
    /// A package came. Gives it back if it is not one of these.
    pub(super) fn update_came(&mut self, item: Option<&MarketItem>, result: Result<Waiting, String>) -> Option<Result<Waiting, String>> {
        let ours = |b: &&mut Batch| item.is_some_and(|i| i.id == b.now);
        let Some(quiet) = self.market.upkeep.batch.as_mut().filter(ours).map(|b| b.quiet) else { return Some(result) };
        let name = item.map(|i| i.name.clone()).unwrap_or_default();
        match result {
            Ok(w) if w.manifests.iter().any(|(_, m)| self.records.get(&m.id).is_none_or(|r| wants_more(&r.manifest, m))) => {
                if !quiet {
                    return Some(Ok(w));
                }
                self.market.upkeep.batch.as_mut()?.kept.push(name);
            }
            Ok(w) => match self.install_held(&w) {
                Ok(_) => self.market.upkeep.batch.as_mut()?.done.push(name),
                Err(why) => self.not_updated(&name, &why),
            },
            Err(why) => self.not_updated(&name, &why),
        }
        None
    }
    /// The user agreed to one that waited. True if the word about it comes at the end.
    pub(super) fn update_agreed(&mut self, name: &str) -> bool {
        let Some(b) = self.market.upkeep.batch.as_mut().filter(|b| !b.now.is_empty()) else { return false };
        b.done.push(name.to_owned());
        true
    }
}
