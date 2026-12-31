//! What the player comes with, by its name on the bus.
use super::{forms::*, *};
use crate::{
    catalog::{self, plaza, words},
    comments, media,
};

/// Name, what it does, what it gets, what it gives back.
pub const ALL: [(&str, &str, &str, &str); 18] = [
    ("search", "在一个平台搜索歌曲", "{ source, text, page }", "{ songs, total }"),
    ("songlists", "在一个平台搜索歌单", "{ source, text, page, size }", "{ lists, total }"),
    ("songlist", "歌单里的歌曲", "{ source, id }", "{ name, cover, about, author, songs }"),
    ("album", "专辑里的歌曲", "{ source, id, song }", "{ name, cover, about, author, songs }"),
    ("open", "用分享链接打开歌单", "{ source, text }", "{ name, cover, about, author, songs }"),
    ("plaza", "歌单广场的一页", "{ source, sort, tag, page }", "{ lists, more }"),
    ("tags", "歌单广场的分类", "{ source }", "{ hot, groups: [{ name, tags }] }"),
    ("chart", "排行榜里的歌曲", "{ source, id }", "{ songs }"),
    ("hot", "热门搜索", "{ source }", "[文字]"),
    ("tips", "搜索时的联想", "{ source, text }", "[文字]"),
    ("url", "歌曲的播放和下载地址", "{ source, song, quality, playing }", "{ url, quality, spare }"),
    ("lyrics", "歌词", "{ source, song }", "{ lyric, translation, roman, words }"),
    ("cover", "封面地址", "{ source, song }", "网址"),
    ("comments", "评论的一页", "{ source, song, hot, page, token }", "{ list, total, next }"),
    ("next", "接下来播放哪一首", "{ mode, index, count, manual, songs, played }", "第几首，从 0 开始；null 为停止"),
    ("command:命令名", "执行任何一条播放器命令", "命令本身", "提示文字，可以没有"),
    ("mcp", "让 AI 助手调用的工具", "工具的参数", "任何内容"),
    ("menu", "歌曲右键菜单里的一项", "{ songs }", "提示文字，可以没有"),
];

fn text<'a>(v: &'a Value, name: &str) -> &'a str {
    v[name].as_str().unwrap_or_default()
}
fn page(v: &Value) -> u64 {
    v["page"].as_u64().unwrap_or(1).clamp(1, 1000)
}
/// `None` for a name that only plugins know, and for what depends on the player at this moment.
pub fn run(name: &str, args: &Value) -> Option<Result<Value>> {
    let source = text(args, "source");
    let song = || song_in(&args["song"], source);
    let run = || -> Result<Value> {
        Ok(match name {
            "search" => {
                let found = catalog::find(source, text(args, "text"), page(args))?;
                json!({ "songs": songs_out(&found.items), "total": found.total })
            }
            "songlists" => {
                let found = catalog::find_songlists(source, text(args, "text"), page(args), args["size"].as_u64().unwrap_or(30).clamp(1, 100))?;
                json!({ "lists": lists_out(&found.items), "total": found.total })
            }
            "songlist" => shared_out(&catalog::read_songlist(source, list_id(source, &args["id"]))?),
            "open" => shared_out(&catalog::open_shared(source, text(args, "text"))?),
            "plaza" => {
                let found = plaza::lists(source, text(args, "sort"), text(args, "tag"), page(args))?;
                json!({ "lists": lists_out(&found.items), "more": found.more })
            }
            "tags" => {
                let found = plaza::tags(source)?;
                let tags = |all: &[plaza::Tag]| all.iter().map(|t| json!({ "id": t.id, "name": t.name })).collect::<Vec<_>>();
                json!({ "hot": tags(&found.hot), "groups": found.groups.iter().map(|(name, all)| json!({ "name": name, "tags": tags(all) })).collect::<Vec<_>>() })
            }
            "album" => shared_out(&catalog::album(source, text(args, "id"), &song()?)?),
            "chart" => json!({ "songs": songs_out(&catalog::board_songs(source, list_id(source, &args["id"]))?) }),
            "hot" => words::hot(source)?.into(),
            "tips" => words::tips(source, text(args, "text"))?.into(),
            "url" => {
                let place = crate::attempts::find(&song()?, Some(text(args, "quality")).filter(|q| !q.is_empty()).unwrap_or("320k"), true, args["playing"] == true)?;
                json!({ "url": place.url, "spare": place.spare, "quality": place.quality })
            }
            "lyrics" => tracks_out(&Some(media::tracks_of(&song()?, true)).filter(|t| !t[0].is_empty() || !t[3].is_empty()).ok_or("没有找到歌词")?),
            "cover" => media::cover_address(&song()?.info()?).ok_or("没有找到封面")?.into(),
            _ => comments_out(&comments::page(&song()?, args["hot"] == true, page(args), text(args, "token"))?),
        })
    };
    if name == "next" {
        // The player worked it out before it asked.
        return Some(or("next", || args.clone(), Ok, || Ok(args["usual"].clone())));
    }
    let known = ALL.iter().take(14).any(|known| known.0 == name);
    known.then(run)
}
