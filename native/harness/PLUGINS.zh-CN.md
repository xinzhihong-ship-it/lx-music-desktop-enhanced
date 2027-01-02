# 插件开发说明

播放器是一个底座：上面的每个操作、每种内容、每块界面都有名字，插件可以按名字换掉、改掉或在旁边加新的。程序自带的只是默认的做法。自己写的插件是放在 `plugins` 目录里的普通文件：不需要编译，也不用装开发工具，保存后马上生效。

最快的开始方法：打开「插件中心 → 新建插件」，选好种类和名称，播放器会生成一份能直接用的文件，改它就行。要做节目、播客、剧集这类「列表 → 详情 → 分集」的内容，选「内容库」。

## 只有播放器，没有源码，怎么做

做插件不需要播放器的源码，也不用装 Rust、Node.js 或别的开发工具。装好播放器就能从头做到尾：

1. **新建**：「插件中心 → 开发插件 → 新建插件」，选最接近的模板。播放器会给它一个不会和别人重复的 id，建好马上运行。
2. **修改**：点插件上的「编辑脚本」，保存后立即生效。要访问的网站在「更多 → 编辑清单」的 `permissions` 里写。用自己的编辑器改文件也可以，「更多 → 打开所在位置」能找到它，保存后点「刷新」。
3. **加图片等文件**：在清单旁边建一个和它同名的文件夹。清单是 `scripts/my-abc.plugin.json`，就放进 `scripts/my-abc/`，打包时会自动带上。
4. **看结果**：打开它的页面试一遍，「更多 → 查看日志」里有 `console.log` 的内容和错误。
5. **检查**：「更多 → 检查插件」，会列出错误、没写的权限、太大的文件和用不了的写法。
6. **写资料**：「更多 → 插件资料」，填名称、作者、说明和版本。
7. **发给别人**：「更多 → 打包成文件」，或「提交到插件市场」。

不想自己写，就让 AI 来写：「开发插件」里有给 AI 的话和 AI 的连接地址，见「让 AI 来写」。

**不要在播放器外面另外做一个程序，再打包成插件。** 那样做出来的东西又大又慢，手机和车机上用不了，样子也和播放器不一样。

## 先看这里：怎样才算适配

播放器本身是用 Rust 写的，负责窗口、播放、联网和保存。**插件不用 Rust 写，也不是另一个程序**：它是一个清单加一个很小的 JavaScript 文件，由播放器里的脚本引擎运行，界面交给播放器来画。一个正常的插件只有几 KB 到几百 KB，不用编译，手机和车机也能用。

| | 适配的写法 | 不适配的写法 |
| --- | --- | --- |
| 程序 | 只有清单和 `.js` 文件 | 带上 Node.js、Python、Electron 或自己的服务程序 |
| 联网 | 脚本里用 `lx.fetch` 直接访问网站 | 在电脑上开一个端口（`127.0.0.1:端口`），脚本再去访问它 |
| 界面 | 用 `lx.page` 返回内容，播放器来画 | 把整个网站塞进 `{ html }`，或打开浏览器 |
| 放声音 | 把分集交给 `{ songs: [ … ] }`，由播放器放 | 自己写一个播放器，自己下载、自己切下一集 |
| 设置 | `lx.store` 保存，用 `lx.add` 放进「设置」 | 自己写配置文件、自己做设置窗口 |
| 样子 | 用播放器的主题颜色和字体 | 写死颜色和字体，换主题后看不清 |

只有一种情况需要带程序：要做的事脚本确实做不到，例如驱动一个硬件，或换成 MPV 这样的播放引擎。这时程序只做那一件事，页面、联网、设置仍然写在脚本里，并在说明里写清楚为什么需要它。带了程序的插件在手机和车机上用不了，每次更新用户都要重新允许。

### 小、快、不占资源

所有插件都在同一个播放器里运行，内存小的车机和旧手机也一样。写得好的脚本没事时只占约 0.5 MB 内存；带上整个 Node.js 的，光文件就有几十 MB。一个插件写重了，整个播放器都会变慢。请按这个标准来写：

| | 标准 | 怎样做到 |
| --- | --- | --- |
| 插件包 | 1 MB 以内，字体和主题图片除外 | 不带程序、`node_modules`、网页框架和用不到的文件 |
| 脚本 | 200 KB 以内 | 只写用得到的代码，不为一个小函数带上整个库 |
| 没事的时候 | 完全不运行 | 等 `lx.on` 的通知，不要用 `setInterval` 反复去看有没有变化 |
| 要定时更新的页面 | 只在有人看时更新 | 用页面的 `every`，不要自己定时。没有人看的页面不会更新 |
| 内容 | 看到哪里取到哪里 | 分页，一次几十个，后面用「加载更多」，不要一打开就全部取完 |
| 留在内存里的资料 | 有上限 | 只留最近的几十份，旧的删掉 |
| 图片 | 只写网址 | 写在 `cover` 里，由播放器去取，不要自己下载再转成 base64 |
| 启动 | 马上结束 | 最外层只登记页面和按钮，打开页面时才访问网络 |

### 把现成的项目搬过来

不要把原来的程序原样打包。按下面的表把每一部分换成播放器已有的：

| 原来的部分 | 换成 |
| --- | --- |
| 后端（Express、Flask 等）里访问网站的代码 | 脚本里的函数，用 `lx.fetch` |
| 前端页面（Vue、React、HTML） | `lx.page` 和它的内容块，每个路由写成一页，用 `page`、`args` 互相打开 |
| 列表、海报墙 | `{ tiles: [ … ] }`，每一项写 `page` 和 `args` |
| 声音的播放器、播放列表、下一集 | `{ songs: [ … ] }` |
| 视频播放器、选集、全屏 | `{ video: [ … ] }`，见「视频」 |
| 数据库、配置文件、localStorage | `lx.store`，只存用得到的，最多 256 KB |
| 弹窗提示、日志 | `lx.notice`、`console.log` |
| 定时任务 | `setInterval`，或页面的 `every` |
| npm 包 | 自己写需要的那几行；真的离不开时用 esbuild 打成一个文件（`--bundle --format=iife --platform=neutral`） |

### 每个系统能用什么

| | Windows 窗口 | 网页、macOS 应用 | 手机和车机的应用 |
| --- | --- | --- | --- |
| `lx.page` 的内容块、按钮、菜单、`lx.change` | 能 | 能 | 能 |
| `lx.fetch`、`lx.store`、`lx.provide`、`lx.command` | 能 | 能 | 能 |
| `{ html }` 内置画面 | 需 WebView2 | 能 | 能 |
| `{ video }` 视频 | 需 WebView2，有 MPV 时能放的格式更多 | 能 | 能 |
| `lx.style` | 不显示 | 能 | 能 |
| 运行程序 | 能 | 能，在运行播放器的那台电脑上 | 不能 |

所以主要功能都用内容块来做，`{ html }` 只用来做图表、画面这类额外的东西。

## 一个插件由什么组成

每个插件都有一个清单文件，文件名以 `.plugin.json` 结尾。主题、布局、语言和字体只有清单；音源和脚本另外有一个 `.js` 文件。

| 种类 | 放在哪里 | 用什么写 | 能做什么 |
| --- | --- | --- | --- |
| 主题 | `themes/名称.plugin.json` | JSON | 颜色、圆角、字体、背景图片或视频 |
| 布局 | `layouts/名称.plugin.json` | JSON | 每个部件放在哪里、侧边栏、行高、字号 |
| 界面语言 | `languages/名称.plugin.json` | JSON | 界面上每一句话的译文 |
| 字体 | `fonts/名称.plugin.json`，可以带一个字体文件 | JSON | 整个界面用哪种字体 |
| 音源 | `sources/名称.js` 和同名清单 | JavaScript | 给出歌曲的播放地址，格式与原版 LX Music 相同 |
| 脚本 | `scripts/名称.js` 和同名清单 | JavaScript | 加页面和按钮、改界面、接管任何操作、加音乐平台、播放模式、播放引擎、视频引擎和视频播放器、运行电脑上的程序、给别的插件提供接口 |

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
- `lyric` 是这个主题自带的歌词页颜色，可以不写，不写就用布局里的。例如 `"lyric": { "lyric_back": "#26304A", "lyric_ink": "", "lyric_clear": 30, "lyric_blur": 40 }`，四个字段和下面布局里的同名字段意思一样。在「编辑主题」里打开「自带歌词页颜色」会自动写好。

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
    "font_weight": 400,
    "density": "apple",
    "cover_tint": 60,
    "icons": "quiet",
    "list_header": "cover",
    "list_covers": true,
    "row_parts": ["album", "like", "quality", "time"],
    "slots": {
      "left": ["now"],
      "center": ["controls"],
      "right": ["queue", "layout"],
      "home": ["charts", "lists", "recent", "songs"],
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

`font_weight` 是整个界面文字的粗细：300 细、400 标准、500 中、600 粗，标题跟着一起变。字体没有这一档时用最接近的。

`lists_shift` 写侧边栏里「我的歌单」离平常位置多远，单位是像素：大于 0 往下，小于 0 往上（上面的菜单放不下时可以滚动），0 是平常的位置。

下面几项决定封面和颜色，在「设置 › 外观 › 界面样式」里也能改。不写就和以前的外观一样：

| 字段 | 写法 |
| --- | --- |
| `cover_tint` | 主页和歌单顶部带上封面的颜色，0 不带，最浓 100，官方布局用 60。车机上不显示 |
| `icons` | 图标颜色：留空跟随主题色，`quiet` 是灰色，也可以写 `#RRGGBB`。侧边栏里正在看的一项总用主题色 |
| `list_header` | 歌单顶部：`plain` 一行标题，`cover` 大封面 |
| `list_covers` | 侧边栏里的歌单显示封面，`true` 或 `false` |
| `sidebar_hidden` | 收起侧边栏，`true` 或 `false`。窄屏（手机）和车机界面上不起作用，那里的侧边栏本来就是滑出来的；平板和电脑一样 |
| `lyric_back` | 歌词页的背景：留空跟随封面，写 `#RRGGBB` 时所有歌都用这个颜色，写什么就是什么 |
| `lyric_ink` | 歌词页的文字颜色：留空自动（深色背景用白字，浅色背景用黑字），或者写 `#RRGGBB`。其他句和译文按同一个颜色变淡 |
| `lyric_clear` | 歌词页的背景有多透明，0 到 100，默认 0。大于 0 时透出外观的背景图片或会动的背景；没有背景图片时不起作用 |
| `lyric_blur` | 透出的背景图片有多模糊，0 到 100，默认 40。会动的背景不模糊 |
| `row_parts` | 歌曲行除了歌名和歌手还显示什么：`album` 专辑、`like` 喜欢标记、`quality` 音质、`time` 时长 |

`free` 写悬浮在窗口里的部件，两个数字是从左到右、从上到下的位置，0 到 1。没有写到的部件留在平常的位置。

| 部件 | 名称 |
| --- | --- |
| `controls` `mode` `speed` `now` | 播放控制、播放模式、播放速度、正在播放 |
| `quality` `lyrics` `volume` `queue` `layout` | 音质、桌面歌词、音量、播放列表、布局 |
| `sound` `sleep` `output` `mcp` | 音效、定时停止、播放位置、MCP |
| `more` | 更多控制：速度、定时停止、音效、桌面歌词 |
| `charts` `lists` `recent` `songs` | 主页的排行榜、我的歌单、最近播放、歌曲，只能放在主页或收起来。没有写到 `lists` 时它收着 |

侧边栏的菜单写在 `sidebar_items` 里，每一项有 `id`、`label` 和 `visible`。`local` 是「本地音乐」，`discover` 是「发现」，里面有排行榜和歌单广场，想分开显示就把 `songlist`、`charts` 的 `visible` 打开。条目分组显示，音效、听歌识曲和设备同步收在「工具」里；`nav_groups` 写 `false` 就不分组，每项单独一行。没有写到的内置项目会自动补在平常的位置。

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
- 让用户从网址导入，以后把新脚本放在同一个网址上，并把 `@version` 改大：播放器每 12 小时看一次，有新版本就自动换上。服务器不再接受旧脚本时，在错误里写「脚本版本过低，请更新脚本」，播放器会马上去取新的，取到后接着放这首歌。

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
| `lx.run({ cmd: … })` | 控制播放器，例如 `toggle-play`、`next-track`、`prev-track`、`set-volume`、`play-all`、`search-online`、`load-album`（`track_id`，打开这首歌的专辑） |
| `lx.action('名称', 函数)` | 在插件中心加一个按钮 |
| `lx.notice('文字')` | 显示一条提示 |
| `lx.store.get / set / delete` | 保存自己的数据，最多 256 KB |
| `lx.fetch(网址, 选项)` | 访问网络，只能访问清单里写明的域名，写 `"*"` 就是任何网站 |
| `lx.utils` | MD5、AES、RSA、Buffer、zlib |
| `console.log` | 写到插件中心的日志 |

脚本不能读写电脑上的文件，不能取得登录信息和密码，也不能修改其他插件。

### 脚本在什么环境里运行

脚本由播放器里的 QuickJS 运行，**不是 Node.js，也不是浏览器**。语法可以用到 ES2023（`async`、类、`?.` 都可以），一个文件，直接写在最外层。

- 有：`lx`、`Buffer`、`URL`、`URLSearchParams`、`TextEncoder`、`TextDecoder`、`atob`、`btoa`、`crypto.getRandomValues`、`setTimeout`、`setInterval`、`console`。
- 没有（用到时日志里会写该换成什么）：`require`、`import`、`process`、`fs`、`http`、`child_process`、`document`、`fetch`、`XMLHttpRequest`、`WebSocket`、`localStorage`、`Worker`、`WebAssembly`。

| 限制 | 大小 |
| --- | --- |
| 脚本文件 | 2 MB |
| 每个脚本的内存 | 192 MB |
| 连续计算不停下来 | 8 秒，超过就结束；等网络不算 |
| `lx.fetch` 一次的回答 | 16 MB |
| `lx.fetch` 等多久 | 60 秒，可以用 `timeout`（毫秒）改短 |
| 同时访问网络 | 32 个 |
| 页面的 `show`、按钮的 `do`、`lx.provide` 等多久 | 45 秒 |
| 一个列表里的项 | 1000 个，再多就分页 |
| `lx.store` | 256 KB |

`lx.fetch` 的用法和回答：

```js
const { statusCode, headers, body, raw } = await lx.fetch('https://api.example.com/list', {
  method: 'POST',                                       // 不写就是 GET
  headers: { 'content-type': 'application/json' },
  body: JSON.stringify({ page: 1 }),                    // 表单用 form: { page: 1 }
  timeout: 15000,
})
if (statusCode !== 200) throw new Error('网站没有正常回答：' + statusCode)
// body：回答是 JSON 时已经转成对象，否则是文字。raw：原始内容（Buffer）
```

清单里的域名写 `api.example.com`，也包括它下面的 `a.api.example.com`。不写 `https://`，也不写路径。

`lx.run` 平时能做播放、歌单和歌词方面的事，K 歌的消音也可以，例如 `lx.run({ cmd: 'sing', action: { op: 'voice', on: true } })`（另有 `plugin`、`gives`、`editor`、`again`，状态在快照的 `sing.voice`）。下载、改外观这类命令要先写进清单：`{ "kind": "commands", "scope": ["download"] }`。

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
| 视频 | `{ video: [ { title, url }, … ], do: 收到的事件 => … }`，见下文 |
| 自己的网页 | `{ html: '…', data, height, do: 收到的内容 => … }`，见下文 |
| 分隔线 | `{ rule: true }` |

每一种的内容：

- `songs` 里每一首：`id`、`name`、`singer`、`album`、`cover`、`duration`（秒）、`source`。`source` 写平台代号或自己用 `lx.platform` 加的平台。只有一个网址时写 `source: 'https'` 和 `meta: { url: 'https://…' }`。列表上方自动有「播放全部」，点任何一首就从那里往下放。
- `tiles` 里每一项：`name`、`note`、`cover`、`icon`、`do` 或 `page` 加 `args`。
- 一行也可以写 `cover`，适合列人物、作者；`{ group: '演员 14', items: [ … ] }` 把它们放在一起。
- 封面、图片写 `https` 网址，没有就留空，不要填假的地址。
- `icon` 写图标的名称：`♪`、`播放`、`随机`、`下一首`、`喜欢`、`收藏`、`添加`、`下载`、`搜索`、`导入`、`导出`、`管理`、`编辑`、`删除`、`新建`、`查看`、`显示`、`隐藏`、`复制`、`转换`、`排序`，也可以写 24×24 的 SVG 路径（`M4 6h16`）或一两个字。
- 列表里可以有 `false`、`null` 和空文字，会被跳过，所以能写 `条件 && { … }`。

`show` 里抛出的错误会显示在页面上，`do` 里抛出的会显示成提示，所以直接 `throw new Error('看得懂的原因')`，不要自己吞掉。`show` 会被调用很多次（每次按钮、每次刷新），网络拿到的内容要留在变量里，不要每次重新取。

`do` 是点了或改了以后做什么：一个函数，一条命令的名称，或一条命令 `{ cmd: … }`（`'$value'` 换成新的值）。函数返回文字就显示成提示。`page: '页面 id'` 打开另一页，`args` 传给它的 `show`。内容变了以后，页面会自动重画，也可以自己调用 `lx.refresh()`。

### 列表、详情和分集

节目、播客、有声书、剧集、课程都是这个样子。「新建插件 → 内容库」生成的就是一份完整的例子：查找、封面墙、加载更多、详情、全部人物、分集、记住放到哪一集。只要换掉开头的 `list` 和 `detail` 两个函数。

- **下一集**：把所有分集按顺序放进一个 `{ songs }`，播放器会自动往下放，倍速、定时关闭、锁屏和方向盘上的按钮也都能用，不用自己写。
- **演员、作者不要截断**：接口分页时一直取到没有为止再显示。人很多就加「显示全部」按钮，写明一共多少。
- **音质**：用 `lx.platform` 的 `url` 可以按 `quality` 返回不同的地址，用户在播放栏里选。只有一种就不用管。

### 视频

写 `{ video }`，画面、进度条、倍速、音量、画质、全屏、选集和自动连播都由播放器来做，插件只给地址。所有插件共用同一个播放器，解码也由它负责，所以**不要自己带解码器、播放器库或字幕引擎**。

```js
lx.page({ id: 'watch', name: '看视频', show: async ({ series }) => {
  const list = await episodes(series)          // 自己写的函数，用 lx.fetch 取
  return [
    { video: { id: series, index: now, at: lx.store.get(series, 0), items: list.map(e => ({ title: e.name, url: e.url })) }, do: e => {
      if (e.type === 'play') now = e.index                       // 换到了哪一集，自动连播也会来
      if (e.type === 'progress') lx.store.set(series, e.position) // 每 10 秒一次，暂停和离开时也有
      if (e.type === 'need') return address(e.index)              // 要这一集的地址，见下面
    } },
  ]
} })
```

| `video` 里 | 说明 |
| --- | --- |
| `items` | 每一集：`title`、`url`。有几种画质就写 `sources: [{ name: '1080P', url }, …]` 代替 `url`。只有一个视频时可以直接写 `{ video: '网址' }` |
| `id` | 哪一部。换成另一部时要不一样，否则集号和名称都相同就分不出来 |
| `index`、`at` | 从第几集（从 0 数）、第几秒开始。以后改 `index` 就是换集 |
| `auto` | 要不要自动放下一集，默认要。用户改过以用户的为准 |
| `paused` | 写 `true` 就先不放 |

最通用的是 H.264 的 MP4，每个平台都能放。H.265 要看设备：Mac、iPhone 和 iPad 只认标记为 `hvc1` 的文件，标记为 `hev1` 的放不了（制作时用 `ffmpeg -tag:v hvc1 -c copy` 就能改，不用重新编码）；没有装 MPV 的 Windows 和多数浏览器放不了 H.265。最好每集都给一个 H.264 的画质，放不了时播放器会自动换过去。

外面还可以写 `height`（像素）。不写就按窗口大小。

`do` 收到的事件都有 `type` 和 `index`：

- `play`：开始放这一集。`ended`：最后一集放完了。
- `progress`：`position`、`duration`（秒）和 `paused`。
- `need`：缺这一集的地址。地址有时效时，`items` 里可以只写 `title`，快放到时才会来问，这时取到地址、放进自己的 `items`，页面会自动重画。`failed: true` 表示原来的地址放不了，要一个新的。30 秒内没有给出地址，或给的地址不是 `https://`、不在 `permissions` 里，画面上会写明原因并给出「重试」；之后再给出可用的地址，会自动接着放。
- `error`：放不了，`message` 是显示给用户的话。

要注意：

- 地址必须是 `https`，服务器要写在清单的 `net-domains` 里。没有写的会被去掉。mp4 最稳妥；Windows、Linux 装了 MPV 时 `m3u8` 等格式也能放，别的系统看它自己的解码器。
- 服务器要支持分段下载（`Range`），否则不能拖动进度。
- 播放器会提前准备下一集，换集时上一集的最后一个画面会留到新画面出来。所以最好早一点给出下一集的地址。
- 视频开始时音乐会暂停，音乐开始时视频会暂停。离开这一页视频就结束。
- 一页里只放一个视频。
- 谁来解码由用户在「设置 › 播放 › 视频引擎」里选：「系统解码」在每个平台都能用，「MPV 视频引擎」只在 Windows 和 Linux 桌面版上，是那里的默认（没装时先用系统解码，出错时会问要不要装）。都优先用显卡或芯片，不行才用处理器。你的插件不用管这些。
- 视频下方的控制条也是插件，用户可以换，见「新增视频播放器」。
- 声音从用户在「设置 › 播放 › 输出设备」里选的设备出来，播放中换设备也马上跟着换，你的插件不用管。`{ html }` 里自己放的 `<video>`、`<audio>` 和 `AudioContext` 也一样。做不到时会提示用户，声音先从系统默认设备出来：在别的电脑的浏览器里打开时用那个浏览器自己的设备；Mac 和 Linux 上的 `m3u8` 暂时不行；Mac 上 `{ html }` 里自己放的 `<video>`、`<audio>` 也不行（系统的 WebKit 不交出 `blob:`、`data:` 和 MediaSource 的声音，也不列出输出设备）。想在 Mac 上也跟着走，就把视频网址交给播放器放（`{ video }`），或者用 `AudioContext` 自己解码播放。
- 只放自己有权播放的内容。

### 自己处理的视频

只有画面必须由脚本加工时（例如自己合成的画面）才用 `{ html }` 里的 `<video>`。这个框不能上网，画面要由脚本用 `lx.fetch` 分段取来，经 `data` 交给它：

- 用 `Range` 请求头分段取，每段 1～4 MB，用 `MediaSource` 边收边放，不要等全部下载完。放过的部分用 `remove` 删掉，不然几百 MB 都留在内存里。
- iPhone 上没有 `MediaSource`，要改用 `ManagedMediaSource`（iOS 17.1 起才有），更旧的系统放不了。
- 换画质时记下现在的时间，新的画质从这个时间接着放。
- 在网页版和支持元素全屏的 Mac 客户端，`{ html }` 里的全屏按钮可以在用户点击时直接调用 `stage.requestFullscreen()`。让 `stage` 包含视频和控制条，切集时保留这个元素。监听 `fullscreenchange`，按 `document.fullscreenElement` 更新按钮，退出用 `document.exitFullscreen()`。先检查 `document.fullscreenEnabled`，请求失败或无响应时保留窗口内播放。全屏不会解除沙箱和联网限制。
- 需要兼容 HEVC 时，在一个 HTML 块内使用单个 `<video data-lx-hevc playsinline>`。宿主检测到可用的 MSE 和 WebAssembly 等基础能力后（转码路径还需 WebCodecs 和 AVC 支持），会在 DOMContentLoaded 时将 `video.dataset.lxHevc` 置为 `auto`。先尝试原生播放，失败后优先选已有 H.264 片源。若只有 HEVC 且属性为 `auto`，保存进度，将它设为 `soft`，用新的 MediaSource 重新开始。没有这个标记或转换失败时应明确报错，避免无限重试。
- 兼容模式接收音视频分轨的 fMP4。视频先追加独立的 HEVC 初始化段，再逐个追加以随机访问帧开始的短媒体段。每次等待 `updateend` 再进行下一次操作，监听 `error`。单次输入不超过 16 MiB。音轨仍按常规 MSE 方式处理。关闭时移除视频的 src 并调用 load()，回收 MediaSource、对象 URL 和转码任务。桌面和 Android 宿主可按需在独立 Worker 中将视频软解后转为 H.264。带 libmpv 的 Windows 客户端和部分旧 Android 也能直接绘制视频帧，这条路径要求每个独立视频分片最多 8 MiB、240 帧。兼容播放前请先尝试绑定 video.srcObject，关闭时设为 null。iOS 新版内置页面可用音轨时钟同步画布，直接显示软解后的画面，需要独立音轨和可定位的视频父容器。直接绘制时请对父容器请求全屏，单独放大 video 无法包含画布。低性能设备建议先选 540p。此能力取决于客户端组件，远程 Web 访问还需要安全上下文。
- Mac 客户端可让原窗口直接进入系统全屏，避免切换视频窗口。给全屏按钮加 `data-lx-window-fullscreen` 属性。若 `lx.on` 收到 `{lxWindowFullscreen: false}`，说明支持这个功能。用户点按钮时调用 `lx.send({lxWindowFullscreen: true})`，退出时传 `false`，以随后收到的布尔值更新界面。收到这条消息时要和正常的播放数据分开处理。未收到能力通知的客户端继续用浏览器全屏。
- 在 `ended` 里接着放下一集；第一次有声音的播放要用户点一下，之后在同一个 `<video>` 上换内容就不用再点。
- 离开页面、停用插件时停止下载，把看到的位置存进 `lx.store`。
- 只放自己有权播放的内容。

## 内嵌原生视频

自绘 `{ html }` 页面可选用这条路径。iOS 客户端把视频画在已有网页下方，按钮、字幕、选集和自动连播由插件决定。普通视频块仍按「视频」一节使用。只播放有权播放的内容。

**先查两边是否支持。** QuickJS 中先检查 `typeof lx.nativeVideo === 'function'`。沙箱里检查 `lx.nativeVideo` 再调用 `capabilities()`。没有接口、`available` 为假，或本次需要加密而 `protected` 为假，都走插件原来的播放方式。不要将加密源改标为明文。当前发行源码没有捆绑授权内核。

**取源只在 QuickJS 里做。** 在插件初始化时注册一次。下面的 `lookup` 由插件自己实现，按不含秘密的编号向已授权服务获取本次播放所需的材料，返回 `{ url }` 或 `{ url, key }`。后者的 `key` 是非空的 Uint8Array，最多 64 KiB，格式由供应方确定。不要把结果放到 `html`、`data`、`lx.send`、`lx.store`、日志、异常文本、命令或 MCP 里。

```js
if (typeof lx.nativeVideo === 'function') {
  lx.nativeVideo(async (ref, onCancel, options) => {
    const job = lookup(ref, options.protected)
    onCancel(() => job.cancel())
    return await job.result
  })
}
```

`onCancel(fn)` 登记一个可重复安全调用的清理函数，后登记的取代前一个。取源成功、失败、换源、停止或超时都清理剩余任务，旧回答会丢弃。用 `lx.request` 取源时，把它返回的取消函数交给 `onCancel`。并行请求要登记一个能全部中止的函数，不能在清理时撤销已交给播放器的播放权。`lx.fetch` 没有取消句柄。注册原生取源后，宿主会隐藏未捕获回调异常的详情。插件仍应在异步回调中捕获异常并拒绝对应的 Promise，避免取源一直等到超时。不要主动打印私密参数。

原生层负责媒体读取、解码和出声。只接受清单 `net-domains` 明确列出的 HTTPS 域及其子域，通配所有网站的 `*` 不生效。初始请求、每次跳转和最终响应都受限制。仅允许 443 端口，不带用户信息、片段或自定义请求头。媒体须支持精确的 HTTP Range 和 206 响应。

**在沙箱里留出透明容器。** 一页同时显示一个画面。使用第一个带 `data-lx-native-video` 的元素，容器和要透出画面的祖先保持透明，控件放在容器内部。保持 HTML 字符串不变，以免销毁页面。布局、滚动和可见裁剪由宿主跟踪，插件无需传坐标。

```html
<div data-lx-native-video style="height:260px">
  <button id="start">播放</button><button id="expand">全屏</button>
</div>
<script>
  const video = lx.nativeVideo
  if (video) {
    video.onState?.(s => {
      // 用 s.position、s.duration、s.buffered 更新控制条。
      // 只在本会话收到 ended 时按插件选项决定是否换到下一集。
    })
    document.getElementById('start').onclick = async () => {
      const c = await video.capabilities()
      if (c.available) await video.open('episode-1', { paused: false })
      // 不支持时由插件接回原来的播放器。
    }
    document.getElementById('expand').onclick = () => video.fullscreen?.(!video.isFullscreen)
  }
</script>
```

| 沙箱方法 | 含义 |
| --- | --- |
| `capabilities()` | 异步返回 `{available, protected, prefetch}`。首版不预取，`prefetch` 为假 |
| `open(ref, options)`、`switch(ref, options)` | 都新建会话并结束旧会话。编号仅用英文字母、数字、点、短横线、下划线，1～128 个字符，不能传网址。可选参数默认是 `{protected:false, at:0, paused:false, rate:1, volume:1, muted:false}`。换画质时主动传上次的进度和选择 |
| `play()`、`pause()`、`seek(seconds)` | 加载期间也可调用。播放意图和目标时间分别取最后一次，允许 0～86400 秒，超过片长时取片尾 |
| `rate(n)`、`volume(n)`、`muted(on)` | 0.5～2 倍、0～1、布尔值。音量只作用于当前视频 |
| `onState(fn)`、`state()` | 前者订阅并返回取消函数，后者要求立即报告。用回调中的 `session` 区分会话 |
| `fullscreen(on)`、`onFullscreen(fn)`、`isFullscreen` | 在真实点击处理器内直接请求进入页面内全屏。退出随时可用。订阅返回取消函数，属性反映全屏状态 |
| `stop()` | 立即撤销本会话并释放资源。退出页面或停用插件时宿主也会停止 |

除订阅和能力探测外，方法返回 `Promise<boolean>`，只表示命令是否受理。真正开始播放要等 `playing`。状态事件含 `session`、`state`（`loading / playing / paused / ended / error / stopped`）、`position`、`duration`（未知时 0）、`buffered`（从当前位置起连续缓冲的秒数）、`paused`（暂停意图）、`rate`、`volume`、`muted` 和 `error`。终止事件至少有会话和状态。离开前台、来电或拔掉耳机时暂停，恢复时重新读状态，等待用户再点播放。

出错只传固定原因。取源失败为 `sourceFailed`，域名或跳转不允许为 `domainDenied`，地址或容器不合要求为 `badSource`，服务器不支持分段为 `rangeUnsupported`，网络故障为 `network`，加载超时为 `timeout`，内核不可用为 `decoderUnavailable`，无法解码为 `decode`，拖动失败为 `seekFailed`，声音故障为 `audio` 或 `audioReset`，内存或请求超限为 `resourceLimit`。出错后用新会话重试，别把错误当成播完。

MCP 可用 `lx_plugin_dev` 的 `op=guide, section=内嵌原生视频` 读本节，也可以检查清单和页面。私有取源、受保护画面和声音只对设备上的前台页面开放，MCP 不能代为传送凭据或验证画面。

## 改原来的界面

`lx.change(名称, 改法)`，名称就是界面上看到的中文，不管界面现在是哪种语言。前面加上所在的地方可以说得更准，`*` 代表任意文字。

```js
lx.change('平台音乐', { hide: true })
lx.change('下载管理', { name: '下载', before: '主页' })
lx.change('设置 › 播放 › 优先音质', { name: '默认音质', note: '自己写的说明' })
lx.change('设置 › 歌词 › 歌词页字号', { choice: [[80, '小'], [100, '中'], [140, '大']] })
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

`{ html }` 里写 HTML、CSS 和 JavaScript，放在一个隔离的框里：它不能上网，也碰不到播放器的其余部分，只和自己的脚本说话。网页里用 `lx.send(内容)` 交给 `do`，用 `lx.on(函数)` 收到 `data`。Windows 新版窗口按需加载系统 WebView2，离开页面时关闭对应的内置画面。请保持 html 内容稳定，通过 data 更新数据，以免打断视频。播放能力取决于设备和片源编码，不要从插件启动外部浏览器。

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

如果插件接管 `lists` 命令，转发移除时保留原来的 `list_id`、`track_ids`。从 `local:all` 移除还必须原样保留首次 `ask-remove` 返回的 `confirmation`。该凭据属于当次预检的发起设备，两分钟内只能提交一次。预检没有影响其他歌单时也要携带。若范围已变化，交给用户重新确认。不要在移除时自动重做预检，也不要把凭据保存到公开状态。

转发撤销命令时保留 `operation_id`。撤销编号来自发起设备上 `state` 为 `undo` 的卡片，只对这次移除有效。没有编号或设备不匹配时，宿主会拒绝撤销。自定义 MCP 工具的参数仍由插件定义。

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
| `album` | 一首歌所在的专辑，`id` 是专辑编号，不知道时为空 | `{ source, id, song }` | `{ name, cover, about, author, songs }` |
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

「songlist」和「open」返回完整歌单。可以沿用只返回 songs 的写法。如果提供 total 或 totalCount，应当等于返回的歌曲条数。若标明 more 或 hasMore 为 true、总数与曲目不符、重复整段曲目或大量曲目标识重复，宿主会拒绝这份不完整的结果，保留用户原来的收藏，不缓存该结果，也不回退到其他来源。少量重叠按曲目标识去重，保留第一次出现的顺序。平台分多页返回时，请先在插件里取齐再返回。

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

异步回报时，在 `load({ turn })` 中留住这首歌的编号，回调使用 `lx.playing({ turn, ended: true })` 等写法，避免上一首的迟到回报被记到当前歌曲。

内嵌视频请求接管声音时，`pause(true, confirm)` 的第二个参数是本次请求专用的确认函数。音频引擎确认设备已停止出声后再调用 `confirm?.()`。异步操作要保留这次调用的函数，不能混用到下一首歌。普通暂停不传第二个参数。单独发送 `lx.playing({ paused: true })` 仍能更新播放状态，不能代替这次确认。没有确认时视频会返回 `audio`，可切换到内置音频引擎后重试。

## 新增视频引擎

让别的程序来放插件里的视频。在插件中心的「视频引擎」里点「新建插件」，得到的例子能直接用 MPV 播放。写法和播放引擎一样，不同的地方：

```js
lx.engine({
  load({ url, position, paused, volume, speed, device, window, system }) { /* 把画面画进编号为 window 的窗口 */ },
  pause(on) {}, seek(seconds) {}, volume(percent) {}, speed(times) {}, device(name) {}, stop() {},
})
lx.playing({ position: 0, duration: 90, width: 1920, height: 1080 })
lx.playing({ waiting: true })   // 正在缓冲
lx.playing({ ended: true })     // 放完了，播放器接着 load 下一集
lx.playing({ error: '打不开' }) // 原样显示给用户
```

- 清单的 `group` 写 `video-engine`，`platforms` 写 `windows`、`linux`：只有这两个系统允许别的程序画进播放器的窗口。其他平台始终用系统解码。
- 程序必须画在 `window` 里，不能自己开窗口。用 MPV 时，`system` 是 `linux` 就加上 `--vo=gpu,xv,x11`：没有显卡时，它会改用自己开窗口的输出方式。鼠标和键盘由播放器处理，关掉程序自己的控制条和快捷键。
- 选集、连播、进度条、全屏、出错后的提示都由播放器负责。`waiting` 要说准，`position` 在画面出来以后再报。
- 换引擎时，正在放的视频会从原来的位置接着放。
- `device` 是用户选的输出设备的名称，空的是系统默认；播放中换设备时会调用 `device(name)`。没有写 `device` 的引擎，播放器会告诉用户声音没有跟着走。

## 新增视频播放器

视频下方的控制条是一个网页，在所有平台上都一样，和用哪个视频引擎无关。在插件中心的「视频播放器」里点「新建插件」，得到的例子就能用，照着改样子。

```js
lx.videoPlayer({ height: 64, html: `
  <button id="play">播放</button> <span id="time"></span>
  <script>
    document.getElementById('play').onclick = () => lx.send('toggle')
    lx.on(state => { document.getElementById('time').textContent = Math.floor(state.position) + ' / ' + Math.floor(state.duration) })
  </script>` })
```

清单的 `group` 写 `video-player`。`height` 是 32 到 240 像素。网页放在隔离的框里，不能上网，图片和字体用 `data:`；颜色可以用 `var(--accent)`。

- `lx.on(state => …)`：一秒几次。`state` 有 `title`、`index`、`items`（每一集的标题）、`position`、`duration`、`paused`、`waiting`、`ended`、`error`、`volume`、`muted`、`rate`、`auto`、`source`、`sources`、`full`。
- `lx.send(做什么, 值)`：`play`、`pause`、`toggle`、`retry`、`prev`、`next`、`episode`（第几集，从 0 开始）、`seek`（秒）、`volume`（0～100）、`mute`、`rate`、`auto`、`source`（画质的名称）、`full`。
- 全屏时控制条盖在画面下方，几秒不动就收起。空格、方向键、F、M 和 Esc 仍由播放器处理。
- 画面和播不了时的提示不在这里，它们始终由播放器显示。

## 分享和安装

在插件中心，这个插件的「更多」菜单里选「打包成文件」，会得到一个 `.lxplugin` 文件。对方在「插件中心」的任何一个分类里点「本地导入」选这个文件，或者在「插件市场 → 导入」里粘贴它的网址，就能装上，手机和车机也一样。安装前会列出要访问的网站、要运行的程序和要用的特殊操作，同意以后才装。

`.lxplugin` 就是 zip，里面的文件按 `plugins` 目录的位置放：

```text
scripts/my-plugin.plugin.json
scripts/my-plugin.js
```

- 一个包可以有几个插件，什么种类都行：音源、主题、脚本、播放引擎……文件夹里可以放任何文件，包括自己带的程序。最多 64 MB。`id` 不能和内置的插件相同，也不要和别人的相同：相同的 `id` 会被当成同一个插件，后装的盖掉先装的。在播放器里新建的已经是不会重复的。
- 只有清单、没有别的文件的插件（主题、布局、语言），直接导入那个 `.plugin.json` 也可以。
- 音源可以只有一个 `.js` 文件，在「音源」页、插件中心的「本地导入」或「插件市场 → 导入」里选它就能装上。音源也能打包：「音源」页 →「更多」→「打包成文件」，包里不写它是从哪个网址导入的。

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

### 做完以后检查一遍

1. 插件包里只有清单、脚本和用得到的图片，整个包不到 1 MB。带了程序的，说明里写了为什么。
2. 没有打开它的页面时，它不访问网络，也不定时做事。
3. `permissions` 里只有实际访问的域名，没有 `"*"`、`127.0.0.1` 和 `localhost`。
4. 每一页都在网页版、Windows 窗口和手机竖屏里打开过，深色和浅色主题都看过。
5. 断网、网站出错、没有内容、内容特别多时，页面上写的话看得懂。
6. 停用再启用、重新启动播放器以后，设置和记录还在，也没有留下还在运行的东西。
7. 插件中心的日志里没有「出错」。
8. 说明里写的每个功能都真的试过，没做的不写。

在播放器里点插件的「更多 → 检查插件」，会指出运行时的错误，以及带了整套程序、文件太大、用了 Node.js 的写法、权限太宽、没写作者和说明这类不合适的地方。提交到市场前会自动检查一次，市场那边也会再查一遍。

### 让 AI 来写

最省事的办法是让 AI 连上播放器的 MCP：打开播放器，在 AI 工具里加上地址 `http://127.0.0.1:19520/mcp`，例如 Claude Code 里是 `claude mcp add --transport http lx-music http://127.0.0.1:19520/mcp`，然后直接说你要什么插件。播放器装在服务器上并设了访问密码（`LX_WEB_TOKEN`）时，再加上请求头 `Authorization: Bearer 密码`。它能自己走完全部步骤：

1. `lx_plugin_dev` 的 `guide` 读这份说明。
2. `lx_create_plugin` 从最接近的模板建一个，主题、布局、语言、字体、音源、播放引擎和脚本都可以。
3. `lx_edit_plugin_source` 写脚本和清单，保存后马上生效。
4. `lx_plugin_dev` 的 `check` 检查，把出错、没写的权限、太大的文件和用不了的写法列出来。
5. `look`、`press`、`play` 看每一页的内容、按每个按钮、放里面的歌。
6. `lx_market` 的 `pack` 打包。

样子好不好看，AI 用这些工具看不到，要你自己看一眼。要运行程序的插件，也要你在播放器里点「允许」。

没有连 MCP 时，AI 不知道这个播放器，不说清楚就会按它熟悉的办法做成网站加服务程序。这时把说明全文也给它（「开发插件」里能复制，也是 `plugins` 文件夹里的「插件开发说明.md」），让它写出清单和脚本，再贴进新建的插件里。

不管连没连 MCP，都先把下面这段话给它，在最后写上你要的功能。「开发插件」里点「复制给 AI 的话」就能复制：

```text
给 LX Music 原生版写一个插件。

先连上播放器的 MCP：http://127.0.0.1:19520/mcp （播放器要开着）。连上后用 lx_plugin_dev 的 guide 读完开发说明，再用它的工具直接在播放器里新建、修改、检查、试用和打包，不要在别处另建一个项目。
连不上的话先告诉我，并向我要「插件开发说明」的全文。没有读过说明就不要开始写，也不要凭经验猜接口。

必须做到：
- 有功能的插件只有一个清单（.plugin.json）和一个脚本（.js），runtime 是 sandboxed-script。主题、布局、语言、字体只有清单和它用到的文件，不写脚本。
- 脚本由播放器里的 QuickJS 运行，不是 Node.js，也不是浏览器：没有 require、fs、document、fetch。
- 不带任何程序，不开本机端口，不打开浏览器。联网只用 lx.fetch。
- 视频用 lx.page 的 { video } 内容块，只给地址，不要自己带播放器或解码器。
- 页面用 lx.page 的内容块，由播放器来画。{ html } 只用在内容块做不到的地方，并说明为什么。
- 声音交给播放器放：分集放进 { songs: [...] }，不要自己写播放器。
- 设置和记录用 lx.store。permissions 只写实际访问的域名。
- 要小要快：整个包 1 MB 以内，脚本 200 KB 以内；不带 node_modules 和网页框架；没有人看时不访问网络、不定时运行；列表分页取；图片只写网址。
- 列表和人物要取完整，不截断。出错时写出看得懂的原因。
- 如果我要的功能用这些接口做不到，先告诉我哪一点做不到，不要自己改成别的做法。

开始之前，先列出每个功能用哪个接口来做，我同意以后再写。
写完以后，按「做完以后检查一遍」逐条给出实际结果，没有试过的写「没有试过」。

我要的功能：
```

## 编译在程序里的部分

内置的解码和混音、数据库、窗口本身是用 Rust 编译在程序里的。它们也显示在插件中心，可以停用和修改配置。播放可以换成自己的引擎，声音可以装 VST3 效果器，窗口里的内容可以完全换成自己的网页。要改这些部分的内部做法，就改源代码再编译，清单在 `crates/lx-plugins-official/src/lib.rs`。
