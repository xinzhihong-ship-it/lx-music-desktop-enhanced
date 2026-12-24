//! Charts of every platform, as in the original application.
use super::*;
use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};

/// `(source, name, id)`
#[rustfmt::skip]
pub const ALL_BOARDS: &[(&str, &str, u64)] = &[
    // 网易云
    ("wy", "飙升榜", 19723756),
    ("wy", "新歌榜", 3779629),
    ("wy", "原创榜", 2884035),
    ("wy", "热歌榜", 3778678),
    ("wy", "说唱榜", 991319590),
    ("wy", "古典榜", 71384707),
    ("wy", "电音榜", 1978921795),
    ("wy", "黑胶VIP爱听榜", 5453912201),
    ("wy", "ACG榜", 71385702),
    ("wy", "韩语榜", 745956260),
    ("wy", "国电榜", 10520166),
    ("wy", "UK排行榜周榜", 180106),
    ("wy", "美国Billboard榜", 60198),
    ("wy", "Beatport全球电子舞曲榜", 3812895),
    ("wy", "KTV唛榜", 21845217),
    ("wy", "日本Oricon榜", 60131),
    ("wy", "欧美热歌榜", 2809513713),
    ("wy", "欧美新歌榜", 2809577409),
    ("wy", "法国 NRJ Vos Hits 周榜", 27135204),
    ("wy", "ACG动画榜", 3001835560),
    ("wy", "ACG游戏榜", 3001795926),
    ("wy", "ACG VOCALOID榜", 3001890046),
    ("wy", "中国新乡村音乐排行榜", 3112516681),
    ("wy", "日语榜", 5059644681),
    ("wy", "摇滚榜", 5059633707),
    ("wy", "国风榜", 5059642708),
    ("wy", "潜力爆款榜", 5338990334),
    ("wy", "民谣榜", 5059661515),
    ("wy", "听歌识曲榜", 6688069460),
    ("wy", "网络热歌榜", 6723173524),
    ("wy", "俄语榜", 6732051320),
    ("wy", "越南语榜", 6732014811),
    ("wy", "中文DJ榜", 6886768100),
    ("wy", "俄罗斯top hit流行音乐榜", 6939992364),
    ("wy", "泰语榜", 7095271308),
    ("wy", "BEAT排行榜", 7356827205),
    ("wy", "编辑推荐榜", 7325478166),
    ("wy", "LOOK直播歌曲榜", 7603212484),
    ("wy", "赏音榜", 7775163417),
    ("wy", "黑胶VIP新歌榜", 7785123708),
    ("wy", "黑胶VIP热歌榜", 7785066739),
    ("wy", "黑胶VIP爱搜榜", 7785091694),
    // QQ
    ("tx", "流行指数榜", 4),
    ("tx", "热歌榜", 26),
    ("tx", "新歌榜", 27),
    ("tx", "飙升榜", 62),
    ("tx", "说唱榜", 58),
    ("tx", "喜力电音榜", 57),
    ("tx", "网络歌曲榜", 28),
    ("tx", "内地榜", 5),
    ("tx", "欧美榜", 3),
    ("tx", "香港地区榜", 59),
    ("tx", "韩国榜", 16),
    ("tx", "抖快榜", 60),
    ("tx", "影视金曲榜", 29),
    ("tx", "日本榜", 17),
    ("tx", "腾讯音乐人原创榜", 52),
    ("tx", "K歌金曲榜", 36),
    ("tx", "台湾地区榜", 61),
    ("tx", "DJ舞曲榜", 63),
    ("tx", "综艺新歌榜", 64),
    ("tx", "国风热歌榜", 65),
    ("tx", "听歌识曲榜", 67),
    ("tx", "动漫音乐榜", 72),
    ("tx", "游戏音乐榜", 73),
    ("tx", "有声榜", 75),
    ("tx", "校园音乐人排行榜", 131),
    // 酷狗
    ("kg", "TOP500", 8888),
    ("kg", "飙升榜", 6666),
    ("kg", "蜂鸟流行音乐榜", 59703),
    ("kg", "抖音热歌榜", 52144),
    ("kg", "快手热歌榜", 52767),
    ("kg", "DJ热歌榜", 24971),
    ("kg", "网络红歌榜", 23784),
    ("kg", "说唱先锋榜", 44412),
    ("kg", "内地榜", 31308),
    ("kg", "电音榜", 33160),
    ("kg", "香港地区榜", 31313),
    ("kg", "民谣榜", 51341),
    ("kg", "台湾地区榜", 54848),
    ("kg", "欧美榜", 31310),
    ("kg", "ACG新歌榜", 33162),
    ("kg", "韩国榜", 31311),
    ("kg", "日本榜", 31312),
    ("kg", "80后热歌榜", 49225),
    ("kg", "90后热歌榜", 49223),
    ("kg", "00后热歌榜", 49224),
    ("kg", "粤语金曲榜", 33165),
    ("kg", "欧美金曲榜", 33166),
    ("kg", "影视金曲榜", 33163),
    ("kg", "伤感榜", 51340),
    ("kg", "会员专享榜", 35811),
    ("kg", "雷达榜", 37361),
    ("kg", "分享榜", 21101),
    ("kg", "综艺新歌榜", 46910),
    ("kg", "酷狗音乐人原创榜", 30972),
    ("kg", "闽南语榜", 60170),
    ("kg", "儿歌榜", 65234),
    ("kg", "美国BillBoard榜", 4681),
    ("kg", "Beatport电子舞曲榜", 25028),
    ("kg", "英国单曲榜", 4680),
    ("kg", "韩国Melon音乐榜", 38623),
    ("kg", "joox本地热歌榜", 42807),
    ("kg", "小语种热歌榜", 36107),
    ("kg", "日本公信榜", 4673),
    ("kg", "日本SPACE SHOWER榜", 46868),
    ("kg", "KKBOX风云榜", 42808),
    ("kg", "越南语榜", 60171),
    ("kg", "泰语榜", 60172),
    ("kg", "R&B榜", 59895),
    ("kg", "摇滚榜", 59896),
    ("kg", "爵士榜", 59897),
    ("kg", "乡村音乐榜", 59898),
    ("kg", "纯音乐榜", 59900),
    ("kg", "古典榜", 59899),
    ("kg", "5sing音乐榜", 22603),
    ("kg", "繁星音乐榜", 21335),
    ("kg", "古风新歌榜", 33161),
    // 酷我
    ("kw", "飙升榜", 93),
    ("kw", "新歌榜", 17),
    ("kw", "热歌榜", 16),
    ("kw", "抖音热歌榜", 158),
    ("kw", "铃声榜", 292),
    ("kw", "热评榜", 284),
    ("kw", "ACG新歌榜", 290),
    ("kw", "台湾KKBOX榜", 286),
    ("kw", "冬日暖心榜", 279),
    ("kw", "巴士随身听榜", 281),
    ("kw", "KTV点唱榜", 255),
    ("kw", "家务进行曲榜", 280),
    ("kw", "熬夜修仙榜", 282),
    ("kw", "枕边轻音乐榜", 283),
    ("kw", "古风音乐榜", 278),
    ("kw", "Vlog音乐榜", 264),
    ("kw", "电音榜", 242),
    ("kw", "流行趋势榜", 187),
    ("kw", "现场音乐榜", 204),
    ("kw", "ACG神曲榜", 186),
    ("kw", "最强翻唱榜", 185),
    ("kw", "经典怀旧榜", 26),
    ("kw", "华语榜", 104),
    ("kw", "粤语榜", 182),
    ("kw", "欧美榜", 22),
    ("kw", "韩语榜", 184),
    ("kw", "日语榜", 183),
    ("kw", "会员畅听榜", 145),
    ("kw", "网红新歌榜", 153),
    ("kw", "影视金曲榜", 64),
    ("kw", "DJ嗨歌榜", 176),
    ("kw", "真声音", 106),
    ("kw", "Billboard榜", 12),
    ("kw", "iTunes音乐榜", 49),
    ("kw", "beatport电音榜", 180),
    ("kw", "英国UK榜", 13),
    ("kw", "百大DJ榜", 164),
    ("kw", "YouTube音乐排行榜", 246),
    ("kw", "韩国Genie榜", 265),
    ("kw", "韩国M-net榜", 14),
    ("kw", "香港电台榜", 8),
    ("kw", "日本公信榜", 15),
    ("kw", "腾讯音乐人原创榜", 151),
    // 咪咕
    ("mg", "新歌榜", 27553319),
    ("mg", "热歌榜", 27186466),
    ("mg", "原创榜", 27553408),
    ("mg", "音乐风向榜", 75959118),
    ("mg", "彩铃分贝榜", 76557036),
    ("mg", "会员臻爱榜", 76557745),
    ("mg", "港台榜", 23189800),
    ("mg", "内地榜", 23189399),
    ("mg", "欧美榜", 19190036),
    ("mg", "国风金曲榜", 83176390),
    // 汽水音乐, numbered by `soda`
    ("qs", "热歌榜", 1),
    ("qs", "新歌榜", 2),
    ("qs", "欧美榜", 3),
    ("qs", "音乐人歌曲榜", 4),
];

/// Kuwo encrypts what this address takes and gives.
fn kw_page(id: u64, page: u64) -> Result<Value> {
    const KEY: [u8; 16] = [112, 87, 39, 61, 199, 250, 41, 191, 57, 68, 45, 114, 221, 94, 140, 228];
    const APP: &str = "y67sprxhhpws";
    let cipher = aes::Aes128::new(&KEY.into());
    let mut data = json!({"uid":"","devId":"","sFrom":"kuwo_sdk","user_type":"AP","carSource":"kwplayercar_ar_6.0.1.0_apk_keluze.apk",
        "id":id.to_string(),"pn":page - 1,"rn":100}).to_string().into_bytes();
    let fill = 16 - data.len() % 16;
    data.extend(vec![fill as u8; fill]);
    for block in data.chunks_exact_mut(16) {
        cipher.encrypt_block(GenericArray::from_mut_slice(block));
    }
    let data = BASE64.encode(data);
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis();
    let sign = md5_hex(format!("{APP}{data}{time}").as_bytes()).to_uppercase();
    let url = format!("https://wbd.kuwo.cn/api/bd/bang/bang_info?data={}&time={time}&appId={APP}&sign={sign}", net::encode(&data));
    let raw = net::catalog_fetch(&url, "GET", "", &[], 10 * 1024 * 1024)?;
    let text = crate::sync::wire::unescape(std::str::from_utf8(&raw)?.trim());
    let mut data = BASE64.decode(text).map_err(|_| "酷我榜单格式无法解析")?;
    for block in data.chunks_exact_mut(16) {
        cipher.decrypt_block(GenericArray::from_mut_slice(block));
    }
    let fill = data.last().copied().unwrap_or_default().into();
    data.truncate(data.len().saturating_sub(fill));
    let mut answer: Value = serde_json::from_slice(&data).map_err(|_| "酷我榜单格式无法解析")?;
    Ok(answer["data"].take())
}
fn tx_board(id: u64) -> Result<Value> {
    let body = json!({
        "toplist": { "module": "musicToplist.ToplistInfoServer", "method": "GetDetail", "param": { "topid": id, "num": 300, "period": "" } },
        "comm": { "uin": 0, "format": "json", "ct": 20, "cv": 1859 }
    });
    let head = "User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64)\r\nContent-Type: application/json; charset=utf-8\r\n";
    let raw = net::catalog_fetch("https://u.y.qq.com/cgi-bin/musicu.fcg", "POST", head, body.to_string().as_bytes(), 10 * 1024 * 1024)?;
    let mut answer: Value = serde_json::from_slice(&raw).map_err(|_| "QQ榜单格式无法解析")?;
    Ok(answer["toplist"]["data"]["songInfoList"].take())
}

/// Every song of a chart. Blocks.
pub fn board_songs(source: &str, id: u64) -> Result<Vec<Song>> {
    bus::or("chart", || json!({ "source": source, "id": bus::list_text(source, id) }), |v| Ok(bus::page_in(&v, source, 1)?.items), || board_here(source, id))
}
fn board_here(source: &str, id: u64) -> Result<Vec<Song>> {
    let mut songs = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut add = |rows: &Value, parse: fn(&Value) -> Option<Song>| {
        let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
        songs.extend(rows.iter().filter_map(parse).filter(|s| seen.insert(s.key())));
        rows.len()
    };
    match source {
        "wy" => return Ok(songlists::read("wy", id)?.songs),
        "qs" => songs = crate::soda::chart(id)?,
        "tx" => {
            add(&tx_board(id)?, tx_song);
        }
        "mg" => {
            let v = json_url(&format!("https://app.c.nf.migu.cn/MIGUM2.0/v1.0/content/querycontentbyId.do?columnId={id}&needAll=0"))?;
            let rows = v["columnInfo"]["contents"].as_array().into_iter().flatten().map(|m| m["objectInfo"].clone()).collect();
            add(&Value::Array(rows), mg_song);
        }
        "kg" | "kw" => {
            for page in 1..=20 {
                let (v, rows, parse): (Value, &str, fn(&Value) -> Option<Song>) = if source == "kw" {
                    (kw_page(id, page)?, "/musiclist", kw)
                } else {
                    (json_url(&format!("http://mobilecdnbj.kugou.com/api/v3/rank/song?version=9108&ranktype=1&plat=0&pagesize=100&area_code=1&page={page}&rankid={id}&with_res_tag=0&show_portrait_mv=1"))?, "/data/info", kg_song)
                };
                let total = v.pointer(if source == "kw" { "/total" } else { "/data/total" }).and_then(number).unwrap_or_default();
                if add(v.pointer(rows).unwrap_or(&Value::Null), parse) == 0 || page * 100 >= total {
                    break;
                }
            }
        }
        _ => return Err("不支持该榜单平台".into()),
    }
    if songs.is_empty() {
        return Err(format!("{}榜单暂不可用", platform_label(source)).into());
    }
    Ok(songs)
}

#[test]
#[ignore = "contacts public catalogs"]
fn every_chart_opens() {
    let work = std::sync::Mutex::new(ALL_BOARDS.iter());
    let bad = std::sync::Mutex::new(Vec::new());
    let sizes = std::sync::Mutex::new(std::collections::BTreeMap::<&str, Vec<usize>>::new());
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| loop {
                let Some(b) = work.lock().unwrap().next() else { return };
                match board_songs(b.0, b.2) {
                    Ok(s) if s.iter().filter(|s| s.artist.is_empty()).count() * 10 > s.len() => bad.lock().unwrap().push(format!("{} {} {}: 没有歌手", b.0, b.1, b.2)),
                    Ok(s) => sizes.lock().unwrap().entry(b.0).or_default().push(s.len()),
                    Err(e) => bad.lock().unwrap().push(format!("{} {} {}: {e}", b.0, b.1, b.2)),
                }
            });
        }
    });
    eprintln!("{:?}\n{:#?}", sizes.lock().unwrap(), bad.lock().unwrap());
    let sizes = sizes.lock().unwrap();
    let song = board_songs("kw", 93).unwrap().remove(0);
    eprintln!("{song:?}");
    let song = board_songs("mg", 27186466).unwrap().remove(0);
    eprintln!("{song:?}");
    assert!(["wy", "tx", "kg", "kw", "mg", "qs"].iter().all(|s| sizes.contains_key(s)));
}
