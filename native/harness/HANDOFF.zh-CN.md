# LX Music 原生版开发说明

更新于 2026-12-23。用户能看到的功能和用法在 [README.md](README.md)，插件的格式在 [PLUGINS.zh-CN.md](PLUGINS.zh-CN.md)，这里只写开发需要知道的内容。

## 先看

- 原版代码是功能的标准：`src/main`、`src/renderer`、`src/common`。移植前先读原版实现。
- 某一台电脑上的路径和笔记写在 `HANDOFF.local.md`，它不进仓库。
- 目标：全部功能插件化、内存和 CPU 占用低、界面接近 Apple Music、中文排版细致。

## 结构

| 目录 | 职责 |
| --- | --- |
| `apps/lx-harness` | 入口、启动参数、组装 |
| `apps/lx-mobile` | 安卓和 iOS 应用：`src` 是给两边用的 Rust 库，`android` 是 Java 和打包脚本，`ios` 是 Swift 和 Xcode 工程 |
| `crates/lx-contract` | 插件清单、命令、快照、界面语言（`lang.rs` 与 `assets/lang/*.tsv`）。不依赖其他 crate |
| `crates/lx-kernel` | 插件注册、互斥分组、预设、重载、主题、脚本插件模板 |
| `crates/lx-plugins-official` | 官方插件清单（`lib.rs`）和业务逻辑（`runtime.rs`、`runtime/*.rs`） |
| `crates/lx-runtime` | 播放、解码、音效、平台接口、歌词、下载、同步、VST3、MPV、QuickJS、网络 |
| `crates/lx-shell-win32` | Windows 窗口，每个页面一个文件（`win32_app/*.rs`），控件在 `kit.rs`，对话框在 `form.rs` |
| `crates/lx-shell-web` | HTTP 服务和网页（`ui.html`、`pages.js`、`desk.js`、`lang.js`）。不依赖 lx-runtime |
| `crates/lx-mcp` | MCP 工具 |

每个源文件开头有一句说明它负责什么。

### 布局

- 播放栏、快捷栏和主页由 18 个部件组成，名称和能放的区域在 `lx-contract/src/layout.rs`（`LAYOUT_PARTS`、`LAYOUT_ZONES`）。布局插件的 `slots` 写每个区域里有哪些部件，`free` 写悬浮部件的位置（0～1）。
- `LayoutTokens::settle` 保证每个部件正好出现一次：漏写的回到默认位置，重复和不认识的忽略。所以加新部件时，旧的布局文件不用改。后来加的部件写进 `LATER`，旧布局里漏写时收起来，这样旧外观不变。
- 网页的部件是真实元素，由 `desk.js` 移动，不重新生成；Windows 的部件在 `parts.rs` 绘制，拖动在 `arrange.rs`。加部件时两边都要做，再加进 MCP 的说明。
- 默认布局是 `layout.cover`「封面」，旧的默认布局 `layout.apple-music` 还在。封面颜色、图标颜色、歌单顶部、侧栏封面和歌曲行内容都是布局的字段（`cover_tint`、`icons`、`list_header`、`list_covers`、`row_parts`），默认值就是旧外观。放在布局里而不是主题或 `lx.style` 里，是因为 Windows 窗口不认 CSS，而且全部主题都能配着用。设置在「外观 › 界面样式」。
- 设置的分类只有一张表：`lx_contract::settings::TABS`，写着每个分类和里面的分组、先后。Windows 的 `settings.rs` 和网页 `pages.js` 的 `SETTINGS` 都照它排，加设置前先在表里找位置：和歌词有关的一律放「歌词」（桌面歌词除外），程序本身的放「常规」，同一个设置只出现一次。改分组名或搬家时把旧位置写进同一文件的 `MOVED`，插件写的旧路径（`lx.add`、`lx.change`）才照样有效。测试：`verify_settings.mjs` 按五种平台核对网页，Windows 的单元测试核对窗口。
- 旧版本升级时只换一次：内核 `dress()` 用 `LayoutTokens::with_covers` 把用户原来的布局（宽度、字号、部件位置）套上新外观，写进 `layout.cover` 的文件，原来的布局文件不动。换过以后 `active-plugins.json` 里的 `look` 是 1。
- 封面颜色只有一套规则：`lx_contract::tones` 给出深色和浅色主题各用的颜色，压到文字看得清。Windows 在 `win32_app/tone.rs`（一列像素拉宽，几乎不花时间），网页问 `/api/tone`，结果留在内存里。车机不显示，因为旧车机的 WebView 滑动会变慢。 本地歌曲的封面写成 `file:` 加路径，网页用 `/api/cover?of=` 取图；它和 `/api/tone` 都只认当前列表、最近播放和歌单里有的封面（`lean::listed`），不能拿来读别的文件。歌曲行不取，免得长列表每行读一次文件。
- 松开后发 `layout` 命令，内核写进当前布局插件的文件。播放器自己写的文件不提示「插件文件已更新」（`reload_by_hand`）。
- 侧栏里「我的歌单」的上下位置是布局的 `lists_shift`（像素，0 是默认）：窗口在 `win32_app/split.rs`，网页在 `desk.js` 的 `splitSide`。上下两边都至少留一行，放不下的部分滚动。测试：`.scratch/work/bili/split.py`、`web-split.mjs`。

### 启动方式和图标

- 选项 `start_in`：空为询问，`window`、`browser`。Windows 的询问窗口在 `win32_app/start.rs`，带链接、命令、`--view`、`--hidden` 或 `--headless` 启动时不问。正式版是 GUI 子系统，从终端启动时 `console::join` 接回输出。
- `apps/lx-harness/src/mac.rs` 是 macOS 应用：直接调用 Objective-C 运行时（AppKit、WKWebView），没有新依赖。程序在 `*.app/Contents/MacOS/` 里或带 `--app` 时使用；带 `--headless`、`--web`、`--mcp` 时仍是命令行程序。
- 图标由 `node assets/icons/make.mjs` 用 Chrome 画出全部尺寸（`.ico`、`.icns`、网页、托盘）。`apps/lx-harness/build.rs` 自己写 COFF 资源，把图标和版本信息放进 exe，不需要 windres。
- 网页里选文件夹用 `lx-shell-web/src/folders.rs`（`/api/folders`，只列目录名）和 `menu.js` 的 `choosePath`、`pathField`。所有填路径的地方都应该用它。
- 标签名：页面在后台时浏览器会放慢定时器，所以由一个 worker 每 2 秒问 `/api/title`。

### 歌单广场和调性

- 歌单的 created/updated 均用秒，0 表示未知。搜索和广场共用 runtime/shelf.rs 的详情队列，按来源与歌单编号去重，最多 8 个工作线程。首个和末个结果即时显示，中间最多每 200 毫秒刷新一次。进入本地音乐、其他歌单、搜索或广场时，上一页退订，保留已有列表和排序。回来时按缺项重新订阅。切换设备视图、后台刷新曲库都不算离页。共享任务完成后先结算每个订阅者的 remaining，再单独调用其回调，一个回调异常不会跳过其他页面。
- 网页按现有会话标识 who 发送 POST /api/catalog-view?page=search|songlist|other&who=…，空标识只用于主窗口，不能省略 who。只报告页面类别变化。新页面类别可以先于上一条通知的回执发出。Win32 在 render_frame 同步同一 CatalogView。两端都不改变最后操作设备，不取消正在打开的歌单。隐藏时收到晚到结果也不启动查日期。search/tips 只更新联想词。
- CatalogView::Search 只用于实际显示歌单搜索结果的页面。单曲、空热门页按 other 处理。提交期间只报告真实离页，旧卡片不配新标题。网页的搜索框、切平台和切类型统一走 submitSearch。换词时不发送短暂的离页通知，等宿主接收最新命令、清空旧列表后，核对关键词、来源与类型再通报。Win32 同步提交后按显示中的关键词和类型判断，不读取正在输入的文字。热门词命令不会恢复旧详情，返回原结果时由页面通知续查。搜索框失焦后延时关闭联想，回调时先检查焦点。实际编辑立即取消旧选择，回车读取输入框当前内容。
- 网页第一次请求前同步选定标签页标识。浏览器可能把 sessionStorage.lxScreen 复制到新标签，复制操作还可能报告 back_forward。先排除 localStorage 中 lx:live:<标识> 仍存在的标签，再按刷新、历史导航或匹配的 window.name 恢复原标识。pagehide 移除标记，从前进后退缓存恢复时重新登记。主窗口继续使用空标识。标识只用来区分界面，不作身份认证。
- 网页的 search-online 和 /api/catalog-view 共用发起顺序。view_run 取 web_run，view_epoch 取文档首份快照的 web_seq，view_seq 从 1 开始。新文档及从前进后退缓存恢复后的首个 /api/snapshot 携带 init=1，常规轮询不带。宿主在生成首份快照的同一把锁内为该 who 初始化搜索和页面两项记录。进程重启后从新快照重新计数。三个参数全缺省时保留旧接口行为。只传一部分、重复传参、进程不符及无效序号都不执行。
- 在同一把内核锁下，按 (view_epoch, view_seq) 各自比较最后搜索和最后页面。切页只更新页面。新词替代旧词，只有搜索比切页更新时，才在清空旧结果后更新页面可见性。先搜词再打开歌词，哪怕请求迟到也会保留新卡片，隐藏期间不补查日期，回到结果页才续查。过期的切页通知返回 204，过期搜索返回 {"ok":false,"superseded":true}，不触发插件、不写历史。网页只在当前提交被拒时按快照恢复显示。
- 整单插件在 bus/forms.rs 核对声明总数，按与曲库相同的 Song::key 通过 PlaylistTracks 校验。与内置咪咕一样保留首次出现的曲目顺序。连续 8 行为已见标识，或超过 2 个且超过五分之一的行重复时拒绝。内置分页也逐页检查。IncompletePlaylist 是明确的完整性错误，bus 不再转请求其他提供方，防止后续 HTTP 错误遮盖原因。
- 打开歌单或在播放器加载曲目时，暂缓同平台新的详情请求。正在读取的详情允许读完，其他平台照常工作。选曲优先权由 player 的 Loading 状态持有，暂停时交还，恢复时重新申请。预取不占用。线程名额先交给 Worker，线程创建失败或异常退出也会归还，并清理失去执行者的订阅。
- runtime/screens.rs 的 Loads 按设备共享给目录、搜索翻页和广场。每台设备最多两个前台加载任务，新请求只保留最后一个等待项。请求被替换、页面离开或设备被淘汰时取消，歌单优先权立即交还。catalog::Request 在同步调用期间生效，跨线程分页显式传递。正在阻塞的系统调用或插件调用可返回，后续分页、目录重试和读取数据块时会检查取消。旧答复不能发布。
- 咪咕搜索列表的 ts 是标签数组。日期取歌单详情的 publishTime，缺失时用 createTime。仅在内置咪咕的本地排序已经请求多页时，广场才会同时取至多 3 页，仍按页码提交。第三方广场插件按原顺序逐页调用。打开已有标题的歌单直接取曲目，导入分享链接仍取介绍。曲目按每页 50 首、每批最多 4 页处理，总数必须一致且不超过 10,000，先核对每页去重前的原始行数，再按页码合并、去重。保留少量重复或有编号的下架占位所对应的其余曲目。必要页失败、总数缺失或分页明显不完整时返回错误，不交给收藏更新或 Folia 的五分钟缓存。
- 咪咕目录、搜索与评论用 net::catalog_get_compressed 请求压缩 JSON。传输和解压后分别限制大小。目录 GET 遇到连接中断、超时或 HTTP 5xx 时，从头再读一次。HTTP 4xx、超限和解析错误直接返回。搜索、广场和评论不再整批重试，也不重复执行第三方插件。账号和取流协议未改。
- 排序在 `runtime/plaza.rs`：平台不支持时先取 `PAGES` 页再排。选择保存为 `平台,排序;顺序,分类,分类名`。
- 播放栏里的调性和爱心：网页 `pages.js` 的 `lcdMore`，Windows `key.rs` 的 `in_bar`。位置不够时先收起调性，手机上两个都在播放页里。调性面板有两种外观：歌词页里的，和播放栏旁弹出的（网页 `showKey`，Windows `key::card`）；弹出时发 `look`，不动 `open`。
- 爱心只管「我喜欢」：网页 `likeNow`，Windows `ToggleLike`。「添加到歌单」菜单：网页 `collect`，Windows `picked::collect`。播放列表里的歌不一定在屏幕上的列表里，由 `runtime.rs` 的 `queued_songs` 找到；只给「添加」用，移除、屏蔽、转换仍只认屏幕上的歌。`playback.kept_in` 是正在播放的歌所在的歌单，`lists` 的 `put` 放入或移出，不管屏幕上是哪个列表。平台歌单由 `accounts.rs` 的 `own_songs` 先换成该平台的同一首歌（`catalog::surely_same`）。
- `SongKeyDto.whole` 是整首统一。整首的调从分段识别到的调里选最合适的一个，不会得出一个哪一段都没有的调。手动改过的歌保持自己的方式。
- macOS 的系统代理由 `net/portable.rs` 的 `Chosen` 用 `scutil --proxy` 读取，15 秒内不重复读；环境变量优先，只支持 HTTP 代理，不支持自动代理脚本。
- 后台任务的进度卡片：快照的 `jobs`（`lx-contract/src/jobs.rs`，由 `runtime/mpv.rs` 的 `jobs()` 汇总），网页是 `drawJobs`，每半秒单独更新，不受输入框和下拉框的焦点影响；Windows 是 `win32_app/jobs.rs`。
- MPV 的自动安装在 `lx-runtime/src/mpv/install.rs`：版本、大小和 SHA-256 写死在 `known()` 里，升级 MPV 时一起改（发布页 API 里有 `digest`）。状态在快照的 `mpv`，命令是 `mpv`（`install`、`stop`）。装好后由 `take_engine` 让内核换引擎；中途用户选了别的引擎就不换。测试用 `LX_MPV_PACKAGE=地址|字节数|sha256` 换来源，见 `verify_mpv_install.mjs`；`LX_ONLINE=1 node verify_mpv_real.mjs` 下载真的来试。
- 没有 MPV 时 `playback.engine_note` 写明原因，内置引擎代替播放；每 3 秒最多找一次，找到就换过去。
- 播放器启动的程序（MPV、播放引擎插件）要跟着播放器一起结束，崩溃时也一样：Windows 用 `process::Job`，macOS/Linux 用 `process::Guard`（一个等管道关闭的 `/bin/sh`）。新加长时间运行的子进程时两个都要接上。`verify_mpv_real.mjs`（`LX_ONLINE=1`）会强制结束播放器来检查。

### K 歌

- `lx-contract/src/sing.rs`：`SingDto` 和 `sing_sheet`（去掉作词作曲行，没有逐字时间时估算）。时间都是歌词时间，和 `position_ms + lyric_offset_ms` 比较。
- `lx-runtime/src/sing.rs`：`hear` 从歌曲里听出主唱旋律（自写 FFT，中置减两侧，泛音叠加找突出的音，两遍最平滑路径，第二遍以歌手的音区为中心，最后减去整体音准偏移）。`Tune::delay` 算歌声比歌词晚多少，整张谱跟着移动。`notes_of_a_file` 是对真实歌曲打分用的（`LX_SING`、`LX_SING_WORDS`）。四首儿歌 384 个字里 285 个和乐谱一致，差的大多是平台歌词最后两个字给得太早。
- `lx-plugins-official/src/runtime/sing.rs`：插件 `lyrics.sing`，只在 `lyric_view == "sing"` 时工作，离开就清空。
- 窗口里平时只重画歌词那一块（`stage::quick`）。播放列表、下载卡片这些盖在上面时（`stage::below`）要画整张，否则会被歌词盖掉。
- 画面：网页 `sing.js`，窗口 `win32_app/sing.rs`，两边数字相同，改一边要改另一边。麦克风音高：网页 `Voice`（WebAudio），窗口 `lx-runtime/src/voice.rs`（cpal，和听歌识曲共用 `capture::open`）。设了 `LX_NULL_AUDIO` 时窗口不开麦克风，用固定的 60 号音代替，测试不会碰到用户的麦克风。
- 逐字 LRC（`<mm:ss.xx>` 或行内 `[mm:ss.xx]`）在 `synced::build` 里由 `lyrics::enhanced` 转换，所有来源的歌词都经过那里。
- `verify_sing.mjs` 用合成的歌检查音高、自己导入的歌词和开关插件。
- 音高带的大小和字号在 `lx-contract/src/karaoke.rs`（`below`、`fitting`、`HEAD`、`REST`），网页 `sing.js` 里有一份相同的，改一边要改另一边。用户的比例是选项 `sing_words` 和 `sing_band`。
- 消音：`lx-runtime/src/vst3/voice.rs`。`Remover` 是播放时用的，单独一个 `Rack`（只装一个插件，设置在 `vst3-voice/`），排在音效和机架前面；插件给伴奏就原样播放，给人声就播放「歌曲 − 人声」，歌曲按插件的延迟往后对齐。`Splitter` 是离线听音高用的第二个宿主，优先级低。
- `lx-runtime/src/sing.rs` 的 `Apart::listen` 只送有歌词的段落进插件，比较频谱的强弱：`gives` 判断输出的是伴奏还是人声，`lateness` 量出没有报的延迟，去掉的太少就报「没有去掉人声」。人声的频谱用「歌曲 − 伴奏」的强度相减，不减波形，因为有的插件会把伴奏也改小一点。
- `lx-plugins-official/src/runtime/voice.rs` 管开关、记住每个插件的判断结果和提示文字。命令是 `sing`，MCP 是 `lx_sing`。「打开」不会跨重启保留。
- 用户要求：不预设、不推荐某个插件，用户选的就是默认；效果只在插件自己的界面里调，播放器里不再加音量之类的选项。
- 第一次使用时要拨的开关由 `voice.rs` 的 `knobs` 按参数名称找，找不到就由用户在插件界面里调。认错插件类型时可以用命令 `gives` 指定，界面上没有。
- `verify_voice.mjs` 用 `tests/vst3_host.mjs` 里的假插件检查：给伴奏的、给人声但不报延迟的、什么都不做的。真插件用 `a_plugin_finds_the_voice`（`LX_VST3_HOST_PATH`、`LX_VST3_TEST_PLUGIN`、`LX_SING`）。

### 我的曲库

- **主页的歌曲**：快照里的 `home`（`HomeDto`，`runtime.rs` 的 `home()`）：试听列表的前 30 首，空着时是我喜欢，和 `tracks`（屏幕上打开的歌单）无关。Windows 用 `KernelSnapshot::at_home()` 把它当作屏幕上的歌单来画，网页用 `onScreen()`、`listId()`，所以行、菜单和多选是同一套。播放要用 `lists` 的 `play` 带 `list_id`（`KernelSnapshot::play`）。按编号找歌统一走 `shown_song`，它也认主页上的歌。
- **试听的歌自动加入试听列表**：设置项 `keep_tried`，只在 `PlayTrack` 里处理（`keep_tried()`），所有界面和 MCP 都一样。

页面 `shelf` 是所有列表的总览，`library` 是单个列表。侧栏和手机底栏的条目 id 仍是 `library`，点击时打开 `shelf`（网页 `goTo`，Windows 在 `win32_app.rs` 里换），这样已保存的布局不用改。网页内容在 `pages.js` 的 `shelfHtml`，Windows 在 `win32_app/lists.rs` 的 `shelf`。`PlaylistSummary.cover` 是列表第一首歌的封面，没有就留空；有 `platform` 且可删除的算收藏的歌单。

- **「下一首播放」就是以前的「待播清单」**（编号 `queue`）。只有显示时换名：`store.rs` 的 `shown_name`。数据库、备份和导出的文件里仍是旧名，`Store::lists()`、`details()` 也返回旧名，要给用户看的地方都要过一遍 `shown_name`。旧名字的链接在 `links.rs` 里兼容，用户自己有同名歌单时先打开自己的。
- 空的 `queue` 和 `default` 只在侧栏里藏起来（网页 `sideLists`，Windows `lists::beside`），快照里一直有。
- **用户拿走歌曲一律用 `Store::take_out`**（`None` 是清空），不要用 `remove_keys`、`remove`：它在同一个事务里关掉「和平台自动同步」并给 `Follow::cut` 加一。程序自己的清理（`drop_samples`、播放后移出「下一首播放」）才用后两个。
- **拖动排序**：网页在 `desk.js`（`sorting`、`sendSorted`），Windows 在 `win32_app/reorder.rs`。拖动时只画一条线和一个跟手的小块，不逐行移动；长列表的行随时会换掉，所以只认歌曲编号（`data-id`），指针由 `#stage` 接住。用手指的界面（窄屏、车机、没有鼠标的平板，见 `stripped`）整列只有一个触摸区 `.t-grips`，横线画在每行的背景里：旧车机的网页组件滑动时，每行多一个元素就能看出变慢。鼠标界面仍是每行一个 `.t-grip`，停在上面才显示。落点用 `ListsAction::Place` 的 `before`／`after` 发出去，筛选时也不会错；`position` 是整张歌单里的位置。`Store::rearrange` 真的改了顺序才写入，并和 `take_out` 一样停止平台同步。
- **和平台自动同步**：打勾只记在本机（偏好 `list_updates`，结构是 `Follow`），默认关。`Updates` 排队时记下 `cut`，写入用 `Store::refresh`，在同一个事务里再比一次：`cut` 变了就整份作废，所以慢的回答不会把刚移走的歌填回来。
- 其他设备移走的歌：协议里分不出是用户删的还是平台下架，`share` 把它们记进 `Follow::removed`。下次自动同步时，平台上还有就说明是用户删的，停止同步并提示；平台上也没有就照常同步。
- 启动时的失败不弹提示，原因在 `PlaylistSummary.failed`，写在歌单页面上。
- 清空前的问句由网页 `clearText`、Windows `lists::clearing` 生成，两边的文字要一样（语言文件里按整句翻译）。MCP 要带 `user_agreed=true`。

### 桌面歌词和歌词岛

- 两个平台共用：`lx-contract/src/overlay.rs`（显示哪几行、有哪些按钮、按钮的图形）和 `lx-contract/src/scene.rs`（流动、阶梯、倾诉里每个字在哪）。它们只算位置，文字宽度由各平台通过 `Measure` 提供。
- Windows 画在 `win32_app/desk.rs`、`island.rs`、`scene.rs`。macOS 在 `apps/lx-harness/src/mac/`：`above.rs`（无边框窗口、定时器、菜单、和播放器通信）、`desk.rs`、`island.rs`、`draw.rs`（Core Graphics 和 Core Text，都用 `dlsym` 查找，不用链接）。没有另开网页，所以不多占一个网页进程。
- macOS 的坐标统一换成从主屏幕左上角往下数。窗口类 `LXOverlay` 覆盖 `constrainFrameRect:toScreen:`，否则普通层级的窗口会被系统推到菜单栏下面。
- 定时器用 `performSelector:afterDelay:`，自己带 autorelease pool；`NSApplication run` 只在处理事件时清理，不加的话后台会一直涨内存。`drawRect:` 可能在状态被借用时进来，这时跳过并要求重画。
- 网页用 `snap.platform` 以 `macOS App` 开头判断有没有这两个窗口（`pages.js` 的 `hasOverlay`）。应用连到另一个播放器进程时，通过 `/api/snapshot` 取状态，没有封面和真实的频谱。
- `verify_overlay.mjs` 只在 Mac 上跑：程序设了 `LX_OVERLAY_SHOTS` 时不开主窗口，往那个目录写 `want` 文件就把两个窗口存成图片，并写出位置、层级等。`LX_KEEP_SHOTS` 指定保留图片的目录。

- 直播方式：什么时候倒数、显示前奏还是间奏由 `overlay.rs` 的 `Cue` 决定；网页 `/live` 是独立的 `live.html`，数据来自 `lx-shell-web/src/live.rs`，歌词只在换歌时发送一次。检查用 `verify_live.mjs`。

### 歌词页和播放栏的操作

- 网页在 `lyrics.js`：上方按钮、「时间」和「Aa」两张卡片、「更多控制」、滚动时的定位线（`sight`）、右键和长按的菜单。Windows 在 `win32_app/stage.rs`（页面、定位线 `aim`、两个菜单）、`panels.rs`（卡片）、`deck.rs`（封面下面的进度和按钮）。两边的文字和顺序要一样。
- 定位线只画在歌词两边的空白里。滚动后 4 秒消失并回到正在唱的一句；▶ 从那一句开始播放。手指点一句歌词只把它移到中间，鼠标点一句直接跳。
- 歌名最多两行。没有空格的长文件名按宽度断开：网页用 `overflow-wrap:anywhere`，Windows 用 `first_row`。
- 播放栏的 `more`（更多控制）里是速度、定时停止、音效和桌面歌词。没有动过播放栏的旧布局升级时自动换成新的排法（`LayoutTokens::calm`），自己排过的不动。
- 「播放位置」只有一个设备、也没有网页在出声时不显示。

### 侧边栏、发现和设置搜索

- 侧边栏的分组在 `lx_contract::nav_group`（`find`、`mine`、`tools`），布局字段 `nav_groups` 关掉就是以前那样一行一行排。条目 `discover` 代替 `songlist` 和 `charts`（两个页面还在，由「发现」上方的两个标签切换，记住上次看的是哪个）。没有 `discover` 的旧布局由内核 `active_layout` 补上：两个旧条目都收起来的人也看不到它。
- 「工具」网页在 `pages.js` 的 `toolsMenu`，窗口在 `win32_app/home.rs` 的 `tools`。侧边栏里的「下载管理」不改名：插件按界面上的中文找东西，文档里的例子就是它。
- 设置的「高级设置」：清单是 `assets/settings-advanced.tsv`，以全角空格开头的行跟着上一行走。同义词在 `assets/settings-words.tsv`，一行一组。网页 `settingsPage`、`settingsFound`，窗口 `settings.rs` 的 `split`、`found`。网页的 `SETTINGS[tab](s)` 本身不变，`group()` 只在画设置页时才把高级的挑出来。
- 网页的几个 JS 文件拼在一起，顶层名字共用一个空间，新名字先搜一遍有没有重复。

### 每台设备各看各的

- `lx-plugins-official/src/runtime/screens.rs`：打开的歌单、筛选、搜索、歌单广场放在 `Screen` 里。运行时手里始终只有一份，`look_from(设备)` 换上别人的，用完换回窗口的（编号是空的）。最多记 12 台，最久没来的先忘掉。给运行时加「屏幕上看的东西」时，要同时加进 `Screen` 和 `trade`。
- 网页、MCP 一律用 `lx_kernel::seen(&kernel, 设备)`，离开作用域自动换回，不要直接 `lock()` 后打开歌单。网页每次请求带 `who`（`whose()`，标签页各有一个；应用自己窗口里的网页是空的）。不带 `who` 时跟随最近一次成功操作的设备。只读快照、预检、失败命令都不换目标。MCP 内置工具可传 `who` 选择已有设备，也可用 `expected_list_id` 校验当前列表。
- 网页的列表版本号（`lean.rs`）也按设备分开，不然两台设备会互相让对方重新下载整张列表。

### 移除、撤销和放不了的歌

- 右下角的卡片都在 `snapshot.jobs`（`lx-contract/src/jobs.rs`）：`UNDO` 是「已移除 · 撤销」，`TROUBLE*` 是放不了的歌，带「重新定位」「导入音源」「重试」。同一句话已经在卡片里时不再提示一遍（`told_by_card`）。逻辑在 `runtime/cards.rs`。每台设备只保留最近 10 秒内最后一次移除，按钮将卡片的 `id` 原样传给 `ListsAction::Undo.operation_id`。只在恢复成功后消费。当前播放列表还要恢复位置和播放进度，用户已经另选了歌时尊重后来的操作。
- 本地移除先发 `AskRemove`。网页和 MCP 从本次回复顶层读取 `confirmation`，Win32 在同一个内核锁内读 `removal_confirmation()`。预检失败或缺少凭据时停止。`message=ok` 表示没有关联歌单，仍须回传凭据。MCP 还要求 `user_agreed=true`。每台设备只保留最近一次预检，凭据两分钟失效，不能自动续签、换设备或复用。
- `Store::local_removal` 同时记录歌曲、歌单身份、名称、行号和曲库版本。仅当目标涉及待播或最近播放时才关注相应版本。`take_local` 在 `BEGIN IMMEDIATE` 事务内重新核对，变化时整批拒绝。普通曲库的其他写入也可能要求重新确认。
- 曲库里的本地歌曲单独存一张表，不再靠「试听列表」。丢失的文件由 `lx-runtime/src/missing.rs` 判断，歌曲带 `missing`；重新定位在 `runtime/relocate.rs` 的后台线程里完成，等待回执前要释放内核锁。同名时按目录和元数据双向检查，无法唯一匹配就让用户选文件。写入前重新核对源和目标，任一冲突整批回滚。
- `RelocationPaths` 在写锁外按卷和文件编号查重，取不到编号时使用规范化的路径。写事务内再次核对已存路径和整批目标。重定位成功后同步各设备的撤销卡和独立播放队列，回执尚未应用时保留撤销卡并提示稍后重试。
- 撤销时，`put_back` 将 `Taken.local` 和 `Taken.songs` 中的身份键一起交给 `RestorePaths`，按重定位规则检查整批本地文件。取消喜欢、普通歌单和删除整张歌单的记录只在后者。已按原键重新导入的记录保留，其他路径指向同一文件时整批拒绝。验证在 `put_back` 的第一条写操作之前完成，失败时保留原撤销卡。
- 播放来源由 `PlayOrigin` 区分，只有自动接续跳过坏歌。用户控制命令经 `player::Controller` 发送，原生回报和错误须匹配最新播放版本。网页的 `sound`、`intent`、`jump` 校验覆盖整条回报。旧网页没有 `intent` 时仍兼容，缺少 `jump` 只适用于尚未跳转的流。暂停后回报不能把位置清零。
- 移除当前曲目时记录自动消耗的待播项和所在位置。撤销时如有后续播放操作，保留最新播放状态，只补回队列项目和索引。恢复待播项还要核对待播版本。移除本地歌曲或撤销时，只有实际删除或插入待播记录才更新待播版本。
- 非零位置恢复使用一次 `PlayAt`。打开失败与该次播放使用同一版本，用户随后主动跳转仍会淘汰旧回报。已落盘的 WAV 在选择输出引擎前检查文件头和 `data` 块声明长度。`fmt ` 横跨音质探测的 128 KiB 边界时，仍按实际文件长度核对数据。正在缓冲的文件、未声明长度的流不套用这项长度比较。
- `verify_repair.mjs` 覆盖重定位、播放顺序、跨设备撤销、影响范围、播放失败和最近播放，`verify_mcp.mjs` 和 `verify_look.mjs` 分别检查设备选择和旧布局迁移。
- `verify_rel4_paths.mjs` 验证本地移除、取消喜欢和歌单移除撤销时的路径别名和整批回滚。`verify_rel4_playback.mjs` 验证跨设备播放意图、待播恢复、跳转后的过期回报和播放队列路径迁移。`verify_repair.mjs` 另含移除确认竞态、重定位后撤销和 WAV 读取边界对照。`verify_browser.mjs` 在隔离浏览器里验证损坏文件的三种语言提示、重试和待播。
- 交叉回归可单独运行 `node verify_rel4_paths.mjs exact case links`（同路径、大小写别名和硬链接下的撤销）、`node verify_rel4_playback.mjs waiting`（其他歌曲撤销与待播）、`node verify_repair.mjs R9_undoBadAudio R10_truncatedWav`（缺失和损坏文件，含真实短曲对照）。用环境变量 `LX_TEST_EXE` 指定当前测试程序。
- 检查用 `verify_hands.mjs`，侧边栏、菜单、设置搜索、手机长按多选、横竖屏和多台设备也在里面。

### 歌词页的背景

- 默认都跟着封面走，两边的做法不同。Windows 在 `win32_app/stage.rs`：`ground` 从封面取两个颜色画成渐变，`dark` 压到白字看得清，`calm` 再把过艳的颜色收柔和，明暗不变，本来就柔和的封面不受影响。
- 网页是封面本身模糊后压暗（`ui.html` 的 `.lyr-bg`），`brightness(.42)` 已经限制了最艳的颜色：纯红的封面显示成 `(107, 0, 0)`，而 Windows 没有 `calm` 时是 `(247, 0, 0)`。所以网页不用再收一次。
- 用户或布局可以指定颜色：布局字段 `lyric_back`（背景，留空跟随封面）和 `lyric_ink`（文字，留空自动）。指定的背景不经过 `dark` 和 `calm`，选什么就是什么。自动的文字颜色由 `lx_contract::ink_on` 决定，取对比度高的一个，任何背景上都不低于 4（有测试）；网页的 `lyricInk` 用同一个界线（相对亮度 0.203），改一边要改另一边。
- `lyric_clear` 和 `lyric_blur` 让外观的背景图片透出来，只在 `lyric_back` 有颜色、外观有图片时起作用（`LayoutTokens::lyric_through`）。画的顺序是图片、外观的压暗、歌词页颜色。自动的文字颜色看的是混合后的颜色（`lyric_seen`，网页是 `lyricSeen`），两边算法要一样。
- 主题可以自带这四个颜色（`config.lyric`，类型 `LyricLook`）。内核的 `active_layout()` 给界面看，已经把主题的颜色盖在布局上；`kept_layout()` 是布局文件里的原样，**写回布局只能用它**，否则主题的颜色会混进布局。主题自带颜色时，`layout set` 里的这四个字段写进主题，其余的照旧写进布局。浏览器跟随自己的系统深浅色时，用 `light_theme`、`dark_theme` 里的 `lyric`，这两个总是填好的。
- 模糊由播放器先算好（`lx_runtime::media::soften_points`），网页向 `/api/theme-picture?id=…&blur=1..100` 要一张小图，不用 `backdrop-filter`，旧手机和车机才不卡。会动的背景不模糊。
- 设置里的滑块按着时只改预览，松开才发命令；色相存不进灰色，所以网页的 `toneOf` 和窗口的 `tones` 会记住上次的色相。检查用 `verify_lyric_colours.mjs`，用 `LX_BROWSER` 指定 Chromium 61 可以查旧网页。
- 歌词页上不要直接写白色：Windows 用 `Paint` 里的 `ink`，网页用 `rgb(var(--on))`，画布用 `lyricInk()`。例外是全屏视频和全屏时的底栏，它们压在画面或黑色渐变上，一直是白字。

### 网页的全屏

- 全屏的是整个页面（`html.full`），不是 `#stage`，这样菜单、提示和播放列表也看得见。底部的 `#fullBar` 与用户自己排的播放栏无关，代码在 `pages.js` 的 `full*`，检查用 `verify_fullscreen.mjs`。
- 无界面的 Chrome 要先 `Page.bringToFront` 和 `Emulation.setFocusEmulationEnabled`，否则全屏报 `not granted`。

### 会动的背景

- Windows 实测（1080p30，窗口 1200×780，发布版）：约单个核心的 22%，内存约 200 MB，主要是显卡驱动；暂停 8 秒后放掉解码器，降到约 90 MB。不用显卡时处理器和内存都更高。

- 定位按钮浮在列表上：网页是歌曲行后面的 `.list-now`（`sticky`），直接放在 `#stage` 里，横屏手机上歌单头部占满一屏时也看得见；筛选时 `keepFinding` 会换掉头部以下的全部内容；Windows 是 `way::float`。
- 托盘菜单用 `popup::show_outside`，只看鼠标在哪里；窗口里的菜单用 `popup::show`，会贴着刚按的按钮。
- 歌词页常亮是 `options.lyric_awake`：网页 `keepBright`，应用里发 `/api/window?do=bright-on` 和 `bright-off`，浏览器用 `wakeLock`；Windows 是 `system::bright`。安卓和 iOS 各有一个 `bright()`，把行车、全屏视频和歌词页几种情况合在一起，不要在别处直接改常亮。
- 进度条右边的时间是 `options.lyric_length`：关是剩余时间，开是总时长。网页 `nowFrame` 和 Windows 的 `deck.rs` 各画一份，点时间也能切换。
- K 歌的按钮在手机和车机上（`compact()`）只占一行，其余的在「更多」里（`singMore`）。加按钮时先问唱歌时要不要按，不用的放进「更多」。高度不超过 500 像素时（手机横屏、矮的车机）按钮和播放器在右边一栏，样式在 `@media (max-height: 500px)` 里；歌词区跨整个网格，`.now` 要有 `z-index`，否则播放器看得见却点不到。录音的时间由 `tapeTick` 填，不要写进页面的 HTML，否则每秒重画一次、按钮滑回开头。
- 网页的字号一律写成 `calc(13px * var(--fs, 1))`，`--fs` 是「字号」除以 16。直接写 `13px` 的话，用户改字号时它不会变。检查：`verify_lyric_page.mjs`。
- 手机选背景图片走 `/api/upload-picture`（内容直接放在请求里，最多 40 MB）。安卓键盘弹出时网页会变矮，所以背景画在 `body::before` 上，高度是 `--ground`（这个宽度下见过的最大高度）。
- 主题的 `picture` 按扩展名判断会不会动（`lx-contract` 的 `moving`）。`/api/theme-picture` 支持分段读取，`still=1` 给第一帧。
- 网页放在单独的一层 `#motion`，`restMotion` 决定停不停。
- Windows 在 `win32_app/motion.rs`：解码在单独的线程，视频用 Media Foundation，能用显卡就用显卡。窗口内容只在变化时画，画两次（黑底和白底），相减得到每个点透过多少背景，新的一帧只垫在下面，不重画界面。窗口越大帧率越低，界面线程最多用一个核心的十分之一。
- 检查用 `verify_background.mjs`；真正的解码要在窗口里看。

### 字体

- 名称从字体文件的 `name` 表读（`lx-contract/src/fonts.rs`），系统字体的列表在 `lx-runtime/src/fonts.rs`，三个系统各一种办法。选择和导入在 `lx-kernel/src/fonts.rs`。检查用 `verify_fonts.mjs`。
- Windows 窗口：默认的微软雅黑用 GDI+ 画，其他字体一律用 GDI（`typography::family`），因为 GDI+ 不认识没有安装的字体，有些字体还会画得又细又断。「字重」是布局的 `font_weight`；Windows 把每种粗细列成单独的字体名，由 `typography::face` 找最接近的，网页是 `ui.html` 的 `weigh`。比较用 `.scratch/work/i46/fam.py`。

### 视频

- `lx-runtime/src/video.rs` 的 `Film` 找到地址并转发给网页（`/api/film`），画面跟着播放器的时间走，本身没有声音。用内置引擎放 MP4 时，`SoundOnly` 把画面轨道藏起来，否则解码器会反复重来。检查用 `verify_video.mjs`。

### 自绘页的内嵌原生视频

- 用法见 [插件说明](PLUGINS.zh-CN.md#内嵌原生视频)，供应方协议和测试步骤见 [原生接入](docs/inline-video.zh-CN.md)。这是 iOS 的可选画面、解码和网络能力。选集、画质和连播策略都由当前脚本插件决定。普通 `{ video }` 仍用下一节的播放链。
- `own.js` 绑定当前沙箱，`inline-video.js` 报告完整矩形和可见裁剪区。iOS 的 `InlineVideo.swift` 只接自己的主页面，`InlinePlayback.swift` 把不接触摸的 AVPlayerLayer 垫在 WKWebView 下。离开页面、切换脚本、Web 进程退出或场景断开要关掉整个会话。旧版网页由 `crates/lx-shell-web/old/make.mjs` 一起生成。
- `bus::ask_from` 记录谁真正提供了页面。脚本注册取源函数，`inline_video.rs` 用脚本的运行实例和会话标识校验一次性回答。QuickJS 的操作 14 走单独的字节通道，Swift 回调只在内存里接收，不走网页、HTTP、MCP 或命令日志。脚本退出和 Session 丢弃时都要撤销。
- `InlineMedia.swift` 只把内部标识交给 AVFoundation，范围读取由 `InlineRanges.swift` 负责。供应方须使用受限读取器。当前未注册第三方内核。公开样片、部署目标和模拟器结果都不能当成旧系统加密真机验收。

### 插件的视频

`lx.page` 的 `{ video }`。界面只有一份 `lx-shell-web/src/film.js`（`lxFilm(box, api)`），选集、连播、提前准备、重试、换画质、全屏都在里面，各平台只换解码：

- Windows：`win32_app/film.rs` 借出一个子窗口，`film.html` 在 WebView2 里画控制条，消息来回。没有 MPV 时就由 WebView2 放。
- Linux 桌面：`linux_window.rs` 的 GtkOverlay 上放一块 X11 画面，页面经 `/api/screen`（只收本机）下命令。
- 上面两个都用 `lx-runtime/src/film.rs`：单独的 MPV 进程，和音乐的 MPV 互不相干。旧版 MPV 不认识的参数写进 `mpv.rs` 的 `NEWER`，启动失败时去掉重来（Debian 12 是 0.35）。
- 安卓：`FilmView.java`，两个 `MediaPlayer` 轮流用，画面在网页上面，点击穿过去。
- Mac、iPhone、网页、Docker：`film.js` 里两个 `<video>` 轮流用。
- Mac 和 iPhone：系统只认 `hvc1`，文件写 `hev1` 就不放。`film/relabel.rs` 经 `/api/episode?url=`（只收本机、只收插件正在放的地址）边传边改这 4 个字节，`film.js` 的 `api.mend` 在第一次失败后改走这里，成功后后面几集直接走。每条线由自己的线程读。原站常有一条线每秒只来几十 KB、换一条就飞快的情况，所以按片子的码率（总长 ÷ 时长）判断：有人在等而这条线 1.2 秒内不够快，就在旁边再开一条，谁快用谁（`Race`）；2.5 秒没有回应也会并行再问（`hurry`）。查这类问题用 `.scratch/work/engine/trace/trace.py`，它给源码的副本加上记录。用户自己的视频引擎在 Linux 上要加 `--vo=gpu,xv,x11`，否则没有显卡时 MPV 会单独开窗口。用户明确说过：不要单独弹出 MPV 窗口，画面必须在软件里。macOS 不让别的进程画进我们的窗口，所以 Mac 的视频不用 MPV。

谁来放、控制条长什么样，都是插件（用户要求：全部是插件，不写进主程序）：

- 分组 `video-engine`：`video.system`、`video.mpv`（Windows 和 Linux，默认）。`runtime.rs` 的 `poll` 用 `film::choose` 告诉 `lx-runtime/src/film.rs` 用哪个：`mpv`、空（系统），或用户插件的编号。`ready()` 为假时页面自己放。用户的引擎走 `film/guest.rs`，命令和回报与音频引擎同一套（`foreign.rs`），多一个 `window`。报了 `position` 才算开始：MPV 一启动就会说「没有暂停」，那时还什么都没有。
- 分组 `video-player`：`video.player` 是 `film.js` 里原来的控制条；用户的由 `lx.videoPlayer` 交来，放在快照的 `ui.players`，`film.js` 的 `wear` 把它装进隔离的框，`report` 告诉它状态，`ordered` 听它的命令。画面、解码和出错提示不在里面，所以每个平台都能用。
- 换引擎：窗口在快照变化时调用 `film.use(编号)`（`own.js` 的 `chosen`，Windows 是 `embedded.rs` 的 `CHOSEN`），`change` 从原来的位置接着放。选了系统解码却放不了时，`aid()` 提出换成 `video.mpv`；为视频装 MPV 一律 `then_use: false`，不动音乐的引擎。
- 声音从哪里出（用户要求：所有视频都跟随播放器选的输出设备，播放中也能换）。`runtime.rs` 的 `poll` 把设备名交给 `film::output`，之后分三种：
  - MPV 和用户的视频引擎：直接告诉它（`film.rs` 的 `Theater::device`，`film/guest.rs` 的 `device`）。引擎没有写 `device` 时，`prelude.js` 报 `deaf`。
  - Windows 的 WebView2：`sound-out.js` 的 `lxSink` 按名称找到设备再 `setSinkId`。浏览器只有在允许麦克风时才肯说设备的名称，所以选了设备时 `embedded.rs` 的 `may_choose` 给外层页面 `https://lx-view.invalid` 这个权限；外层从来不开麦克风，插件的框是隔离的，拿不到。
    权限生效后才打开页面（`attach`）。即使这样，Chromium 第一次出声仍可能走默认设备，所以 `film.js` 让视频先静音，等它真正播放时再指定一次设备（`again`）。
  - Mac 和 Linux 的窗口：WebKit 不列出输出设备，所以 `lxSink.by = 'player'`，网页把声音切成小段发到 `/api/loud`（只收应用自己的窗口），由 `player/page.rs` 播放，延迟约 0.1 秒。跨站的视频取不出声音，因此这时一律改走 `/api/episode?…&always`。
  - 插件自己的 `{ html }` 是隔离的，不能选设备：`lxSoundFrame` 在它的脚本之前装进去，把 `<video>`、`<audio>`、`AudioContext` 的声音交给外层（`lxSoundHost`）播放。没有选设备时什么都不动。
  - WebKit 只交出从网址来的媒体的声音，`blob:`、`data:`、MediaSource 一律给静音，顶层页面也一样；一接上 `createMediaElementSource` 就再也不会自己出声。所以 `lxSoundFrame` 先用一小段听不见的声音试（`probe`），取不到就不接，照常出声并经 `unheard` 提示。Mac 27.4 上还试过打开全部扬声器开关、私有的 `_webView:checkUserMediaPermissionForURL:…`，都列不出输出设备，不用再试。
  - WebKit 的隔离框也打不开 MediaSource 的 `blob:` 地址（`NotSupportedError`，默认设备下也一样），但接受 `video.srcObject = mediaSource`。`own.js` 的 `mediaSources` 替插件换成这种接法，别的浏览器不接受就照旧用地址，插件不用改；iPhone 只有 `ManagedMediaSource`，也给它起了 `MediaSource` 这个名字。测试：`.scratch/work/bili/mse.mjs`、`tone.mjs`。
  - 做不到就经 `film::trouble()` 或 `lxSink.lost` 提示。普通浏览器里不处理，设置里写明。测试：`.scratch/work/bili/winout.py <exe> mpv|web|frame`（要有第二个输出设备）。
- MPV 的音量是立方曲线，其他引擎是直线，所以交给 MPV 的音量都先经过 `mpv::volume`，两个引擎模板里也有同样的换算（`loud`）。
- 真窗口测试：`.scratch/work/film/engines.py <程序的完整路径>`，约 45 秒，五种情况轮流换。

播不了时给什么办法由 `film.js` 的 `aid()` 决定：窗口给 `api.mpv`（查看、安装、停止，用的就是播放引擎那套 `mpv/install.rs`），手机给 `api.other`，浏览器只有 `api.copy` 和 `api.visit`。只有原因是 `decode` 或 `source` 才给；`missing`（地址失效）不给，免得白装。Chromium 对两种情况给同一个错误号 4：地址失效有文字 `Format error`，不认识格式时文字是空的；Safari 都是空的，所以算 `source`，两种可能都说。从视频安装用 `then_use: false`，失败后重试用 `MpvAction::Again`，都不改变音乐的引擎。测试：`.scratch/work/film/help.py <exe> mpv|view`（真窗口，真下载）、`webhelp.run.mjs`。

触屏：按钮在手指抬起时就动作（`touchend` 里 `preventDefault` 再 `click()`），因为 iPhone 启动后第一次点按，系统的 `click` 最慢晚 1.6 秒。手指之后浏览器还会补一个假的 `mousemove`，2.5 秒内的不算（`byFinger`），否则全屏时第一下点按会把控制条先唤出来，接着又暂停。测试：`.scratch/work/film/touch.mjs`（Chromium 58 加 `--old 1`）。

画面盖在网页上面，所以 `spot()` 一直看有没有菜单挡住，挡住就收起画面。样式名都以 `lx-film`、`film-` 开头：`.film` 是歌曲 MV 的，它关掉了鼠标。地址只收 `https`，而且要在插件写明的域名里（`only_own_films`）。不收的地址会带着原因交给页面（`refused`），`film.js` 的 `lacks()` 在 3 秒后写出来；问了 30 秒还没有地址也会写明，都不会一直转圈。测试：`.scratch/work/film/lacks.mjs`（先开 `near.mjs`，它从本机放两段片子；维基的服务器连着测几次就回 429）。

用户的引擎每启动一次有自己的编号（`foreign::run_of`）。脚本重新加载后，正在放的那一首就算停了，不会只剩进度在走而没有声音。示例视频引擎等 MPV 的 `playback-restart` 才报位置：载入时它先报 0，那时画面还没有，慢的电脑上会差十几秒。

等多久算没反应由 `film.js` 的 `patience()` 决定：自己的引擎刚启动时 60 秒，其余 25 秒；报错后它又放起来了，提示会自己消失。iPhone 有时缓冲够了画面却停住（网慢时换集会遇到），所以 2.5 秒不动就在原位置重新打开，再不动 10 秒后再来一次（`pushed`）；系统暂停的、还在等数据的不碰。在模拟器上试过：暂停再播、跳转、换倍速都叫不醒它，缓冲到 4 秒、`readyState` 是 4 也会遇到，所以只看画面有没有在走。

iPhone 上快点两下只来一个 `click` 和一个 `dblclick`，别的浏览器来两个 `click` 再一个 `dblclick`，两种都要当成双击。播放器自己的下拉菜单选一项时先发 `input` 再发 `change`，中间不能重画，否则倍速和画质会跳回旧值；用脚本直接改 `value` 测不出来，要用真鼠标：`.scratch/work/film/human.mjs`。

几个容易踩的坑：

- 视频和 `{ html }` 的 `do` 用固定编号（`prelude.js` 的 `steady`）。普通按钮每次重画都换编号，只认最近两次；视频会在重画的同时自己报「开始放下一集」，用会变的编号就会丢。
- `embedded.rs` 里碰 WebView2 的调用都从 `alone` 进去：这些调用返回之前可能又送来消息，那时 `VIEWS` 正好被取走。页面还没报 `ready` 时的回答留在 `SAID` 里等。
- WebView2 有时起不来，或者自己结束，`once_more` 最多再试 4 次，原因写进标准错误。它的数据文件夹不能放在网络盘上（错误 0x80080005），测试时 `LX_NATIVE_DATA_DIR` 要指向本机磁盘。
- `WebView2Loader.dll` 在程序里带了一份（`assets/webview2`），旁边没有时放进数据文件夹再加载。发布包和自动更新只有主程序，别再指望旁边有它。
- 页面刚打开时可能还是旧内容：插件回答之前（`loading`）不新建播放器，否则会放起旧的那集，还告诉插件「在放这个」。
- 集号有来有回：播放器告诉插件「放到第几集」，插件重画时又带着这个集号回来。`film.js` 的 `echo` 认得出自己刚说过的，不然连点两次「下一集」就会来回跳。事件要按顺序到（`own.js` 的 `at.line`，`bus/ui.rs` 的 `press`）。
- 音乐让位给视频时，手里的旧快照还写着「音乐在放」，`loud`（窗口里是 `MUSIC`）要等看到真的停了才清掉，否则视频又被停下。
- MPV 的属性只在变化时才通知：下一集时长一样就不会说，所以 `film.rs` 的 `SAME` 每次都再问一遍。
- 中途断网时 MPV 会当成「放完了」，直接去放下一集。`film.rs` 的 `early` 看出离结尾还远，就在原位置重连（`Lost`，约 20 秒），再不行才报错。测试：`LX_CUT=15`（和 `60`）、`LX_VIDEO_OUTPUT=null`、`LX_MPV_PATH=…`，运行 `goes_on_after_the_line_broke --ignored`。
- 窗口很矮时，出现和退出全屏后各把播放器滚到看得见的地方一次（`own.js` 的 `reach`）。
- 安卓的解码器要到 `start()` 才启动，慢的机器要两三秒。所以离片尾还有 15 秒（按倍速换算）时，后台那集先静音解出第一帧，再停住回到 0（`FilmView.java` 的 `prime`；网慢时启动后还要缓冲好几秒，8 秒不够）；车机模拟器上换集的静止画面从 2.5～3.8 秒降到 0.24 秒。
- 安卓有些解码器遇到不认识的格式（例如 10 位 H.265）什么也不说：有的还谎报第一帧已出、随即播完，所以只认真正画出来的帧：有数据却 12 秒没画面（`stuck`），或没画面就早早播完（`blind`），都算不支持。地址失效时系统会自己重试近一分钟，所以由 `FilmSource` 直接看服务器的回答；HLS 则在 4 秒还没准备好时问一次（`check`）。
- 安卓的视频由 `FilmSource.java` 读（顺序下载、断了接着下，内存最多约 16 MB），不交给系统的网络读取：系统边放边查 mp4 的索引表（`moov`），它自己的读取会为此反复断开重连，网速够也会停一分钟。所以索引表一直留在内存里，查它也不算换了播放位置。断供时由 `FilmView.pace` 让声音画面一起停，存够约 5 秒再继续，否则声音会跑到画面前面。只有 HLS 这类分段列表仍由系统自己读。改动后先跑 `.scratch\work\film\srctest`（电脑上的坏网络测试）。
- 安卓的 `MediaPlayer` 刚轮到下一集时，偶尔说自己在播却停在头几帧，也不是在等数据（模拟器上停过 25 秒，直到页面重新打开）。`FilmView.wake` 发现 2.5 秒没动就换一个新的 `MediaPlayer` 从原位置接着放（`again`，已下载的数据留着用），再 5 秒没动再换一次。跳转叫不醒它，只多走几帧；停住超过 1.2 秒就算在等待，页面会写「正在加载…」。
- 启动 MPV 最多等 15 秒（`mpv.rs`），插件启动的程序最多等 60 秒（`program.rs`），程序自己退出就不再等。原来只等 5 秒和 10 秒，慢的电脑上会以为启动失败，视频就退回系统解码。
- 暂停中的 `MediaPlayer` 报告速度 0，这时设倍速会直接开始播放，系统却仍以为它暂停着。先 `start()`，再设倍速。倍速自己记着，别去问播放器（`getPlaybackParams`）：它在等网络数据时，这一问会让整个应用卡住好几秒。

测试：`node verify_film_logic.mjs`（不用浏览器），`node verify_film.mjs --exe … --browser … --part a|b`（真的剧集，要上网；`--web`、`--cdp` 可以接别的机器）。剧集是 Caminandes（CC BY 3.0）。

### 播放列表

`play-all`、`queue` 命令和 `/api/queue` 在 `runtime/queue.rs`。正在播放的列表（`playback_view`）与屏幕上的列表（`current_view`）是两回事。从里面移除或移动一首歌后，它变成 `playing:` 开头的独立列表，不影响原来的歌单。

- **搜索播放列表**：`/api/queue?find=文字`（`find_queued`），`places` 是每首歌在整个列表里的位置，`found` 是一共找到几首。找到的不是全部，所以搜索时不能拖动排序。
- **边打字边筛选**：网页的输入框由 `pages.js` 的 `findBox` 画，打字时 `keepFinding` 只重画歌曲，输入框不能重建，否则光标和拼音会丢。Windows 在 `win32_app/find.rs`：只有一个真正的 `EDIT`，盖在正在输入的那个框上，其他时候框是画出来的。
- **本地音乐**：`local:all` 是曲库里这台设备上的全部歌曲（`Store::of_this_computer`），不是歌单，每次打开都重新读。新的侧边栏项目会自动插到旧布局里它平常的位置。缺失状态统一读 `Track.missing`，网页和 Windows 在亮色、暗色下都优先标红歌名，恢复后按当前播放状态显示。移除前由 `runtime/cards.rs` 列出涉及的歌单，说明设备里的文件会保留。
- **查看专辑**：命令 `load-album`，各平台在 `lx-runtime/src/catalog/album.rs`，插件用接口 `album` 接管。歌曲里没有专辑编号时先按歌名和歌手搜索补上。
- **双击播放**：网页 `onlyAimed`，Windows `aimed`；两下要点在同一首歌上，只拦鼠标的第一下，手指和键盘不受影响。
- 检查：`node verify_finding.mjs`，旧浏览器用 `LX_BROWSER` 指定。

### 返回、定位和收起侧边栏

- **返回**：走过的页面和歌单由各个界面自己记，网页是 `phone.js` 的 `visited`，Windows 是 `win32_app/way.rs`。画页面时记一笔，所以从哪里打开都算。歌词页不算；搜索只留最后一次，因为搜索框只有一个。
- 曲库里没有的列表（专辑、排行榜、搜索结果）离开时由 `runtime.rs` 的 `leave` 记进 `been`，最多 8 个、3000 首，`open-playlist` 凭编号重新显示（`back_to`），不联网。正在播放的列表随时能打开。搜索结果再次显示时，`search.rs` 的 `resume` 接回它搜到第几页，「加载更多」继续可用。
- **定位**：网页 `locate`，Windows `way::locate` 只做标记，画歌曲行时（`tracks::around`）才知道要滚到哪里。
- **收起侧边栏**是布局的 `sidebar_hidden`，和别的布局设置一样所有界面共用，窄屏和车机界面（`compact()`）不理会，平板和电脑一样。调整布局时总是显示。网页收起后带 `side-right`，让 Mac 窗口按钮旁边的留白照常起作用。
- **侧边栏底部的部件**：Windows 在 `parts.rs` 的 `rows` 换行，网页是 `.side-zone` 的 `flex-wrap`。
- 检查：`node verify_back.mjs`。

### 歌曲缓存

插件 `library.song-cache`，做法在 `lx-runtime/src/kept.rs`，文件在数据文件夹的 `song-cache` 里。选项 `song_cache` 是 MB，默认 0（不保存），改成 0 时清空；它只属于这台设备，不随设置同步。

- 只存平台歌曲。文件名由平台、歌曲编号和想要的音质算出，所以换音质会重新下载。
- 只有完整下载、音质符合、不是别的平台顶替的、长度至少有九成的歌才会存。播放时照旧下载到临时文件，下载完整了再复制一份；播放缓存里的歌时，在临时文件夹给同一个文件另起一个名字（硬链接，不行就复制），所以清空、换输出设备都不影响正在放的歌。
- 每次播放会更新文件的修改时间，满了就从最早的开始删。清空只删自己放进去的文件；Windows 和别的系统都不会打断正在放的歌。
- 检查：`node verify_song_cache.mjs`。

### 插件能改一切

原则：用户的插件能换掉任何一项，内置的只是默认做法。加功能时要让它自动落在下面的机制里，`verify_ui.mjs` 会检查。

- **接口总线** `lx-runtime/src/bus.rs`：内容来源都按名称提问（`bus::or(名称, 参数, 读回答, 平常做法)`），插件出错时用平常的做法。内置接口的清单在 `bus/usual.rs`。
- **命令**：所有操作走 `KernelCommand`，插件用 `command:命令名` 接管。`scripts.rs` 里 `ALONE` 只归用户，`CLOSED` 插件不能自己发，`is_secret` 的内容不交给插件。新命令默认可以被接管。
- **界面**：网页在 `own.js`，Windows 在 `win32_app/own.rs`。每个部件都有「页面 › 分组 › 名称」这样的地址，由画出来的文字得到，所以新部件不用登记；图标按钮要有 `aria-label` 或提示。「插件中心」不能隐藏。`--safe` 和网页的 `?safe` 不加载插件的改动。
- **运行程序** `lx-runtime/src/program.rs`：用户同意的是「这些程序 + 这份脚本」的 SHA-256（`lx_contract::seal`，记在 `active-plugins.json`）。内核用它决定要不要问，真正运行前再核对一次。`AllowProgram` 只接受本机的请求，MCP 没有这个工具。
- **插件市场** `lx-contract/src/market.rs`（格式）、`lx-kernel/src/market.rs`（所有检查和安装）、`lx-runtime/src/market.rs`（下载和 zip）、网页 `market.js`、Windows `win32_app/market.rs`。先下载到内存，`waiting` 里写明内容，`confirm` 才写文件；先放进 `.incoming`，全部成功才换上，旧文件留在 `.removed`。脚本插件不能用这个命令。每个包装了哪些文件记在 `active-plugins.json` 的 `packages`。市场是单独的仓库，里面的 `tools/market.py` 做检查和列表。测试是 `verify_market.mjs`。
- 「本地导入」在插件中心每个分类的标题栏：网页 `market.js` 的 `pluginFile(分类)`，窗口 `market.rs` 的 `Do::File(分类)`，走和市场「导入」相同的确认。自己建的分类里导入后再用 `category` 的 `put` 放进去。停用插件市场也能用。`verify_import.mjs` 用真浏览器检查。
- **下载线路** `lx-contract/src/lines.rs`：内置镜像、用户的线路（设置项 `lines`、`lines_off`、`lines_first`），`Lines::to(网址, 上次连上的)` 给出要试的地址。市场、软件更新、MPV 安装共用。大文件用 `lx-runtime/src/mirror.rs` 下载：断点续传，断开、给错文件时换下一个地址，最后核对校验值。先用最早回答的那条；5 秒后预计还要 20 秒以上，就由最多 3 个线程各取其他线路的 2 MB 来比（开头 512 KB 不算，远的服务器刚连上时都慢）（`Race`），快 1.5 倍以上就换过去；没找到就隔 20 秒、1 分钟、3 分钟再比。连不上的线路不会让下载停下来等。jsDelivr 类线路只能给仓库里的文件，不能给 Release 附件。会变的小文件（市场的 `index.json`、`update.json`）用 `newest_of` 同时问所有线路，第一条答完再等 1.5 秒，取最新的一份：列表看 `made`（`market.py` 写的时间，没有就比插件版本），更新清单看 `release`。除了各条线路，还问 GitHub 的接口（`GITHUB_API`）：raw 留 5 分钟，接口只留 1 分钟，但每小时限 60 次，所以只是多一条路。插件包这类不变的文件仍用 `first_of`，一条不行再问下一条。
- **定时停止**：快照的 `playback.sleep_timer_rem_sec` 没有值是没开，大于 0 是还剩几秒，等于 0 是时间到了、播完这首就停（`last_one`）。`SetSleepTimer` 给 0 分钟时，倒计时和「播完这首就停」一起取消。各界面只看这个值，不自己另记。网页的下拉框里，选中的必须是带 `hidden` 的那一项：再选一次已选中的项不会通知页面。
- **软件更新** `lx-contract/src/update.rs`（`RELEASE` 是发布序号，每次发布必须加一）、`lx-runtime/src/update.rs`（验签、解包、试运行、替换、重启）、`lx-plugins-official/src/runtime/update.rs`（何时检查和下载）。清单 `update.json` 在市场仓库的根目录，用 `tools/update-index.mjs` 生成：RSA 签名，私钥不在仓库里，丢了旧版本就再也不能自动更新，泄露了别人就能给所有人推送程序。Windows 的包是 zip（`lx-harness.exe` 在最外层或一个文件夹里），Mac 的包是装着 `.app` 的 tar.gz，安卓是 apk。新程序放在程序旁边的 `.lx-update`，先用 `--help` 启动一次，再改名替换；旧文件留作 `.old`，新版本运行 40 秒后删除。不能换掉自己的平台（`kind` 为空：iOS、Docker、Linux、Mac 服务版）由 `by_hand()` 给出手动更新的步骤，放在快照的 `update.how`，提醒卡片、设置页和 MCP 都用它；发布方式变了要一起改。测试：`verify_update.mjs`（环境变量 `LX_UPDATE_KEY`、`LX_UPDATE_LIST`、`LX_UPDATE_SOON` 只为测试）。
- **安卓装不上更新**：`Installed.java` 把原因用 `update` 的 `refused` 送回来，`UpdateDto.note` 有字时卡片和设置里多出「保存安装包」（`save-update`）和「用系统安装器打开」（`open-update`，由 `Package.java` 把安装包给系统安装器读；从相册选的图片也先由它存进缓存再交给页面，安卓 14 上 WebView 直接读系统相册给的文件，约 20 次有 1 次报 `NotReadableError`，重读也不行，原因没查明；存一份再读，约 60 次都成功）。4 秒内没有别的界面盖上来，就当作安装窗口被拦下了。安卓 13 及以下的 MIUI 会自己退回安装会话（`STATUS_FAILURE_ABORTED`，F-Droid 也遇到过：fdroidclient !1778），所以小米手机和退回过一次的手机，「安装」「重试」直接打开系统安装器（`Installed.bySystem`）；打不开再用会话。
- **播放引擎** `lx-runtime/src/foreign.rs` 和 `player.rs` 的 `Player::Own`：每首歌有一个 `turn`，旧歌迟到的消息不算数。
- **外部调用**：`/api/interfaces`、`/api/call`、MCP 的 `lx_call`，插件提供的 `mcp` 接口会成为单独的工具。调用时不能锁着内核，插件可能要用它。

### 录音和转换

录音在 `lx-runtime/src/record.rs`，只录播放器用各系统的按进程采集。录的是原始声音，这是用户定的：不加降噪、限幅、混响或任何处理，也不做成选项。两者都录时按不会溢出的比例写进文件，停止后由 `raise` 把整段乘同一个数，还原到原来的音量。转换在 `convert/`，macOS 用系统编码器（`apple.rs`，函数在运行时查找），其他格式交给 MPV。属性代码写错时系统只返回 -66561。

麦克风只有一个选择，在 `RecordSettingsDto.mic`，录音、音高（网页的 `sing.js`）和识曲都用它。麦克风列表只在界面要显示时才去取：在 macOS 上一启动就列会弹出权限询问，`verify_microphone.mjs` 守着这一点。

### 手机和车机

- **旧网页组件**：Chrome 58–104 的浏览器和 WebView（按 User-Agent 判断）拿到的是 `crates/lx-shell-web/src/old.html.gz`，由 `crates/lx-shell-web/old/make.mjs` 从现在的网页自动转换：postcss 改样式（`gap`、`:has`、`inset`、`color-mix`、`min()` 等），esbuild 把脚本降到 `chrome58`，`old.js` 补上缺少的接口。**改过 `ui.html` 或任何网页脚本以后要重新运行它**，忘了时单元测试 `old_browsers_have_a_page_of_their_own` 会失败。用真正的 Chromium 61 对比过车机、手机和桌面三种版式。
- **iOS 15.0～16.3**：Safari 16.4 以前的浏览器（`is_mid`，按 `iPhone OS x_y` 或 `Version/x.y` 判断）拿到 `src/mid.html.gz`，也由 `make.mjs` 一起生成。它保留安全边距、毛玻璃和 `gap`，只换掉 `color-mix`、`:has`、`@container`、`dvh` 和不带前缀的 `mask-image`；`old/mid.js` 补 15.4 以前没有的 `<dialog>`。`old.js` 里 `/*CAR*/…/*END*/` 之间的内容只给车机用。iPad 的 User-Agent 自称 Mac，也不写版本，所以 `Page.swift` 自己加上 `Version/<系统版本>`。
- **iOS 的最低系统版本写在 `project.pbxproj` 的 `IPHONEOS_DEPLOYMENT_TARGET`（15.0，Xcode 27 能接受的最低值）**。只改安装包里的 `MinimumOSVersion` 没有用：编译器会按这个版本挑系统函数，按 16.0 编译就会用上 `objc_retain_x19` 这类 iOS 16 才有的函数，旧系统一启动就闪退。
- **旧网页组件的登录凭证**：72 版以前 `fetch` 默认不带 cookie，应用里和设了访问令牌的网页会全部得到 401；`old/old.js` 替它补上 `credentials: 'same-origin'`。80 版左右以前，因为页面声明了 `no-referrer`，发命令时的 `Origin` 是 `null`，会被当成别的网站拒绝（403）；同一处给发往自己的请求加上 `referrerPolicy: 'origin'`。在旧浏览器里测试时要设 `LX_WEB_TOKEN`，中间也不能有改写 `Origin` 的代理，否则测不出来。
- **滑动要省**（2026-12-29 实测后定下）：会滑动的内容里不用 `backdrop-filter` 和 `filter`，每一帧都要重算；安卓和车机（`html.light`，见 `phone.js`）整个界面都不用毛玻璃。Chrome 61 这类旧内核会给滚动区里每个带定位的元素单独一个图层（排行榜曾有 1428 个），所以卡片网格和歌曲行放在 `position: relative; z-index: 0` 的组里（`.rows`、`.chart-grid`、`.p-tiles`、`.shelf`、`.own-songs`），新加的网格也要这样；不能加在 `.stage` 上，否则全屏视频和插件编辑器会被压在底栏下面。滑动中每秒的刷新走 `load(true)`，不重画页面。小封面用 `coverStyle(…, true)` 取小图。
- **长列表**：`ui.html` 的 `trackRowsHtml` 超过 `LONG`（120）行时只放一个 `.rows-long`，`fillRows` 按滚动位置画出看得见的行和前后各 `AROUND` 行，其余用内边距撑开；滑动时 `putRows` 只增减两头的行，留下的行不能重建。每一行必须一样高。`.rows-long` 要保留 `overflow-anchor: none`，否则 61 版的 WebView 一滚动就跳回顶部。每秒的刷新只能改真正变了的地方，用 `setHtml`、`setText`、`setClass`；`verify_long.mjs` 会检查静止 3 秒内页面一处都不变。
- **市场不限制内容**（用户 2026-12-25 决定）：包里在文件夹中的任何文件都会安装，音源也是普通插件（`package_of` 打包时去掉 `import_source.url`）。不要加回类型、域名或功能的限制，要拦的只有技术问题：覆盖别人的文件、改内置插件、名字在 Windows 上会变成另一个文件（结尾的点和空格、`~1` 短名）。自带程序的内容算进授权的封签，换了程序要重新同意。
- 单独部署的同步服务（lx-music-sync-server）协议和原版相同，只是连接码换成用户自己设的密码，长度不限，所以输入框不能限制位数。实测脚本：`.scratch/work/sync_server.mjs <exe>`（服务端在本机的 `syncserver/srv`）。
- 手机键盘弹出时，底部的播放栏和标签栏会让开（`phone.js` 的 `typing`，`ui.html` 的 `.typing`）。安卓应用用 `phoneEdges` 的第五个数告诉网页键盘多高；手机浏览器没有这个数，只能看页面是不是变矮了；iPhone 的键盘盖在页面上，不需要这样做。不能在输入框失去焦点时马上放回两条栏，否则手指按着的按钮会跑掉。检查：`verify_phone.mjs`，以及 `.scratch/work/keys.mjs <exe>`（浏览器那条路）。
- **同步的失败次数**只算输错连接码的，用户按「换一个」才清零（自动换码不清，否则可以慢慢猜）。跨网络来的设备地址都是 127.0.0.1，所以不能按地址拦已配对的设备。
- **旧浏览器缺的接口**：加了新的浏览器接口以后，要确认 `old/old.js` 有没有补上。2026-12 漏过 `Blob.text()`，结果旧车机导入不了音源。
- **真实点按**：`verify_taps.mjs` 在安卓模拟器里用手指点按打开每个页面、设置分类、下拉框、播放列表和歌词，分平板、车机、车机大字三种界面。导入后先点本地歌曲，进入「发现」后用分段按钮切换排行榜和歌单广场，工具按布局从菜单或抽屉打开。发安卓包前在安卓 8.1（自带 WebView 61）和新系统上各跑一遍。
- 应用只有一层薄壳：`lx_mobile::start` 启动播放器和只在本机可见的网页（随机端口和口令），应用用 WebView 打开它。`state` 等到有变化才返回，应用据此更新锁屏卡片、悬浮歌词和常亮；`act`、`play`、`browse` 处理按键、语音和汽车屏幕上的列表。安卓经 JNI（`android.rs` ↔ `Core.java`），iOS 经 C（`ios.rs` ↔ `Core.h`）。
- 网页那一侧在 `phone.js`。网页要应用做事：`POST /api/window?do=need-files|need-all-files|need-microphone|need-overlay|quit`。应用对网页说话：`phoneSays(事, 是否允许)`、`phoneBack()`、`phoneEdges(上, 右, 下, 左)`。
- 应用在 User-Agent 后面加 `LXMusicApp/版本`，车机再加 `LXMusicCar`。`html` 上的 `on-phone`、`car`、`drive` 三个 class 决定样子：`car` 是横屏的车机布局，`drive` 是车机里的正在播放页。
- 只有电脑才有的设置用 `hasDesk()` 隐藏，手机也有悬浮歌词的用 `hasOverlay()`。加设置时想一下手机上有没有意义。
- iOS 更新应用后数据目录的路径会变，`store.rs` 的 `relocate` 启动时把歌单里的旧路径换成新的。
- 安卓 8 的 `copyPixelsFromBuffer` 只能收从数组开头开始的缓冲区；`slice()` 过的会让系统释放错误的地址，应用随机退出。
- 安卓 14 起，窗口不在前面时录音要有 `microphone` 类型的前台服务，`PlayerService` 在 `state.mic` 为真时加上。
- CarPlay 的歌单界面写在 `ios/LXMusic/Car.swift`，默认不启用：需要付费开发者账号向苹果申请 `com.apple.developer.carplay-audio`，批准后把工程的 `CODE_SIGN_ENTITLEMENTS` 设为 `CarPlay.entitlements`。没有它时「正在播放」和方向盘按键照样能用。

### 加一个功能

1. `lx-contract` 加 DTO 和 `XxxAction`（`#[serde(tag = "op", rename_all = "kebab-case")]`），在 `KernelCommand` 加 `Xxx { action }`，在 `KernelSnapshot` 和 `RuntimeProjection` 加状态，内核 `snapshot()` 里复制。
2. 在 `runtime/xxx.rs` 实现。先检查 `gate.is_plugin_enabled(ID)`，停用时释放资源。
3. `lx-plugins-official/src/lib.rs` 加清单，`lx-kernel/src/preset.rs` 加到默认启用的列表。
4. 接入 Windows 页面、网页和 MCP。
5. 写 `verify_xxx.mjs`，覆盖启用、停用、重启和出错。

### 约定

- 快照里的大列表用 `Shared<T>`，并登记到 `memo.rs` 的 `lists!` 和网页 `lean.rs` 的 `each!`，否则每次轮询都会复制整个列表。
- 快照里的 `page_id` 是网页文件的指纹。换了新版程序后，打开着的网页发现它变了就自动刷新。
- `PLUGINS.zh-CN.md` 编进程序，启动时写到插件目录。`verify_desk.mjs` 会把里面的每个例子装上试一遍，改格式时要同步改它。
- `ui.html` 和 `*.js` 用 `include_str!` 编进程序，改完要重新编译。
- `win32_app` 里有名为 `Ok` 的常量遮住标准库的，写 `Result::Ok(..)`。改变焦点的调用要放在 `STATE` 借用之外。
- 界面样式：控件不画边框，靠很浅的底色区分。网页用变量 `--fill`（文字颜色的 8 %）、`--fill-more`、`--card`、`--glass`、`--round`；Windows 用 `kit.rs` 的 `tint`、`card`、`button`、`chip`、`select`、`segments`。选中用 `accent_soft` 底加主题色文字，只有页面里最主要的一个按钮用实心主题色。Windows 的图标在 `win32_app.rs` 的 `svg_of`，和网页同一套形状；只有图标的按钮要用 `Pane::hint` 登记作用。
- Windows 的滚动条由 `Pane::scroll` 统一画，也是一种滑块（`Slide::Bar`）。同一个 `scroll_y` 借给播放列表或调性面板时，要先把 `st.scrolls` 设成对应的 `Scrolled`，画完改回 `Page`，不然拖的是后面的页面。
- Mac 换窗口标题时，AppKit 会把红黄绿按钮放回原位，`mac/frame.rs` 的 `keep_lights` 每次都放回来。
- 窗口没有标题栏。Windows 在 `frame.rs`：`WM_NCCALCSIZE` 去掉顶部、留下另外三边，三个按钮自己画在最上面那一条的右端（播放栏、快捷栏或页面顶部），空白处和按住拖动都能移动窗口；对话框和启动选择窗口也用它。Mac 在 `mac/frame.rs`：网页铺满窗口，系统的三个按钮移到侧边栏顶部，网页（`.framed`）给它们留位置，按到空白处时用 `lxWindow` 消息让窗口跟着鼠标走，全屏时加 `.whole`。
- 界面文字直接写中文，显示时查 `assets/lang/*.tsv`（`中文<Tab>译文`，变化的部分写 `{}`，顺序不同时写 `{0}`、`{1}`）。加了新文字就在两张表里各加一行，`lx-contract` 的测试会检查空格数。歌名、歌词、评论用 `draw_plain`／`Pane::plain`，网页用 `data-raw`，它们不翻译。
- 密码、令牌、cookie 用 `secret.rs` 加密保存，快照里只有“是否已填写”。不要写进导出文件、日志和错误信息。
- 不能由网页或 MCP 决定启动哪个程序（`OptionsAction::from_afar`）。

## 编译和测试

Windows 版用 `stable-x86_64-pc-windows-gnullvm` 与 LLVM-MinGW 编译，需要把 LLVM-MinGW 的 `libunwind.a` 放到 `target\unwind`：

```bash
export PATH="/path/to/llvm-mingw-ucrt-x86_64/bin:$HOME/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnullvm CARGO_BUILD_JOBS=2
export CARGO_BUILD_RUSTFLAGS="-Lnative=$(cygpath -m "$PWD")/target/unwind -Clink-arg=-Wl,--exclude-all-symbols"
cargo build --offline --locked --release -p lx-harness
cargo test --offline --workspace
for f in verify_*.mjs; do node "$f"; done
```

- 完整编译约 4 分钟，测试约 1 分钟。快速迭代用调试版，再把 `LX_TEST_EXE` 指向它。`verify_sound.mjs` 要用正式版测，调试版的音效太慢，跟不上播放。
- 性能看 `cargo test -p lx-plugins-official snapshot_cost -- --ignored --nocapture`。
- MPV 放在 `target\release\bin\mpv.exe`，VST3 宿主 `lx-vst3-host.exe` 也在那里。
- 命令行 `--screenshot 文件 --view 页面` 直接截图，`--run '{"cmd":…}'` 启动时执行命令。

### Linux

在 Windows 上用 `cargo-zigbuild` 交叉编译过 `x86_64-unknown-linux-gnu.2.36`，需要 zig、对应的 Rust 标准库（`--sysroot`）和 `libasound` 的开发文件。做出来的程序（早于汽水音乐、歌单合并和拖动布局）在 QEMU 的 Debian 12 里实际运行过：24.3 MB，较早一版测得内存约 21 MB、空闲 CPU 约 0.15%。2026-12-22 的最终版本在里面试过界面语言、脚本插件、歌曲索引、播放和酷我搜索。

### Docker
 2026-12-30 又这样测过一次（`.scratch/vm/vm7.sh`，页面用 `.scratch/work/bili/lin.mjs`）：字重、插件视频、哔哩哔哩都正常，内存 18 MB，空闲 CPU 0.3%。
2026-12-22 在 QEMU 的 Debian 12 里装 Docker 实际构建并运行过，镜像压缩后约 42 MB。测过网页、搜索、MCP、保存、重启恢复和健康检查，空闲 CPU 约 0.25%。没有在真正的 NAS 上运行过，也没有做 ARM 镜像。

2026-12-24 的版本又测过一次：程序用 `cargo-zigbuild` 在 Windows 上交叉编译（只用 Docker 实际会拿到的文件），放进 `Dockerfile` 的第二阶段，用 `docker-compose` 启动。网页、手机、车机界面，浏览器播放，六个平台搜索，MCP，健康检查，重建容器后歌单还在，都正常；镜像压缩后 43 MB，空闲内存 6–15 MB。第一阶段（在镜像里编译）这次没有运行。

2026-12-25 的版本（预览版 5 的代码）用同样的办法又测过：手机、网页、车机界面没有报错也没有超出屏幕，导入挂载文件夹里的歌、浏览器播放、下一首、音量、全网搜索、插件市场、MCP、重建容器后歌单还在，都正常；内存约 18 MB。

在 Mac 上跑检查脚本时不要改 `HOME`：脚本开的临时 Chrome 会找不到钥匙串，弹出系统窗口问用户。脚本里的 Chrome 都带 `--use-mock-keychain`。

- `.dockerignore` 排除了 `*.md`，但 `PLUGINS.zh-CN.md` 是编译进程序的，必须保留 `!PLUGINS.zh-CN.md`。
- 依赖 `ogg_pager` 要求 Rust 1.89 以上，镜像用 1.99。
- Docker 会用 root 建 `./data`。`docker-entrypoint.sh` 先把它交给 uid 1000，再以这个文件夹的主人身份运行程序；不要改回 `USER lx`，否则什么都保存不了，也没有提示。
- 软件模拟下完整编译约 50 分钟。源码目录里多一个文件，编译缓存就会失效。

### 安卓

- 需要 NDK（用过 r30）、build-tools 36、`platforms/android-36` 和 JDK 21，不用 Gradle，也没有第三方 Java 库。最低安卓 8（API 26）。
- 库要分两次编译，每次一种处理器，因为 `cdylib` 只在命令行指定：`cargo rustc --release -p lx-mobile --crate-type cdylib --target aarch64-linux-android`，再换成 `armv7-linux-androideabi`。`CARGO_TARGET_…_LINKER`、`CC_…`、`AR_…` 指向 NDK 里 API 26 的 clang。
- 把两个 `liblxmobile.so` 放进 `库文件夹/arm64-v8a` 和 `库文件夹/armeabi-v7a`，再运行 `node apps/lx-mobile/android/build.mjs --libs 库文件夹`，环境变量 `ANDROID_HOME`、`JAVA_HOME` 指向工具。`LX_BUILD` 是安装时比较新旧的编号，每次发布要加大。
- 安装包约 64 MB：64 位和 32 位各一份库，都不压缩，系统直接从包里运行。压缩后约 28 MB，但安装时要解压；用户 2026-12-29 决定保持现状，不压缩、不拆包。
- 签名用 `LX_KEYSTORE` 和 `LX_KEYSTORE_PASS`（写着密码的文件）。换了签名就不能覆盖安装，签名文件要备份，不要放进仓库。没有设置时用临时的测试签名。

- `verify_android.mjs` 在模拟器里自动检查权限、播放、锁屏卡片、按键、来电、息屏、录音、悬浮歌词和重新打开。它要 `--debug` 打的包（库照样可以是正式版），会先清空这个应用的数据，只对模拟器或测试机使用。
- 播放时每隔 0.2 秒会确认一次输出开着。AAudio 对已经开着的输出再次启动会报错，所以 `rest_outputs` 先看状态；改错了声音会每秒断一次。
- 系统不让应用录自己的声音，所以在安卓、iOS 和 Linux 上由 `tee.rs` 把送往设备的声音直接交给录音。

### iOS

- Xcode 工程的 `rust.sh` 会自己安装目标平台并编译 `lx-mobile`。已经有编好的 `liblxmobile.a` 时用 `LX_IOS_LIBS` 指向它。
- 只在模拟器里试时不需要账号：`xcodebuild -project LXMusic.xcodeproj -target LXMusic -configuration Release -sdk iphonesimulator CODE_SIGNING_ALLOWED=NO build`。
- `verify_ios.mjs` 在模拟器里自动检查启动、播放、录音、后台播放和更新后找回歌曲，用 `LX_APP` 和 `LX_DEVICE` 指定应用和模拟器。

### macOS

2026-12-22 用同样的办法编出了 `aarch64-apple-darwin` 和 `x86_64-apple-darwin`（最低 macOS 11）。Intel 版之后没有再编过。

- zig 只带 `libSystem`，没有苹果的 SDK，所以要自己做一个只供链接的目录，用 `SDKROOT` 指向它：`usr/lib/libSystem.tbd` 从 `ziglang/lib/libc/darwin` 复制，再给 `libobjc`、`AudioToolbox`、`CoreAudio`、`CoreFoundation`、`Foundation` 各写一个 `.tbd`。
- `.tbd` 里列出链接时报缺少的符号：`AudioObject*` 属于 CoreAudio，其余 `Audio*` 属于 AudioToolbox，`CF*` 属于 CoreFoundation。现在一共 17 个，升级 `cpal` 后可能变化。`mac.rs` 另外需要 `libobjc` 的 `objc_*`、`class_add*`、`sel_registerName`；AppKit 和 WebKit 在运行时用 `dlopen` 载入，不用链接。
- 另外设置 `MACOSX_DEPLOYMENT_TARGET=11.0`，`--sysroot` 指向解开的 `rust-std-*-apple-darwin`，其余与 Linux 相同。
- `vendor/cpal` 是 cpal 0.16.0 加两处修复和一处增加。升级 rodio 到 0.22 以上后，两处修复可以删掉，`plain_input` 要另外搬过去（Windows 录音时让麦克风绕开系统的通话降噪，打不开就照旧）。两处修复：一、不改的话，优化过的程序在 macOS 上列出声音设备时会崩溃，调试版没有这个问题。二、不改的话，列出设备时会给每个设备建一个 audio unit，设备同时能录音（多数声卡、虚拟声卡）时 macOS 就询问麦克风，程序一启动就卡住，直到有人回答。
- 播放时的那一次询问避不开：macOS 27.4 上，只要输出设备带录音输入，AUHAL、AudioQueue、直接用 IOProc，甚至系统自带的 `afplay`，都会让 `coreaudiod` 询问麦克风（2026-12-23 用探针逐步测过，关掉输入端也一样，换 `coreaudio-rs` 0.14 先设好再初始化也一样）。按系统的规则，不允许只影响录音，播放照常（没有实测过拒绝）。`verify_microphone.mjs` 在 Mac 上从系统日志里数询问次数，启动和列设备时必须是 0。从终端或其他程序启动时，询问算在那个程序头上，看不到弹框不等于没有询问。
- 2026-12-22 在 Apple Silicon（macOS 27.4）上测过：启动约 0.3 秒，内存约 31 MB，CoreAudio 播放正常，24 个 `verify_*.mjs` 通过；Intel 版在 Rosetta 下测了 6 个。没有测 `verify_folia`（要 Folia 仓库）、`verify_sync`（要原版源码）、MPV、VST3 和视频。
- 录音（听歌识曲）在 `lx-runtime/src/recognize/tap.rs`。macOS 按“是谁启动了这个程序”来问权限，从终端或别的工具启动时常常问不出来，所以录音放在子进程里（`lx-harness --listen system|microphone`），用 `responsibility_spawnattrs_setdisclaim` 让它以自己的名义申请。电脑声音用 Core Audio 的 process tap，要 macOS 14.2；新函数都用 `dlsym` 查找，旧系统照样能启动。说明文字在 `apps/lx-harness/Info.plist`，应用包和程序里的 `__info_plist` 段用同一份。
- 2026-12-23 在 macOS 27.4 上测过：弹窗以 LX Music 的名义出现，允许后不用重来，接着录完 12 秒并识别。普通的临时签名按内容认程序，每次更新后 macOS 都会再问一次；所以安装时要给它固定的身份：`codesign --force -s - -r='designated => identifier "lx.music.native"' "LX Music.app"`。
- 系统集成在 `apps/lx-harness/src/mac/system.rs`：控制中心卡片和媒体键（MediaPlayer，运行时载入）、菜单栏图标和菜单栏歌词、程序坞进度、全局快捷键（Carbon `RegisterEventHotKey`，不需要辅助功能权限）、`lxmusic://`。防休眠在 `lx-runtime/src/awake.rs`，用系统自带的 `caffeinate -i -w <pid>`。网页要窗口做事时 `POST /api/window?do=<动作>`，动作名和快捷键一样。
- `verify_mac_system.mjs` 只在 Mac 上跑，检查上面这些、启动时全屏和 VST3。2026-12-23 在 macOS 27.4 上通过，VST3 找到真实插件 11 个并让声音经过其中一个。真实的键盘媒体键、耳机按键和插件自己的界面没有测，要人来点。
- VST3 宿主是单独的程序 `../vst3-host`，用同样的办法编：`cargo zigbuild --manifest-path ../vst3-host/Cargo.toml --target aarch64-apple-darwin --release`，另外要 AppKit、QuartzCore 等的 `.tbd`。它要和播放器放在一起：`LX Music.app/Contents/MacOS/lx-vst3-host`，命令行包里是 `bin/lx-vst3-host`。签名时先签它，再签整个应用。少了它，音效页的 VST3 就用不了。
- Apple Silicon 只运行有签名的程序。zig 会自动做临时签名，编完后核对过每一页的哈希。没有苹果开发者签名，下载来的文件第一次打开会被系统拦下。

### 在 GitHub 上打包

- `.github/workflows/native.yml`：推送 `native-preview-<序号>` 分支就编译 Windows、macOS、iOS、安卓和 Docker，跑单元测试，全部成功后放进草稿发布 `v0.1.0-native.<序号>`。公开要人来点。
- 动手前改两处：`crates/lx-contract/src/update.rs` 的 `RELEASE`（要和分支的序号一样，否则单元测试那一步会停），`packaging/number.txt`（就是 `LX_BUILD`，每次加一）。
- 安装包由 `packaging/pack.py` 装好，里面的说明和许可证也在 `packaging`。依赖变了要重新生成 `THIRD-PARTY-LICENSES.txt`。
- 安卓包先用临时钥匙打好，再由单独的「Android signature」任务换成正式钥匙，并核对证书和以前的版本一样。两个原生库链接时加 `--pack-dyn-relocs=android`，重定位表压缩存放，省 1 MB 多（安卓 6 起支持）；安装包上限见 GOALS.md。正式钥匙在环境 `native-release` 的 Secrets 里，只有 `native-preview-*` 分支能用，编译的任务拿不到。`update.json` 的签名在本地做。
- 编译器和 SDK 都固定了版本：Rust、llvm-mingw、NDK、Xcode。Mac 程序用 26.4 的 SDK，换新的会改变窗口在系统里的样子，要先试。

## 容易踩的坑

- macOS：后台程序调用 `activateIgnoringOtherApps:` 会被拒绝，还会把窗口压回浏览器后面，后面再做什么都没用。网页点「打开应用」时只用 `SetFrontProcessWithOptions`。测试时程序要独立启动；从最前面的程序里启动的子进程有特权，结果不算数。
- 程序的启动、退出原因和内部错误记在曲库旁边的 `lx-harness.log`（`apps/lx-harness/src/journal.rs`），不写歌曲信息。用 `nohup` 启动时终端关闭不会让程序退出。
- 菜单都是自己画的，不用系统和浏览器自带的：网页在 `menu.js`（`menu`、`dropdown`、`ask`、`sure`、`showText`，不要再用 `prompt`、`confirm`、`alert`），Windows 在 `win32_app/popup.rs`（通过 `tray::menu`、`tray::choose` 使用）。图标共用 `lx-contract/assets/menu-icons.tsv`，按菜单文字的开头匹配，靠前的行优先；有图标的不到一半时整个菜单不显示图标。
- 应用和网页互相打开：网页问 `GET /api/window` 有没有窗口，`POST` 打开它，只接受本机的请求。窗口那边用 `lx_shell_web::window_does` 登记（Windows 是 `instance::bring`；macOS 应用用 `SetFrontProcessWithOptions` 到前台，`open` 和 `activate` 会被系统挡在浏览器后面；命令行版用 `mac::bring` 启动应用）。应用里的网页靠 UA 里的 `LXMusicApp` 认出自己。由 `verify_window.mjs` 检查。
- 插件只能是清单加脚本（QuickJS），规范写在 `PLUGINS.zh-CN.md` 开头，改了接口、限制或内容块要同时改那里。脚本用了别处才有的名称时的提示在 `scripts.rs` 的 `advised`；市场仓库 `tools/market.py` 的 `advice` 查包里有没有整套程序，只提醒，不拦。新模板加在 `crates/lx-kernel/src/starters`、`starters.tsv`、`user_plugins.rs` 和 `lx-mcp` 的 `starter` 里。
- AI 开发插件用 `lx-mcp/src/develop.rs` 的 `lx_plugin_dev`（说明、检查、看页面、按、放），新建、修改、打包是原来的工具；整条流程由 `verify_develop.mjs` 检查。没有源码的人用的是「开发插件」页（`pages.js` 的 `guideTools`、Windows 的 `hub.rs` 的 `guide`）；检查在 `lx-kernel/src/weigh.rs`（`check_plugin` 给作者，`arrived` 给安装的人），只提醒，不拦。「复制给 AI 的话」取自说明里「### 让 AI 来写」的 ```` ```text ```` 段（`lx_contract::ai_request`），改那里就行。`lx_plugin_dev guide` 第一次只给前三节，在开头加新的一节时要看「怎样才算适配」还在不在里面。打包哪些文件由 `kernel/src/market.rs` 的 `files_of` 决定，包括和插件同名的文件夹。加了工具要改 `verify_engine.mjs` 里的数目和 README。
- 网页每秒可能重画一次。页面里自己会滚动的区域要加进 `ui.html` 的 `INNER`，否则一重画就回到开头。
- 重绘比查询贵得多。`canvas.rs` 比较 `Look` 决定要不要重画，新页面里会变化的内容要加进去。
- 滚动位置按页面和歌单记住（`UiState::places`），键变了才会恢复；同一个键里换内容要自己把 `scroll_y` 归零。
- 互斥分组必须始终有一个启用的插件。`Kernel::fill_groups` 负责在文件被删或写坏时补上默认项，文件恢复后再切回来。
- VST3 插件的模糊搜索有两份实现：`lx-contract/src/fuzzy.rs`（窗口）和 `lx-shell-web/src/fuzzy.js`（网页）。两边共用 `assets/effect-kinds.tsv`（中文类型）和 `assets/fuzzy-cases.tsv`（测试用例），改一边要改另一边，由单元测试和 `verify_effect_search.mjs` 检查。窗口里的搜索框是自己画的，字从 `WM_CHAR` 来（`win32_app/effects.rs`）。
- 歌词的每次读取有编号（`runtime.rs` 的 `lyrics_turn`），旧的结果晚到时丢掉。不这样的话，刚开始播放就换歌词，会被先前的自动查找盖回去。
- 音源的更新在 `lx-plugins-official/src/runtime/renewal.rs`：什么时候查、怎样算新版本、什么时候不自动换；换上由 `lx-kernel` 的 `renew_source` 做，保留 id、顺序和开关。服务器说脚本太旧的话由 `lx_source/mod.rs` 的 `too_old` 认，遇到新的说法加在那里的测试里。清单的 `import_source.sha256` 是下载时的内容，和现在的文件不同就是用户改过。由 `verify_source_update.mjs` 检查。
- 音源查找的顺序在 `attempts.rs`：换音源、降音质、换平台，由用户排序。`Place.spare` 是同一文件的备用地址。
- 逐行歌词里同一时间出现两三次，第二行是译文，第三行是罗马音（`synced.rs`）。
- QQ 音乐会间歇限流（2001），程序退而显示联想结果。
- 哔哩哔哩的文件服务器（2026-12-30 实测）：`*.bilivideo.com` 没有 `Range` 就回 567；`*.akamaized.net` 对 `bytes=0-` 和整个文件回 403，只给写明结尾的一段。所以都经 `video.rs` 的 `Remote` 分段取（8 MB 一段），MPV 只会要「从某处到最后」，给它之前先用 `answering` 找一个肯答的地址。
- 哔哩哔哩以前拒绝过开发时所用的网络，没有绕过。在另一台 Mac 上实测过：能搜索、出声，画面在系统的网页组件（WKWebView）里能播放。不显示的 WKWebView 不加载视频，测试时窗口要真的在屏幕上。
- 汽水音乐（`soda.rs`，代号 `qs`）播放只用它公开分享页的接口，不做签名、不解密。登录（`account/qs.rs`）用它网站的扫码登录，只带 Cookie 读自己的歌单；要求额外安全验证（2046）时如实报错，不绕过。真实账号登录后的数据格式还没有验证过。会员歌曲那里只有 30～60 秒试听，程序按时长认出来并报错，让“换平台”接手，不要当成完整歌曲播放。歌单广场（`catalog/plaza.rs`）和歌单搜索也只用公开接口。搜索只有一页，接口的翻页参数不起作用；搜索结果里翻唱很多。它的编号超过 2^53，网页里会失真，所以榜单在这里用 1～4 编号，歌单和歌曲编号一律当文字传。
- 原版的歌单由 `original::lists_once` 在后台合并一次，偏好 `original_lists` 记下合并过的文件夹，因此在这里删掉的歌不会回来。`SongSource::List` 只为读取旧版本存下的记录而保留。

## 与原版的差别

有意不做：

- 每次发布：先把 `RELEASE` 加一，上传安装包，确认下载地址可用以后，再生成 `update.json` 提交到市场仓库。顺序反了，用户会下载失败。发布时用 `v版本-native.序号` 这样的标签，标成预发布，不要标成 Latest：原版的更新器会跳过带自定义标记的预发布版，写成别的样子会让旧版用户误更新。
- 咪咕排行榜的网页链接：原版的这个链接也已失效。
- 播放栏进度条样式、窗口大小档位、平台别名：由布局插件和自由调整窗口代替。
- 原版的自定义主题不会导入，官方主题会对应到同名主题。
- 默认的 GitCode 仓库已不存在，歌曲索引不预填地址。
- 汽水音乐是新加的平台，原版没有。同步到手机时不发送它的歌。
- 扫码和跨网络同步在 `lx-runtime/src/sync/far.rs`：只是一条加密管道（iroh，QUIC），服务端一头接本机的同步端口，客户端一头是只有本机能连的端口，同步协议本身没有改动，所以与原版兼容。二维码是 `lxmusic://sync/join?` 链接，里面有局域网地址、服务标识、一次性连接码，开了「不同网络也能连接」时还有设备公钥和中转地址。客户端每次先找局域网，找不到才走管道。没打开时不启动 tokio 和 iroh。外来链接只放进 `asked`，用户确认才连接，MCP 不能代答。`verify_join.mjs` 覆盖这些，跨网络部分需要能上网。
- iroh 自己还会生成一个动态库，用 windows-gnullvm 编译时符号超过上限，要加 `-Clink-arg=-Wl,--exclude-all-symbols`；其他平台不需要。
- 设备同步的音源和插件部分（`lx-runtime/src/sync/extras.rs`）只在两台原生版之间进行：握手时双方报告 `extra`，原版不认识就不会收到。每台只取自己缺的，所以两边代码相同；用配对密钥加 AES-256-GCM 加密。`devices/*-source.gz` 和 `*-plugin.gz` 记录双方上次一致时的内容，用来区分「对方新增」和「这里删过」。内核安装时不改当前优先音源，也不换主题。歌单和不喜欢的歌曲关掉后重新握手，不向对方报告这一部分。
- **同步方向与设置**在 `lx-runtime/src/sync/copying.rs`：握手时双方在 `copy` 里报告自己的名字、类型和想要的方向（`take`/`give`/`both`，从自己这边看），服务端的意思优先。有方向时歌单直接用整体覆盖，不再提问，一边为空时仍然合并；音源、插件单向（给出的一方把对方的都记作“见过”，不会倒流）；设置最后取，因为可能用到刚装的主题。设备列表里的两个按钮就是带着方向重新见一次面。设置由插件宿主写出和放回（`runtime/moving.rs` 的 `for_another`/`from_another`，`common()` 去掉只属于本机的项，收的一方也会再去一遍），所以 `lx-runtime` 只搬运文字。`Kernel::poll_settings` 里的 `copying` 标记不能去掉：`snapshot()` 和每条命令都会再走到那里。检查：`verify_ways.mjs`。

还没有做：

- Audirvana 引擎。原版只在 macOS 上有，要装 Audirvana 才能写和测。
- 桌面歌词的频谱、过长时省略、逐字的光点；原版的“自动清空搜索列表”选项。

平台限制：

- 网页版的声音由浏览器播放时，不经过音效处理。
- 网易云的听歌识曲使用它的 WebAssembly 指纹程序，需要 Node.js。

## 还需要真人确认

自动测试覆盖不到下面这些：

- 真实账号扫码登录，自己的歌单与每日推荐
- 哔哩哔哩的播放与视频清晰度
- 与真实手机同步，手机浏览器和锁屏控制
- 真实的 Folia 窗口
- 社区里各种真实音源脚本
- 各音效的听感、MPV 独占输出、拔掉设备时的行为
- 从一份真实的原版数据导入
- 托盘图标、任务栏按钮、歌词岛拖动、多显示器和 125%／150% 缩放
- macOS 上的 MPV、视频和 Folia，VST3 插件自己的界面，键盘和耳机上的播放键
