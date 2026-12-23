use super::*;
use std::io::{BufRead, Read, Write};

/// Tests share the list of enabled scripts.
static ONE: Mutex<()> = Mutex::new(());

fn script(name: &str, code: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lx-source-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.js"));
    std::fs::write(&path, format!("/**\n * @name 测试源\n * @version 1.2.3\n */\n{code}")).unwrap();
    path
}
fn ask_once(path: &Path, source: &str, info: Value) -> std::result::Result<Value, String> {
    ask(path, source, "musicUrl", info).map_err(|e| e.to_string())
}
const READY: &str = "lx.send(lx.EVENT_NAMES.inited, { sources: { wy: { type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac24bit', 'bad'] }, xx: { type: 'music' }, local: { type: 'music', actions: ['lyric', 'other'], qualitys: [] } } });";

#[test]
fn a_script_answers_and_cannot_leave() {
    let _one = locked(&ONE);
    let path = script("plain", &format!(r#"
const {{ EVENT_NAMES, on, currentScriptInfo: me }} = globalThis.lx
for (const name of ['require', 'process', 'module', 'fetch', 'host', 'std', 'os', 'Worker', 'import']) if (name in globalThis) throw new Error('found ' + name)
if (lx.request.constructor('return typeof process')() !== 'undefined') throw new Error('found process')
let calls = 0
on(EVENT_NAMES.request, async({{ source, action, info }}) => {{
  await new Promise(resolve => setTimeout(resolve, 20))
  if (info.type === 'fail') throw new Error('nothing here')
  return ['https://cdn.example.com', me.name, me.version, source, action, info.musicInfo.hash ?? info.musicInfo.songmid, ++calls].join('/')
}})
{READY}"#));
    let state = probe(&path).unwrap();
    assert_eq!(state.platforms.keys().collect::<Vec<_>>(), ["local", "wy"]);
    assert_eq!(state.platforms["wy"].qualities, ["128k", "320k", "flac24bit"]);
    assert_eq!(state.platforms["local"].actions, ["lyric"]);
    let song = json!({"id": "wy_42", "name": "n", "meta": {"songId": 42, "hash": ""}});
    let info = json!({"type": "128k", "musicInfo": old_form("wy", &song)});
    // The same engine answers again.
    assert_eq!(ask_once(&path, "wy", info.clone()).unwrap(), "https://cdn.example.com/测试源/1.2.3/wy/musicUrl/42/1");
    assert_eq!(ask_once(&path, "wy", info).unwrap(), "https://cdn.example.com/测试源/1.2.3/wy/musicUrl/42/2");
    assert_eq!(ask_once(&path, "wy", json!({"type": "fail"})).unwrap_err(), "nothing here");
    // A changed file starts anew.
    std::thread::sleep(Duration::from_millis(20));
    script("plain", &format!("lx.on('request', () => Promise.resolve('new'));{READY}"));
    assert_eq!(ask_once(&path, "wy", json!({})).unwrap(), "new");
}
#[test]
fn globals_work_like_in_a_browser() {
    let _one = locked(&ONE);
    let path = script("globals", &format!(r#"
const same = (a, b) => {{ if (JSON.stringify(a) !== JSON.stringify(b)) throw new Error(JSON.stringify(a) + ' is not ' + JSON.stringify(b)) }}
const {{ buffer, crypto, zlib }} = lx.utils
lx.on('request', async() => {{
  same(buffer.bufToString(buffer.from('你好'), 'hex'), 'e4bda0e5a5bd')
  same(buffer.bufToString(buffer.from('5L2g5aW9', 'base64'), 'utf8'), '你好')
  same(buffer.from([1, 2, 300]).toString('base64'), 'AQIs')
  same(buffer.bufToString(crypto.aesEncrypt(buffer.from('你好'), 'aes-128-cbc', '0123456789abcdef', 'fedcba9876543210'), 'hex'), '84fa90568e695ceb77afd8d5bb60b0e5')
  same(crypto.md5('你好'), '7eca689f0d3389d9dea66ae112e5cfd7')
  same(crypto.randomBytes(100).length, 100)
  const text = 'x'.repeat(100000)
  same(buffer.bufToString(await zlib.inflate(await zlib.deflate(text)), 'utf8') === text, true)
  same(btoa(atob('5L2g5aW9')), '5L2g5aW9')
  same(Buffer.concat([Buffer.from('ab'), new Uint8Array([99])]).toString(), 'abc')
  const b = Buffer.alloc(8); b.writeUInt32BE(0x01020304, 0); b.writeInt32LE(-2, 4)
  same([b.toString('hex'), b.readUInt32BE(0), b.readInt32LE(4), b.slice(0, 2).length, b.indexOf(4)], ['01020304feffffff', 0x01020304, -2, 2, 3])
  const url = new URL('../b/歌?q=1&w=a%20b#top', 'https://User:pw@Example.com:8443/x/y/z?old')
  same([url.href, url.host, url.searchParams.get('w')], ['https://example.com:8443/x/b/%E6%AD%8C?q=1&w=a%20b#top', 'example.com:8443', 'a b'])
  url.searchParams.set('q', '中 文'); same(url.search, '?q=%E4%B8%AD+%E6%96%87&w=a+b')
  same(new URLSearchParams({{ a: 1, b: '&' }}).toString(), 'a=1&b=%26')
  same(new TextDecoder('gbk').decode(new Uint8Array([0xc4, 0xe3])), '你')
  let ticks = 0
  await new Promise(resolve => {{ const id = setInterval(() => {{ if (++ticks === 3) {{ clearInterval(id); resolve() }} }}, 1) }})
  same([ticks, window === globalThis, typeof navigator.userAgent, /^[\da-f-]{{36}}$/.test(globalThis.crypto.randomUUID())], [3, true, 'string', true])
  return 'done'
}})
{READY}"#));
    assert_eq!(ask_once(&path, "wy", json!({})).unwrap(), "done");
}
#[test]
fn bad_scripts_do_no_harm() {
    let _one = locked(&ONE);
    let error = |name: &str, code: &str| probe(&script(name, code)).unwrap_err().to_string();
    assert!(error("syntax", "let = = 1").contains("unexpected token"), "{}", error("syntax", "let = = 1"));
    assert_eq!(error("throws", "throw new Error('no key')"), "no key");
    assert_eq!(error("late", "setTimeout(() => { throw new Error('late') }, 5)"), "late");
    assert_eq!(error("empty", "lx.send('inited')"), "Missing required parameter init info");
    assert!(error("deep", "const f = () => f() + 1; f()").contains("stack"));
    assert!(error("memory", "const all = []; while (true) all.push(new Uint8Array(1e7).fill(1))").contains("memory"));
    let path = script("escape", &format!("lx.on('request', async() => {{ const make = lx.utils.buffer.from.constructor; return typeof make('return this')().process }});{READY}"));
    assert_eq!(ask_once(&path, "wy", json!({})).unwrap(), "undefined");
}
#[test]
fn an_endless_script_is_stopped() {
    let _one = locked(&ONE);
    let started = Instant::now();
    assert_eq!(probe(&script("endless", "while (true) {}")).unwrap_err().to_string(), "脚本运行时间过长");
    assert!(started.elapsed() < Duration::from_secs(12));
}
/// Answers every request with what it received.
fn echo() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let (mut first, mut line, mut size, mut kind) = (String::new(), String::new(), 0, String::new());
            reader.read_line(&mut first).unwrap();
            while reader.read_line(&mut line).unwrap() > 2 {
                let lower = line.to_lowercase();
                if let Some(n) = lower.strip_prefix("content-length:") {
                    size = n.trim().parse().unwrap();
                } else if let Some(k) = lower.strip_prefix("content-type:") {
                    kind = k.trim().into();
                }
                line.clear();
            }
            let mut body = vec![0; size];
            reader.read_exact(&mut body).unwrap();
            let answer = json!({"line": first.trim(), "type": kind, "body": String::from_utf8_lossy(&body)}).to_string();
            let packed = codec::deflate(answer.as_bytes()).unwrap();
            let (status, extra, data) = if first.contains("/moved") { ("302 Found", "Location: /other\r\n", &[][..]) } else { ("200 Fine", "Content-Encoding: deflate\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\n", &packed[..]) };
            write!(stream, "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n", data.len()).unwrap();
            stream.write_all(data).unwrap();
        }
    });
    address
}
#[test]
#[cfg(windows)]
fn requests_follow_the_rules_of_needle() {
    let _one = locked(&ONE);
    let path = script("net", &format!(r#"
const ask = (url, options) => new Promise((resolve, reject) => lx.request(url, options, (error, response, body) => {{ if (error) reject(error); else resolve([response, body]) }}))
lx.on('request', async({{ info: {{ base }} }}) => {{
  const out = []
  const [first, body] = await ask(base + '/a?x=1', {{ method: 'POST', headers: {{ 'Content-Type': 'application/json' }}, body: {{ a: '中' }} }})
  out.push([first.statusCode, first.statusMessage, first.headers['set-cookie'], first.body === body, body])
  out.push((await ask(base + '/b', {{ method: 'post', form: {{ a: 'x y', b: [1, 2] }} }}))[1])
  out.push((await ask(base + '/c?gone=1', {{ body: {{ q: 1 }} }}))[1].line)
  const [moved] = await ask(base + '/moved', {{}})
  out.push([moved.statusCode, moved.headers.location])
  const cancel = lx.request(base + '/d', () => {{ throw new Error('cancelled requests do not answer') }})
  cancel()
  out.push(await ask('http://127.0.0.1:1/', {{ timeout: 3000 }}).then(() => 'open', () => 'refused'))
  return out
}})
{READY}"#));
    let out = ask_once(&path, "wy", json!({"base": echo()})).unwrap();
    assert_eq!(out[0], json!([200, "Fine", ["a=1", "b=2"], true, {"line": "POST /a?x=1 HTTP/1.1", "type": "application/json", "body": "{\"a\":\"中\"}"}]));
    assert_eq!(out[1], json!({"line": "POST /b HTTP/1.1", "type": "application/x-www-form-urlencoded", "body": "a=x%20y&b[]=1&b[]=2"}));
    assert_eq!(out[2], "GET /c?q=1 HTTP/1.1");
    assert_eq!(out[3], json!([302, "/other"]));
    assert_eq!(out[4], "refused");
}
#[test]
fn quality_goes_down_step_by_step() {
    let song = |all: &[&str]| all.iter().map(|q| (q.to_string(), json!({}))).collect::<Map<_, _>>();
    let source = |all: &[&str]| all.iter().map(|q| q.to_string()).collect::<Vec<_>>();
    let all = source(&["128k", "320k", "flac", "hires", "atmos", "master"]);
    assert_eq!(qualities("master", &song(&["128k", "flac", "flac24bit"]), &all), ["hires", "flac", "128k"]);
    assert_eq!(qualities("hires", &song(&["128k", "320k", "hires", "master"]), &source(&["128k", "flac24bit"])), ["flac24bit", "128k"]);
    assert_eq!(qualities("320k", &song(&["flac"]), &all), ["128k"]);
    assert_eq!(qualities("flac", &Map::new(), &all), ["flac", "320k", "128k"]);
}
#[test]
fn resolving_uses_the_first_script_that_has_the_song() {
    let _one = locked(&ONE);
    let empty = script("a-empty", "lx.on('request', () => Promise.reject(new Error('gone')));lx.send('inited', { sources: { tx: { type: 'music', actions: ['musicUrl'], qualitys: ['128k'] } } })");
    let full = script("b-full", &format!("lx.on('request', async({{ info }}) => {{ if (info.type !== '128k') throw new Error('too good'); return 'http://a.example.com/' + info.type }});{READY}"));
    set_active_scripts(vec![empty.clone(), full.clone()]);
    set_preferred_script_stem("auto");
    set_preferred_quality("master");
    let resolve = |source: &str| {
        let song = crate::library::Song::from_info(json!({"id": "x_1", "name": "a", "singer": "b", "source": source, "meta": {"_qualitys": {"128k": {}, "320k": {}}}})).unwrap();
        crate::attempts::find(&song, &preferred_quality(), false, false)
    };
    let found = resolve("wy").unwrap();
    assert_eq!((found.url.as_str(), found.quality.as_str()), ("http://a.example.com/128k", "128k"));
    assert_eq!(resolve("tx").unwrap_err().to_string(), "音源「a-empty」：gone");
    assert!(covers("tx") && !covers("kg"));
    set_preferred_script_stem("public");
    assert!(!covers("tx") && resolve("wy").is_err());
    set_preferred_script_stem("auto");
    set_preferred_quality("320k");
    set_active_scripts(vec![]);
    assert_eq!(state(&full), State::default());
}
#[cfg(windows)]
#[test]
fn the_source_test_judges_files() {
    let _one = locked(&ONE);
    // 16 bit whatever is asked for, and nothing at 320k.
    let body = crate::transfer::tests::wave();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let head = std::io::BufReader::new(&stream).lines().map_while(|l| l.ok()).take_while(|l| !l.is_empty()).collect::<Vec<_>>();
            let status = if head[0].contains("320k") { "404 Not Found" } else { "200 OK" };
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            let _ = stream.write_all(&body);
        }
    });
    let path = script("levels", &format!(
        "lx.on('request', async({{ info }}) => {{ if (info.type === 'hires') throw new Error('no key for https://x.example/?key=1 here'); return '{base}/' + info.type }});
        lx.send('inited', {{ sources: {{ wy: {{ type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac', 'hires', 'atmos', 'master'] }} }} }})"));
    let song = crate::catalog::wy(&json!({"id": 5, "name": "n", "ar": [{"name": "s"}], "al": {"name": "a", "id": 1}, "dt": 1000})).unwrap();
    let info = song.info().unwrap();
    assert_eq!(info["source"], "wy");
    check::try_one("测试源", &path, "wy", song);
    let report = check::report().unwrap();
    let block = &report.blocks[0];
    let line = |name: &str| {
        let row = block.rows.iter().find(|r| r.level == name).unwrap();
        (row.kind, row.got, row.detail.clone())
    };
    use check::Kind::*;
    assert_eq!(line("标准"), (Pass, Some("128k"), "WAV · 8kHz · 16bit · 0.0MB".into()));
    assert_eq!(line("较高").0, Unsupported);
    assert_eq!(line("极高"), (Failed, None, "服务器返回 HTTP 404".into()));
    assert_eq!(line("无损").0, Pass);
    assert_eq!(line("Hi-Res"), (Failed, None, "no key for [地址已隐藏] here".into()));
    assert_eq!((line("超清母带").0, line("超清母带").1), (Less, Some("flac")));
    assert_eq!(line("杜比全景声").0, Unknown);
    assert_eq!(block.best(), Some(("flac", false)));
}
