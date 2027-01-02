//! Check the screen, the list and any confirmation together before changing a library.
use lx_contract::{KernelCommand, KernelSnapshot, ListsAction};
use lx_kernel::{Kernel, Seen};
use serde_json::{json, Value};
use std::sync::Mutex;

const LOCAL: &str = "local:all";

/// Older callers also use the bare id of a library playlist. A malformed id must never mean "all" or "on screen".
pub(super) fn list_id(args: &Value) -> Result<Option<String>, String> {
    let Some(value) = args.get("list_id") else { return Ok(None) };
    let id = value.as_str().filter(|id| !id.is_empty() && id.trim() == *id).ok_or("参数无效，请指定 list_id 或省略该字段")?;
    Ok(Some(if id.contains(':') { id.into() } else { format!("native:{id}") }))
}

pub(super) fn asks_to_clear(snap: &KernelSnapshot, args: &Value, id: &str) -> Result<(), String> {
    let list = snap.playlists.iter().find(|l| l.id == id).ok_or("没有这个歌单，请重新确认 list_id")?;
    if args["user_agreed"] == true {
        return Ok(());
    }
    Err(format!("清空「{}」会移除 {} 首歌曲（音乐文件会保留），请先告诉用户，得到同意后再带上 user_agreed=true", list.name, list.count))
}

fn command(snap: &KernelSnapshot, args: &Value, op: &str) -> Result<KernelCommand, String> {
    let id = list_id(args)?;
    if let Some(id) = &id {
        match op {
            "open" | "play" | "remove" | "ask-remove" | "local" if id == LOCAL => {}
            "open" | "play" | "remove" | "ask-remove" | "add" | "put" | "sort" | "clear" | "doubles" | "arrange" | "update" | "follow" | "add-files" | "export" => {
                if !snap.playlists.iter().any(|l| l.id == *id) {
                    return Err("没有这个歌单，请用 lx_get_state 重新确认 list_id".into());
                }
            }
            // These actions always use the list on screen. Never silently ignore an explicit list.
            "album" | "place" | "queue" | "dislike" | "keep" | "relocate" if id == &snap.active_playlist_id => {}
            _ => return Err("这个操作与 list_id 不符，请确认当前列表，或先用 open 打开它".into()),
        }
    }
    match op {
        "open" => return Ok(KernelCommand::OpenPlaylist { playlist_id: id.ok_or("请指定 list_id")? }),
        "local" => return Ok(KernelCommand::OpenPlaylist { playlist_id: LOCAL.into() }),
        "album" => return Ok(KernelCommand::LoadAlbum { track_id: args["track_id"].as_str().ok_or("参数无效: track_id")?.into() }),
        _ => {}
    }
    let mut input = args.clone();
    if let Some(id) = id {
        input["list_id"] = id.into();
    }
    let mut action: ListsAction = serde_json::from_value(input).map_err(|e| format!("参数无效: {e}"))?;
    match &mut action {
        ListsAction::Add { list_id, new_list, .. } if !list_id.is_empty() && !new_list.is_empty() => return Err("list_id 和 new_list 只能指定一个".into()),
        ListsAction::Clear { list_id } => asks_to_clear(snap, args, list_id)?,
        ListsAction::Remove { list_id, confirmation, .. } => {
            // Pin the same library list for the question and the removal. Platform lists use the screen itself.
            if list_id.is_empty() && (snap.active_playlist_id.starts_with("native:") || snap.active_playlist_id == LOCAL) {
                list_id.clone_from(&snap.active_playlist_id);
            }
            // Never refresh a preview here. The user agreed to the impact of
            // the original question, even if its answer was "no other lists".
            if list_id == LOCAL && (confirmation.is_empty() || args["user_agreed"] != true) {
                return Err("请先用 ask-remove 查看受影响的歌单，得到同意后，带上相同的 who、list_id、track_ids、返回的 confirmation 和 user_agreed=true".into());
            }
        }
        ListsAction::Undo { operation_id } => {
            if operation_id.is_empty() || !snap.jobs.iter().any(|j| j.state == "undo" && j.id == *operation_id) {
                return Err("这台设备上没有这项可撤销的操作，请从当前设备 jobs 中选取 state 为 undo 的 id 作为 operation_id".into());
            }
        }
        _ => {}
    }
    Ok(KernelCommand::Lists { action })
}

pub(super) fn run<'a>(kernel: &'a Mutex<Kernel>, mut k: Seen<'a>, args: &Value) -> Result<Value, String> {
    let op = args["op"].as_str().unwrap_or("status");
    let who = k.screen();
    let mut snap = k.snapshot("MCP");
    super::check_list(args, &snap)?;
    let mut message = None;
    let mut confirmation = None;
    if op == "status" {
        if list_id(args)?.is_some_and(|id| id != snap.active_playlist_id) {
            return Err("这台设备没有打开指定的 list_id".into());
        }
    } else {
        let cmd = command(&snap, args, op)?;
        if op == "relocate" {
            drop(k.pending_relocation());
        }
        message = Some(k.execute(cmd)?);
        if op == "ask-remove" {
            confirmation = k.removal_confirmation();
        }
        if op == "relocate" {
            if let Some(receipt) = k.pending_relocation() {
                drop(k);
                message = Some(receipt.recv().map_err(|_| "重新定位已中断，请检查文件位置")??);
                // The work succeeded even if this device left while it ran. Never show a different device's state.
                let Ok(same) = lx_kernel::seen_existing(kernel, Some(&who)) else {
                    return Ok(json!({ "who": who, "message": message }));
                };
                k = same;
            }
        }
        snap = k.snapshot("MCP");
    }
    let mut result = json!({
        "who": who, "screens": k.screen_ids(), "jobs": snap.jobs, "message": message,
        "add_first": snap.lists.add_first, "playlists": *snap.playlists,
        "on_screen": snap.active_playlist_id, "title": snap.active_playlist_title, "songs": snap.tracks.len()
    });
    if let Some(receipt) = confirmation {
        result["confirmation"] = receipt.into();
    }
    Ok(result)
}
