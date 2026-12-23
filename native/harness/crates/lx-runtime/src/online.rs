use crate::{bridge::Bridge, library::Song, Result};
use serde_json::{json, Value};
#[derive(Clone, Debug)]
pub struct Query {
    pub name: String,
    pub op: &'static str,
    pub params: Value,
}
pub enum Response {
    Songs(String, Vec<Song>, Option<Query>),
    Choices(Vec<Query>),
}
impl Query {
    pub fn search(text: &str, source: &str, lists: bool) -> Self {
        Self {
            name: format!("{} · {}", if lists { "歌单" } else { "在线" }, text),
            op: if lists { "songlistSearch" } else { "search" },
            params: json!({"text":text,"source":source,"page":1}),
        }
    }
    pub fn boards(source: &str) -> Self {
        Self {
            name: "排行榜".into(),
            op: "boards",
            params: json!({"source":source}),
        }
    }
    pub fn similar(s: &Song) -> Result<Self> {
        if matches!(&s.source,crate::library::Source::Online(v) if v["source"]=="https") {
            return Err("音频直链无法查找相似歌曲".into());
        }
        let info = if s.is_local() {
            json!({"name":s.name,"id":s.key(),"singer":s.artist,"interval":s.length,"meta":{"songId":"","albumName":s.album},"source":"local"})
        } else {
            s.info()?
        };
        Ok(Self {
            name: format!("相似歌曲 · {}", s.name),
            op: "similarSongs",
            params: json!({"musicInfo":info}),
        })
    }
    pub fn accounts() -> Self {
        Self {
            name: "平台音乐".into(),
            op: "accountLists",
            params: json!({}),
        }
    }
    pub fn queue() -> Self {
        Self {
            name: "完整版队列".into(),
            op: "queue",
            params: json!({}),
        }
    }
    pub fn run(self) -> Result<Response> {
        if self.op == "catalog" {
            return crate::catalog::run(self);
        }
        let v = Bridge::connect()?.rpc(self.op, self.params.clone())?;
        self.parse(v)
    }
    fn parse(self, mut v: Value) -> Result<Response> {
        if self.op == "boards" {
            let choices = v["list"]
                .as_array()
                .ok_or("榜单不可用")?
                .iter()
                .map(|p| Self {
                    name: p["name"].as_str().unwrap_or_default().into(),
                    op: "boardTracks",
                    params: json!({"source":p["source"],"id":p["id"],"page":1}),
                })
                .collect::<Vec<_>>();
            if choices.is_empty() {
                return Err("未找到排行榜".into());
            }
            return Ok(Response::Choices(choices));
        }
        if self.op == "accountLists" {
            let mut choices = vec![];
            for account in v.as_array().ok_or("未读取到账号")? {
                let prefix = format!(
                    "{} · {}",
                    account["sourceName"].as_str().unwrap_or_default(),
                    account["nickname"].as_str().unwrap_or_default()
                );
                if let Some(name) = account["daily"].as_str() {
                    choices.push(Self {
                        name: format!("{prefix} / {name}"),
                        op: "accountListMusics",
                        params: json!({"accountId":account["id"],"daily":true}),
                    });
                }
                for p in account["playlists"].as_array().into_iter().flatten() {
                    choices.push(Self{name:format!("{prefix} / {}",p["name"].as_str().unwrap_or_default()),op:"accountListMusics",params:json!({"accountId":account["id"],"playlistId":p["id"],"dirId":p["dirId"]})});
                }
            }
            if choices.is_empty() {
                return Err("请先在完整版登录音乐平台".into());
            }
            return Ok(Response::Choices(choices));
        }
        let mut more = None;
        let page = self.params["page"].as_u64().unwrap_or(1);
        if page < v["maxPage"].as_u64().unwrap_or(0) && page < 1000 {
            let mut next = self.clone();
            next.params["page"] = json!(page + 1);
            more = Some(next);
        }
        let list = v["list"].as_array_mut().ok_or("没有可读的在线列表")?;
        if self.op == "songlistSearch" {
            let mut choices: Vec<_> = list
                .iter()
                .map(|p| Self {
                    name: format!(
                        "{} · {}  ({})",
                        p["name"].as_str().unwrap_or_default(),
                        p["author"].as_str().unwrap_or_default(),
                        p["source"].as_str().unwrap_or_default()
                    ),
                    op: "songlistAll",
                    params: json!({"text":p["id"],"source":p["source"]}),
                })
                .collect();
            if let Some(mut next) = more {
                next.name = "下一页歌单".into();
                choices.push(next)
            }
            if choices.is_empty() {
                return Err("未搜到相关歌单".into());
            }
            return Ok(Response::Choices(choices));
        }
        let songs = list
            .drain(..)
            .map(Song::from_info)
            .collect::<Result<Vec<_>>>()?;
        Ok(Response::Songs(self.name, songs, more))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_pages_and_accounts() -> Result<()> {
        let q = Query::boards("wy");
        let Response::Choices(charts) =
            q.parse(json!({"list":[{"name":"热歌榜","id":"wy__1","source":"wy"}]}))?
        else {
            panic!()
        };
        assert_eq!(charts[0].op, "boardTracks");
        assert_eq!(charts[0].params["id"], "wy__1");
        let query = Query::search("星空", "all", false);
        let Response::Songs(_,songs,Some(next))=query.parse(json!({"maxPage":2,"list":[{"id":"kw_1","source":"kw","name":"星空","singer":"甲","meta":{"albumName":"乙"}}]}))? else{panic!()};
        assert_eq!(songs[0].album, "乙");
        assert_eq!(next.params["page"], 2);
        let Response::Choices(q)=Query::accounts().parse(json!([{"id":"example","daily":"今日推荐","playlists":[{"name":"歌单","id":"test","dirId":"3"}]}]))? else{panic!()};
        assert_eq!(q[0].params["daily"], true);
        assert_eq!(q[1].params["playlistId"], "test");
        assert_eq!(q[1].params["dirId"], "3");
        Ok(())
    }
}
