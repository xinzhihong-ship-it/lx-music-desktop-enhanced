# 插件开发说明

播放器是一个底座：上面的每个操作、每种内容、每块界面都有名字，插件可以按名字换掉、改掉或在旁边加新的。程序自带的只是默认的做法。自己写的插件是放在 `plugins` 目录里的普通文件：不需要编译，也不用装开发工具，保存后马上生效。

最快的开始方法：打开「插件中心 → 新建插件」，选好种类和名称，播放器会生成一份能直接用的文件，改它就行。

## 一个插件由什么组成

每个插件都有一个清单文件，文件名以 `.plugin.json` 结尾。主题、布局、语言和字体只有清单；音源和脚本另外有一个 `.js` 文件。

| 种类 | 放在哪里 | 用什么写 | 能做什么 |
| --- | --- | --- | --- |
| 主题 | `themes/名称.plugin.json` | JSON | 颜色、圆角、字体、背景图片或视频 |
| 布局 | `layouts/名称.plugin.json` | JSON | 每个部件放在哪里、侧边栏、行高、字号 |
| 界面语言 | `languages/名称.plugin.json` | JSON | 界面上每一句话的译文 |
| 字体 | `fonts/名称.plugin.json`，可以带一个字体文件 | JSON | 整个界面用哪种字体 |
| 音源 | `sources/名称.js` 和同名清单 | JavaScript | 给出歌曲的播放地址，格式与原版 LX Music 相同 |
| 脚本 | `scripts/名称.js` 和同名清单 | JavaScript | 加页面和按钮、改界面、接管任何操作、加音乐平台、播放模式和播放引擎、运行电脑上的程序、给别的插件提供接口 |

另外还有两处：

- `overrides/`：修改官方插件的配置时，改动保存在这里，保存后立即生效。删掉对应的文件就恢复原样。写错时会指出第几行，继续使用上一次正确的配置。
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
| `group` | `theme`、`layout`、`language`、`font`、`source`；脚本用 `integration`，想自己分组就写 `{ "custom": "分组名" }` |
| `runtime` | 主题、布局、语言、字体写 `declarative-file`；音源和脚本写 `sandboxed-script` |
| `provides` | 分别是 `ui.theme`、`ui.layout`、`ui.language`、`ui.font`、`media.source.lx`、`player.script` |
| `permissions` | 主题、布局、语言、字体写 `pure`；脚本写允许访问的域名，见下文 |
| `config` | 插件自己的内容，每一种不同，见下文 |

`group` 是作者定的分类。使用的人还可以在插件中心新建自己的分类，把任意插件放进去，不影响原来的分类；别人写的插件也可以直接移动到播放器的其他分类里，保存在 `active-plugins.json` 的 `places`，不改插件文件。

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

- `picture` 是背景：`plugins` 目录里的文件路径，例如 `themes/forest.jpg`。图片可以是 JPG、PNG、WebP、GIF，视频可以是 MP4、MOV、WebM，最好用 H.264 编码的 MP4，每个系统都能放。视频没有声音。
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

## 字体

```json
{
  "id": "user.font.wenkai",
  "name": "霞鹜文楷",
  "version": "1.0.0",
  "group": "font",
  "runtime": "declarative-file",
  "author": "作者",
  "description": "界面换成楷体，没有安装时用微软雅黑。",
  "provides": ["ui.font"],
  "permissions": [{ "kind": "pure" }],
  "config": {
    "font_family": "LXGW WenKai, 霞鹜文楷, Microsoft YaHei UI"
  }
}
```

- `font_family` 是字体名称，可以写几个，用逗号分开，前面的优先。缺少的字由主题的字体补上。
- 要自带字体文件，就把 `.ttf`、`.otf` 或 `.ttc` 放进 `fonts` 目录，再加一行 `"font_file": "fonts/文件名.ttf"`，`font_family` 写这个字体自己的名称。在「设置 › 外观 › 字体」里点「导入字体文件…」会自动写好这些。
- 分享字体文件前，先看它的授权是否允许。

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
| `lx.fetch(网址, 选项)` | 访问网络，只能访问清单里写明的域名，写 `"*"` 就是任何网站 |
| `lx.utils` | MD5、AES、RSA、Buffer、zlib |
| `console.log` | 写到插件中心的日志 |

脚本不能读写电脑上的文件，不能取得登录信息和密码，也不能修改其他插件。

`lx.run` 平时能做播放、歌单和歌词方面的事。下载、改外观这类命令要先写进清单：`{ "kind": "commands", "scope": ["download"] }`。

## 加页面、按钮和菜单

```js
let step = 0.5

lx.page({
  id: 'tools', name: '我的工具', icon: '收藏', at: '左下角', after: '设置',
  show: () => [
    '这一页由插件画出来，网页、Mac 和 Windows 上都能用。',
    { name: '每次移动', choice: [[0.1, '0.1 秒'], [0.5, '0.5 秒']], value: step, do: v => { step = v } },
    { name: '音量', slider: [0, 100, 5], value: lx.now.volume, unit: '%', do: { cmd: 'set-volume', volume: '$value' } },
    { buttons: [{ name: '下一首', do: 'next-track' }] },
  ],
})

lx.add('歌曲菜单', { name: '复制歌名', do: (_, about) => about.song.name })
lx.add('播放栏', { name: '随便听听', do: 'play-all' })
lx.add('设置 › 播放 › 声音', { name: '我的开关', switch: true, do: on => { console.log(on) } })
```

`lx.page` 加一页。`pages: [ … ]` 写几个子页面，就会显示成几个标签；`at: false` 的页面不放进菜单，由别的地方打开；`every: 5` 每 5 秒重新画一次。`show` 返回要显示的内容，可以等网络请求完成再返回。

`at` 和 `lx.add` 的第一项写位置：`侧栏`、`左下角`、`播放栏`、`歌词`、`主页`、`歌曲菜单`、`歌单菜单`，或者界面上任何一个名称，例如 `设置 › 外观 › 字体`。`before`、`after` 写放在谁的前面或后面。

| 内容 | 写法 |
| --- | --- |
| 文字、标题、分组 | `'文字'`、`{ title }`、`{ group: '标题', items: [ … ] }` |
| 一行 | `{ name, note, icon, … }`，右边可以带下面的一种控件 |
| 控件 | `input: '内容'`、`switch: true`、`choice: [[值, '名称'], …]`、`slider: [最小, 最大, 每步]`、`color: '#ff8800'`、`button: '名称'` |
| 一排按钮、进度 | `{ buttons: [ … ] }`、`{ progress: 0.4, name }` |
| 歌曲、封面墙、图片 | `{ songs: [ … ] }`、`{ tiles: [ … ] }`、`{ image: 网址 }` |
| 自己的网页 | `{ html: '…', data, height, do: 收到的内容 => … }`，见下文 |

`do` 是点了或改了以后做什么：一个函数，一条命令的名称，或一条命令 `{ cmd: … }`（`'$value'` 换成新的值）。函数返回文字就显示成提示。`page: '页面 id'` 打开另一页，`args` 传给它的 `show`。内容变了以后，页面会自动重画，也可以自己调用 `lx.refresh()`。

## 改原来的界面

`lx.change(名称, 改法)`，名称就是界面上看到的中文，不管界面现在是哪种语言。前面加上所在的地方可以说得更准，`*` 代表任意文字。

```js
lx.change('平台音乐', { hide: true })
lx.change('下载管理', { name: '下载', before: '主页' })
lx.change('设置 › 播放 › 优先音质', { name: '默认音质', note: '自己写的说明' })
lx.change('设置 › 外观 › 歌词页字号', { choice: [[80, '小'], [100, '中'], [140, '大']] })
lx.change('歌曲菜单 › 不喜欢，以后跳过', { hide: true })
lx.change('command:next-track', { do: () => lx.notice('换成别的作用') })
lx.style('.lcd-title { letter-spacing: 1px }')
```

- 换了控件但没有写 `do`，新的控件设置的还是原来那一项。
- `command:命令名` 指所有执行这条命令的按钮。
- `lx.style` 是网页和 macOS 应用里的 CSS，可以改任何样子。里面不能加载别的网址，图片用 `data:`。
- 想让手机和汽车上的样子不同，在选择器前面加上 `.on-phone`（手机和平板的应用）、`.car`（车机布局）或 `.drive`（车机的正在播放页），例如 `.car .lcd-title { font-size: 22px }`。
- 「插件中心」不能隐藏，插件中心里的内容也不会被改，改坏了可以在那里停用插件。网页地址后面加 `?safe`，或者用 `--safe` 启动 Windows 程序，这一次就不显示任何插件的改动。

### 完全自己写的网页

`{ html }` 里写 HTML、CSS 和 JavaScript，放在一个隔离的框里：它不能上网，也碰不到播放器的其余部分，只和自己的脚本说话。网页里用 `lx.send(内容)` 交给 `do`，用 `lx.on(函数)` 收到 `data`。Windows 的原生窗口不显示这种内容，会提示到网页版查看。

## 接管任何操作

播放器里的每个操作都是一条命令。接管以后，不管是按钮、快捷键、手机网页还是 AI 发出来的，都先交给插件：

```js
lx.command('next-track', async (cmd, usual) => {
  if (lx.now.playing) return usual()   // 照常
  return '暂停时不切歌'                 // 不切，显示这句话
})
```

`usual()` 执行原来的做法，也可以传一条改过的命令给它。插件出错或太久没有回答时，播放器按原来的做法执行。

带有密码、Cookie 和连接码的操作不会交给插件。启用、停用、修改插件只能由用户自己来，不能接管。

## 换掉或新增内容来源

`lx.provide(名称, 函数, { when })` 接管一种内容，`when` 限定条件，例如只接管一个平台。

```js
lx.provide('lyrics', async ({ source, song }, usual) => {
  const mine = await lx.fetch('https://lyrics.example.com/?name=' + encodeURIComponent(song.name))
  return mine.statusCode === 200 ? { lyric: mine.body } : usual()
})
```

| 名称 | 作用 | 得到 | 返回 |
| --- | --- | --- | --- |
| `search` | 在一个平台搜索歌曲 | `{ source, text, page }` | `{ songs, total }` |
| `songlists` | 在一个平台搜索歌单 | `{ source, text, page, size }` | `{ lists, total }` |
| `songlist` | 歌单里的歌曲 | `{ source, id }` | `{ name, cover, about, author, songs }` |
| `open` | 用分享链接打开歌单 | `{ source, text }` | `{ name, cover, about, author, songs }` |
| `plaza` | 歌单广场的一页 | `{ source, sort, tag, page }` | `{ lists, more }` |
| `tags` | 歌单广场的分类 | `{ source }` | `{ hot, groups: [{ name, tags }] }` |
| `chart` | 排行榜里的歌曲 | `{ source, id }` | `{ songs }` |
| `hot` | 热门搜索 | `{ source }` | `[文字]` |
| `tips` | 搜索时的联想 | `{ source, text }` | `[文字]` |
| `url` | 歌曲的播放和下载地址 | `{ source, song, quality, playing }` | `{ url, quality, spare }` |
| `lyrics` | 歌词 | `{ source, song }` | `{ lyric, translation, roman, words }` |
| `cover` | 封面地址 | `{ source, song }` | 网址 |
| `comments` | 评论的一页 | `{ source, song, hot, page, token }` | `{ list, total, next }` |
| `next` | 接下来播放哪一首 | `{ mode, index, count, manual, failed, songs, played }`，`failed` 表示这一首没能播放 | 第几首，从 0 开始；null 为停止 |
| `command:命令名` | 执行任何一条播放器命令 | 命令本身 | 提示文字，可以没有 |
| `mcp` | 让 AI 助手调用的工具 | 工具的参数 | 任何内容 |
| `menu` | 歌曲右键菜单里的一项 | `{ songs }` | 提示文字，可以没有 |

新的音乐平台用 `lx.platform`，它会出现在搜索、歌单广场和排行榜里。写了哪些函数，就有哪些功能：

```js
lx.platform({
  id: 'mine', name: '我的平台',
  charts: [{ id: 1, name: '新歌榜' }],
  async search({ text, page }) { return { songs: [{ id: '1', name: '歌名', singer: '歌手', duration: 200 }], total: 1 } },
  async chart({ id }) { return { songs: [] } },
  async url({ song, quality }) { return 'https://example.com/' + song.id + '.mp3' },
})
```

新的播放模式用 `lx.mode`，会出现在播放模式的列表里：

```js
lx.mode({ id: 'skip-one', name: '隔一首', next: ({ index, count }) => (index + 2) % count })
```

`next` 返回第几首，从 0 开始；返回 `null` 就停止。

## 自己定义接口

名称可以自己起，别的插件就能调用；接口和事件的数量、内容都由你决定：

```js
// 一个插件里
lx.provide('统计.次数', ({ name }) => lx.store.get(name, 0), { about: '一首歌听过几次' })
lx.emit('统计.更新', { total: 12 })

// 另一个插件里
const times = await lx.call('统计.次数', { name: '歌名' })
lx.on('统计.更新', data => console.log(data.total))
```

别的程序也能调用这些接口，内置的（`search`、`lyrics` 等）和你自己定义的都可以。`GET /api/interfaces` 列出全部，`POST /api/call` 调用一个：

```sh
curl http://127.0.0.1:19520/api/call -d '{"name":"统计.次数","args":{"name":"歌名"}}'
# {"ok":true,"result":3}
```

AI 助手用工具 `lx_call` 调用。想给它一个单独的工具，就这样写，`tool` 只能用英文字母、数字、`_` 和 `-`：

```js
lx.provide('mcp', ({ city }) => '今天适合听慢歌', { when: { tool: 'weather_song' }, about: 'Suggests a mood for the weather of a city' })
```

## 运行电脑上的程序

脚本可以启动程序并和它对话。先在清单的 `permissions` 里写明是哪些程序：`{ "kind": "programs", "scope": ["mpv", "programs/tool.exe"] }`。

可以写程序名（在系统常用的位置查找）、`plugins` 目录里的相对路径或完整路径。批处理文件不能运行。

第一次启用时，播放器会列出这些程序，问你是否允许，只能在运行播放器的电脑上回答。同意只对这份脚本和这几个程序有效：脚本改过以后要重新允许。插件停用时，它启动的程序一起结束。

```js
const tool = lx.program('programs/tool.exe', ['--json'])
tool.on('output', line => console.log(line))   // 程序输出的一行；'error' 是错误输出
tool.on('exit', (code, why) => console.log(code, why || ''))
tool.send({ cmd: 'hello' })                    // 写入一行 JSON；write(文字) 原样写入，stop() 结束程序
```

参数里的 `$pipe` 会换成一条管道的地址（Windows 命名管道，macOS 和 Linux 的本地套接字），内容从 `on('line', …)` 收到。

## 新增播放引擎

想让别的播放器来放歌，不用改源代码。在插件中心的「播放引擎」里点「新建插件」，得到的例子能直接用 MPV 播放，照着改成你要的程序。

```js
lx.engine({
  load({ path, position, volume, speed, device, song }) { /* 从 position 秒开始放这个文件 */ },
  pause(on) {}, seek(seconds) {}, volume(percent) {}, speed(times) {}, device(name) {}, stop() {},
})
lx.playing({ position: 0, duration: 215 })   // 告诉播放器现在怎样，只写有变化的
lx.playing({ ended: true })                  // 放完了，播放器接着放下一首
```

`lx.playing` 还能写 `paused` 和 `error`。清单的 `group` 写 `audio-engine`。在线歌曲会先下载完整，再把文件交给引擎。均衡器、升降调和 VST3 只作用于内置的引擎，自己的引擎要自己处理声音。

## 分享和安装

在插件中心，这个插件的「更多」菜单里选「打包成文件」，会得到一个 `.lxplugin` 文件。对方打开「插件中心 → 插件市场 → 导入」，选这个文件或者粘贴它的网址就能装上，手机和车机也一样。安装前会列出要访问的网站、要运行的程序和要用的特殊操作，同意以后才装。

`.lxplugin` 就是 zip，里面的文件按 `plugins` 目录的位置放：

```text
scripts/my-plugin.plugin.json
scripts/my-plugin.js
```

- 一个包可以有几个插件，什么种类都行：音源、主题、脚本、播放引擎……文件夹里可以放任何文件，包括自己带的程序。最多 64 MB。`id` 不能和内置的插件相同。
- 只有清单、没有别的文件的插件（主题、布局、语言），直接导入那个 `.plugin.json` 也可以。
- 音源可以只有一个 `.js` 文件，在「音源」页或「插件市场 → 导入」里选它就能装上。音源也能打包：「音源」页 →「更多」→「打包成文件」，包里不写它是从哪个网址导入的。

### 放到插件市场

「更多」菜单里选「提交到插件市场…」：会做好插件包，并打开 GitHub 的上传页面。把文件拖进去，提交 Pull request，自动检查通过、维护者看过以后，大家就能在「插件市场」里一键安装。更新时把 `version` 改大，再提交一次，装过的人会收到有新版本的提醒。新版本多了网站、权限或程序时，更新前会再问一次用户，所以不要多要用不到的权限。

清单里可以多写一段给市场看的内容，都可以不写：

```json
{
  "market": { "license": "MIT", "homepage": "https://…", "news": "这一版改了什么", "player": "0.1.0" }
}
```

`player` 是能用它的最旧的播放器版本。市场不限种类和功能，音源也可以提交。内容由作者自己负责，GitHub 有它自己的规定。

也可以自己开一个市场：任何能用 https 打开的 `index.json` 都行，在「插件市场 → 更多 → 更换市场地址…」里填它的网址。

不要安装来路不明的音源：它们可以访问网络，会知道你在听什么。

## 编译在程序里的部分

内置的解码和混音、数据库、窗口本身是用 Rust 编译在程序里的。它们也显示在插件中心，可以停用和修改配置。播放可以换成自己的引擎，声音可以装 VST3 效果器，窗口里的内容可以完全换成自己的网页。要改这些部分的内部做法，就改源代码再编译，清单在 `crates/lx-plugins-official/src/lib.rs`。
