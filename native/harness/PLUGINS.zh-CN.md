# 插件开发说明

播放器的每个功能都是插件。自己写的插件是放在 `plugins` 目录里的普通文件：不需要编译，也不用装开发工具，保存后马上生效。

最快的开始方法：打开「插件中心 → 新建插件」，选好种类和名称，播放器会生成一份能直接用的文件，改它就行。

## 一个插件由什么组成

每个插件都有一个清单文件，文件名以 `.plugin.json` 结尾。主题、布局和语言只有清单；音源和脚本另外有一个 `.js` 文件。

| 种类 | 放在哪里 | 用什么写 | 能做什么 |
| --- | --- | --- | --- |
| 主题 | `themes/名称.plugin.json` | JSON | 颜色、圆角、字体、背景图 |
| 布局 | `layouts/名称.plugin.json` | JSON | 每个部件放在哪里、侧边栏、行高、字号 |
| 界面语言 | `languages/名称.plugin.json` | JSON | 界面上每一句话的译文 |
| 音源 | `sources/名称.js` 和同名清单 | JavaScript | 给出歌曲的播放地址，格式与原版 LX Music 相同 |
| 脚本 | `scripts/名称.js` 和同名清单 | JavaScript | 跟着切歌、播放状态和歌词做事，控制播放器 |

另外还有两处：

- `overrides/`：修改官方插件的配置时，改动保存在这里。删掉对应的文件就恢复原样。
- `active-plugins.json`：记录哪些插件启用、哪些停用，由播放器自己维护。

`plugins` 目录默认和数据放在一起，也可以用 `--plugins-dir 目录` 指定。插件中心的编辑窗口里会显示每个插件的文件位置。

## 清单的写法

```json
{
  "id": "user.theme.my-theme",
  "name": "我的主题",
  "version": "1.0.0",
  "group": "theme",
  "runtime": "declarative-file",
  "author": "作者",
  "description": "一句话说明",
  "provides": ["ui.theme"],
  "permissions": [{ "kind": "pure" }],
  "config": {}
}
```

| 字段 | 说明 |
| --- | --- |
| `id` | 不能与其他插件重复。建议写成 `user.种类.名称` |
| `group` | `theme`、`layout`、`language`、`source`；脚本用 `integration`，想自己分组就写 `{ "custom": "分组名" }` |
| `runtime` | 主题、布局、语言写 `declarative-file`；音源和脚本写 `sandboxed-script` |
| `provides` | 分别是 `ui.theme`、`ui.layout`、`ui.language`、`media.source.lx`、`player.script` |
| `permissions` | 主题、布局、语言写 `pure`；脚本写允许访问的域名，见下文 |
| `config` | 插件自己的内容，每一种不同，见下文 |

清单有错误时插件不会加载，插件中心会显示原因。

## 主题

```json
{
  "id": "user.theme.forest",
  "name": "森林",
  "version": "1.0.0",
  "group": "theme",
  "runtime": "declarative-file",
  "author": "作者",
  "description": "深绿色主题",
  "provides": ["ui.theme"],
  "permissions": [{ "kind": "pure" }],
  "config": {
    "dark": true,
    "bg_canvas": "#101A16",
    "bg_sidebar": "#14211B",
    "bg_surface": "#1B2B24",
    "bg_surface_hover": "#24382F",
    "bg_footer": "#14211B",
    "border": "#2C4238",
    "text_primary": "#F1F6F3",
    "text_secondary": "#B9CAC1",
    "text_muted": "#93A79C",
    "accent": "#3FBF7F",
    "accent_soft": "#1D3D2D",
    "accent_text": "#FFFFFF",
    "radius_px": 12,
    "font_family": "Microsoft YaHei UI, PingFang SC, sans-serif",
    "picture": "",
    "dim": 70
  }
}
```

- `picture` 是背景图：`plugins` 目录里的图片路径，例如 `themes/forest.jpg`。
- `dim` 是背景色盖住图片的程度，0 到 100。

## 布局

不用手写：点「布局」按钮，拖动部件，松开就保存；再用「预设 → 保存为新预设」存成一个布局插件。把生成的文件发给别人，对方放进 `layouts` 目录就能用。

```json
{
  "id": "user.layout.mini",
  "name": "简洁布局",
  "version": "1.0.0",
  "group": "layout",
  "runtime": "declarative-file",
  "author": "作者",
  "description": "播放栏在底部，音量悬浮在右下角",
  "provides": ["ui.layout"],
  "permissions": [{ "kind": "pure" }],
  "config": {
    "transport_position": "bottom",
    "sidebar_position": "left",
    "sidebar_width": 224,
    "footer_height": 64,
    "row_height": 50,
    "font_size": 16,
    "density": "apple",
    "slots": {
      "left": ["now"],
      "center": ["controls"],
      "right": ["queue", "layout"],
      "home": ["charts", "recent", "songs"],
      "hidden": ["mcp", "speed"]
    },
    "free": { "volume": [0.98, 0.8] }
  }
}
```

`slots` 写每个区域里有哪些部件，按顺序排列：

| 区域 | 位置 |
| --- | --- |
| `left`、`center`、`right` | 播放栏的左、中、右 |
| `quick-left`、`quick-right` | 快捷栏的左、右 |
| `side` | 侧边栏底部 |
| `home` | 主页，从上到下 |
| `hidden` | 收起来，不显示 |

`free` 写悬浮在窗口里的部件，两个数字是从左到右、从上到下的位置，0 到 1。没有写到的部件留在平常的位置。

| 部件 | 名称 |
| --- | --- |
| `controls` `mode` `speed` `now` | 播放控制、播放模式、播放速度、正在播放 |
| `quality` `lyrics` `volume` `queue` `layout` | 音质、桌面歌词、音量、播放列表、布局 |
| `sound` `sleep` `output` `mcp` | 音效、定时停止、播放位置、MCP |
| `recent` `charts` `songs` | 主页的最近播放、排行榜、歌曲，只能放在主页或收起来 |

侧边栏的菜单写在 `sidebar_items` 里，每一项有 `id`、`label` 和 `visible`。

## 界面语言

```json
{
  "id": "user.language.my-english",
  "name": "My English",
  "version": "1.0.0",
  "group": "language",
  "runtime": "declarative-file",
  "author": "作者",
  "description": "在英文界面上改几句",
  "provides": ["ui.language"],
  "permissions": [{ "kind": "pure" }],
  "config": {
    "base": "en-us",
    "strings": {
      "主页": "Home",
      "已选 {} 首": "{} songs selected"
    }
  }
}
```

`base` 是没有写到的句子用哪种语言：`zh-cn`、`zh-tw` 或 `en-us`。左边写界面上的中文原文，变化的部分用 `{}` 表示。

## 音源

音源负责给出播放地址。原版 LX Music 的音源脚本不用修改，在「设置 → 音源管理」导入即可。自己写的格式如下：

```js
/**
 * @name 我的音源
 * @description 一句话说明
 * @version 1.0.0
 * @author 作者
 */
const { EVENT_NAMES, request, on, send } = globalThis.lx

const get = url => new Promise((resolve, reject) => {
  request(url, { method: 'GET', timeout: 10000 }, (err, resp) => err ? reject(err) : resolve(resp.body))
})

on(EVENT_NAMES.request, async({ source, action, info }) => {
  if (action !== 'musicUrl') throw new Error('不支持的操作')
  const data = await get(`https://example.com/url?source=${source}&id=${info.musicInfo.songmid}&quality=${info.type}`)
  return data.url
})

send(EVENT_NAMES.inited, {
  sources: {
    wy: { name: '网易云音乐', type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac'] },
  },
})
```

- 开头的注释必须有，`@name` 是显示的名称。
- 平台代号：`wy` 网易云、`tx` QQ 音乐、`kg` 酷狗、`kw` 酷我、`mg` 咪咕、`qs` 汽水、`local` 本地歌曲。
- 音质：`128k`、`320k`、`flac`、`hires`，部分平台还有 `atmos`、`master`。
- 抛出错误时，播放器会换下一个音源。

## 脚本

脚本在后台运行，可以知道正在放什么，也可以控制播放。这个例子在插件中心加一个按钮，并把正在播放的歌曲发到自己的服务器：

```js
lx.on('track', async track => {
  if (!track) return
  await lx.fetch('https://api.example.com/now', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ name: track.name, singer: track.singer }),
  })
})

lx.action('下一首', () => lx.run({ cmd: 'next-track' }))
```

对应的清单要写明脚本文件和它可以访问的域名：

```json
{
  "id": "user.integration.now-playing",
  "name": "正在播放",
  "version": "1.0.0",
  "group": "integration",
  "runtime": "sandboxed-script",
  "author": "作者",
  "description": "把正在播放的歌曲发到自己的服务器",
  "provides": ["player.script"],
  "permissions": [{ "kind": "net-domains", "scope": ["api.example.com"] }],
  "config": { "script_file": "scripts/now-playing.js" }
}
```

| 接口 | 作用 |
| --- | --- |
| `lx.on('track', 函数)` | 切歌。得到 `id`、`name`、`singer`、`album`、`duration`、`source`、`cover` |
| `lx.on('state', 函数)` | 播放、暂停、跳转、音量变化。得到 `playing`、`volume`、`position`（毫秒） |
| `lx.on('line', 函数)` | 唱到新的一句。得到 `text`、`translation`、`roman`、`time` |
| `lx.now` | 上面三项的当前值 |
| `lx.run({ cmd: … })` | 控制播放器，例如 `toggle-play`、`next-track`、`prev-track`、`set-volume`、`play-all`、`search-online` |
| `lx.action('名称', 函数)` | 在插件中心加一个按钮 |
| `lx.notice('文字')` | 显示一条提示 |
| `lx.store.get / set / delete` | 保存自己的数据，最多 256 KB |
| `lx.fetch(网址, 选项)` | 访问网络，只能访问清单里写明的域名 |
| `lx.utils` | MD5、AES、RSA、Buffer、zlib |
| `console.log` | 写到插件中心的日志 |

脚本不能读写电脑上的文件，不能取得登录信息和密码，也不能修改其他插件。

## 分享和安装

把插件的文件发给别人，对方放进自己的 `plugins` 目录下相同的位置，再到插件中心启用。音源脚本只需要 `.js` 文件，从「设置 → 音源管理」导入。

不要安装来路不明的音源：它们可以访问网络，会知道你在听什么。

## 现在还不能用文件写的插件

播放引擎、音效处理和音乐平台（搜索、歌单广场、排行榜，例如汽水音乐）是用 Rust 写在程序里的。它们也显示在插件中心，可以停用和修改配置，但增加新的要改源代码并重新编译：

- 清单在 `crates/lx-plugins-official/src/lib.rs`。
- 音乐平台的实现在 `crates/lx-runtime/src`，可以参照 `soda.rs`。
