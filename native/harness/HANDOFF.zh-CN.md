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

- 播放栏、快捷栏和主页由 16 个部件组成，名称和能放的区域在 `lx-contract/src/layout.rs`（`LAYOUT_PARTS`、`LAYOUT_ZONES`）。布局插件的 `slots` 写每个区域里有哪些部件，`free` 写悬浮部件的位置（0～1）。
- `LayoutTokens::settle` 保证每个部件正好出现一次：漏写的回到默认位置，重复和不认识的忽略。所以加新部件时，旧的布局文件不用改。
- 网页的部件是真实元素，由 `desk.js` 移动，不重新生成；Windows 的部件在 `parts.rs` 绘制，拖动在 `arrange.rs`。加部件时两边都要做，再加进 MCP 的说明。
- 松开后发 `layout` 命令，内核写进当前布局插件的文件。

### 启动方式和图标

- 选项 `start_in`：空为询问，`window`、`browser`。Windows 的询问窗口在 `win32_app/start.rs`，带链接、命令、`--view`、`--hidden` 或 `--headless` 启动时不问。正式版是 GUI 子系统，从终端启动时 `console::join` 接回输出。
- `apps/lx-harness/src/mac.rs` 是 macOS 应用：直接调用 Objective-C 运行时（AppKit、WKWebView），没有新依赖。程序在 `*.app/Contents/MacOS/` 里或带 `--app` 时使用；带 `--headless`、`--web`、`--mcp` 时仍是命令行程序。
- 图标由 `node assets/icons/make.mjs` 用 Chrome 画出全部尺寸（`.ico`、`.icns`、网页、托盘）。`apps/lx-harness/build.rs` 自己写 COFF 资源，把图标和版本信息放进 exe，不需要 windres。
- 网页里选文件夹用 `lx-shell-web/src/folders.rs`（`/api/folders`，只列目录名）和 `menu.js` 的 `choosePath`、`pathField`。所有填路径的地方都应该用它。
- 标签名：页面在后台时浏览器会放慢定时器，所以由一个 worker 每 2 秒问 `/api/title`。

### 歌单广场和调性

- 日期：`OnlineSonglistItem.created/updated`（秒，0 为未知）。酷我和咪咕的列表接口不给日期，由 `catalog/plaza.rs` 的 `detail` 逐个补，6 个线程，有缓存。
- 排序在 `runtime/plaza.rs`：平台不支持时先取 `PAGES` 页再排。选择保存为 `平台,排序;顺序,分类,分类名`。
- 播放栏里的调性和爱心：网页 `pages.js` 的 `lcdMore`，Windows `key.rs` 的 `in_bar`。位置不够时先收起调性，手机上两个都在播放页里。调性面板有两种外观：歌词页里的，和播放栏旁弹出的（网页 `showKey`，Windows `key::card`）；弹出时发 `look`，不动 `open`。
- 收藏菜单：网页 `collect`，Windows `picked::collect`。`playback.kept_in` 是正在播放的歌所在的歌单，`lists` 的 `put` 放入或移出，不管屏幕上是哪个列表。平台歌单由 `accounts.rs` 的 `own_songs` 先换成该平台的同一首歌（`catalog::surely_same`）。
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
- 画面：网页 `sing.js`，窗口 `win32_app/sing.rs`，两边数字相同，改一边要改另一边。麦克风音高：网页 `Voice`（WebAudio），窗口 `lx-runtime/src/voice.rs`（cpal，和听歌识曲共用 `capture::open`）。设了 `LX_NULL_AUDIO` 时窗口不开麦克风，用固定的 60 号音代替，测试不会碰到用户的麦克风。
- 逐字 LRC（`<mm:ss.xx>` 或行内 `[mm:ss.xx]`）在 `synced::build` 里由 `lyrics::enhanced` 转换，所有来源的歌词都经过那里。
- `verify_sing.mjs` 用合成的歌检查音高、自己导入的歌词和开关插件。

### 我的曲库

页面 `shelf` 是所有列表的总览，`library` 是单个列表。侧栏和手机底栏的条目 id 仍是 `library`，点击时打开 `shelf`（网页 `goTo`，Windows 在 `win32_app.rs` 里换），这样已保存的布局不用改。网页内容在 `pages.js` 的 `shelfHtml`，Windows 在 `win32_app/lists.rs` 的 `shelf`。`PlaylistSummary.cover` 是列表第一首歌的封面，没有就留空；有 `platform` 且可删除的算收藏的歌单。

### 桌面歌词和歌词岛

- 两个平台共用：`lx-contract/src/overlay.rs`（显示哪几行、有哪些按钮、按钮的图形）和 `lx-contract/src/scene.rs`（流动、阶梯、倾诉里每个字在哪）。它们只算位置，文字宽度由各平台通过 `Measure` 提供。
- Windows 画在 `win32_app/desk.rs`、`island.rs`、`scene.rs`。macOS 在 `apps/lx-harness/src/mac/`：`above.rs`（无边框窗口、定时器、菜单、和播放器通信）、`desk.rs`、`island.rs`、`draw.rs`（Core Graphics 和 Core Text，都用 `dlsym` 查找，不用链接）。没有另开网页，所以不多占一个网页进程。
- macOS 的坐标统一换成从主屏幕左上角往下数。窗口类 `LXOverlay` 覆盖 `constrainFrameRect:toScreen:`，否则普通层级的窗口会被系统推到菜单栏下面。
- 定时器用 `performSelector:afterDelay:`，自己带 autorelease pool；`NSApplication run` 只在处理事件时清理，不加的话后台会一直涨内存。`drawRect:` 可能在状态被借用时进来，这时跳过并要求重画。
- 网页用 `snap.platform` 以 `macOS App` 开头判断有没有这两个窗口（`pages.js` 的 `hasOverlay`）。应用连到另一个播放器进程时，通过 `/api/snapshot` 取状态，没有封面和真实的频谱。
- `verify_overlay.mjs` 只在 Mac 上跑：程序设了 `LX_OVERLAY_SHOTS` 时不开主窗口，往那个目录写 `want` 文件就把两个窗口存成图片，并写出位置、层级等。`LX_KEEP_SHOTS` 指定保留图片的目录。

- 直播方式：什么时候倒数、显示前奏还是间奏由 `overlay.rs` 的 `Cue` 决定；网页 `/live` 是独立的 `live.html`，数据来自 `lx-shell-web/src/live.rs`，歌词只在换歌时发送一次。检查用 `verify_live.mjs`。

### 网页的全屏

- 全屏的是整个页面（`html.full`），不是 `#stage`，这样菜单、提示和播放列表也看得见。底部的 `#fullBar` 与用户自己排的播放栏无关，代码在 `pages.js` 的 `full*`，检查用 `verify_fullscreen.mjs`。
- 无界面的 Chrome 要先 `Page.bringToFront` 和 `Emulation.setFocusEmulationEnabled`，否则全屏报 `not granted`。

### 会动的背景

- Windows 实测（1080p30，窗口 1200×780，发布版）：约单个核心的 22%，内存约 200 MB，主要是显卡驱动；暂停 8 秒后放掉解码器，降到约 90 MB。不用显卡时处理器和内存都更高。

- 主题的 `picture` 按扩展名判断会不会动（`lx-contract` 的 `moving`）。`/api/theme-picture` 支持分段读取，`still=1` 给第一帧。
- 网页放在单独的一层 `#motion`，`restMotion` 决定停不停。
- Windows 在 `win32_app/motion.rs`：解码在单独的线程，视频用 Media Foundation，能用显卡就用显卡。窗口内容只在变化时画，画两次（黑底和白底），相减得到每个点透过多少背景，新的一帧只垫在下面，不重画界面。窗口越大帧率越低，界面线程最多用一个核心的十分之一。
- 检查用 `verify_background.mjs`；真正的解码要在窗口里看。

### 字体

- 名称从字体文件的 `name` 表读（`lx-contract/src/fonts.rs`），系统字体的列表在 `lx-runtime/src/fonts.rs`，三个系统各一种办法。选择和导入在 `lx-kernel/src/fonts.rs`。检查用 `verify_fonts.mjs`。

### 视频

- `lx-runtime/src/video.rs` 的 `Film` 找到地址并转发给网页（`/api/film`），画面跟着播放器的时间走，本身没有声音。用内置引擎放 MP4 时，`SoundOnly` 把画面轨道藏起来，否则解码器会反复重来。检查用 `verify_video.mjs`。

### 播放列表

`play-all`、`queue` 命令和 `/api/queue` 在 `runtime/queue.rs`。正在播放的列表（`playback_view`）与屏幕上的列表（`current_view`）是两回事。从里面移除或移动一首歌后，它变成 `playing:` 开头的独立列表，不影响原来的歌单。

### 插件能改一切

原则：用户的插件能换掉任何一项，内置的只是默认做法。加功能时要让它自动落在下面的机制里，`verify_ui.mjs` 会检查。

- **接口总线** `lx-runtime/src/bus.rs`：内容来源都按名称提问（`bus::or(名称, 参数, 读回答, 平常做法)`），插件出错时用平常的做法。内置接口的清单在 `bus/usual.rs`。
- **命令**：所有操作走 `KernelCommand`，插件用 `command:命令名` 接管。`scripts.rs` 里 `ALONE` 只归用户，`CLOSED` 插件不能自己发，`is_secret` 的内容不交给插件。新命令默认可以被接管。
- **界面**：网页在 `own.js`，Windows 在 `win32_app/own.rs`。每个部件都有「页面 › 分组 › 名称」这样的地址，由画出来的文字得到，所以新部件不用登记；图标按钮要有 `aria-label` 或提示。「插件中心」不能隐藏。`--safe` 和网页的 `?safe` 不加载插件的改动。
- **运行程序** `lx-runtime/src/program.rs`：用户同意的是「这些程序 + 这份脚本」的 SHA-256（`lx_contract::seal`，记在 `active-plugins.json`）。内核用它决定要不要问，真正运行前再核对一次。`AllowProgram` 只接受本机的请求，MCP 没有这个工具。
- **插件市场** `lx-contract/src/market.rs`（格式）、`lx-kernel/src/market.rs`（所有检查和安装）、`lx-runtime/src/market.rs`（下载和 zip）、网页 `market.js`、Windows `win32_app/market.rs`。先下载到内存，`waiting` 里写明内容，`confirm` 才写文件；先放进 `.incoming`，全部成功才换上，旧文件留在 `.removed`。脚本插件不能用这个命令。每个包装了哪些文件记在 `active-plugins.json` 的 `packages`。市场是单独的仓库，里面的 `tools/market.py` 做检查和列表。测试是 `verify_market.mjs`。
- **下载线路** `lx-contract/src/lines.rs`：内置镜像、用户的线路（设置项 `lines`、`lines_off`、`lines_first`），`Lines::to(网址, 上次连上的)` 给出要试的地址。市场、软件更新、MPV 安装共用。大文件用 `lx-runtime/src/mirror.rs` 下载：断点续传，太慢、断开、给错文件时换下一个地址，最后核对校验值。jsDelivr 类线路只能给仓库里的文件，不能给 Release 附件。
- **软件更新** `lx-contract/src/update.rs`（`RELEASE` 是发布序号，每次发布必须加一）、`lx-runtime/src/update.rs`（验签、解包、试运行、替换、重启）、`lx-plugins-official/src/runtime/update.rs`（何时检查和下载）。清单 `update.json` 在市场仓库的根目录，用 `tools/update-index.mjs` 生成：RSA 签名，私钥不在仓库里，丢了旧版本就再也不能自动更新，泄露了别人就能给所有人推送程序。Windows 的包是 zip（`lx-harness.exe` 在最外层或一个文件夹里），Mac 的包是装着 `.app` 的 tar.gz，安卓是 apk。新程序放在程序旁边的 `.lx-update`，先用 `--help` 启动一次，再改名替换；旧文件留作 `.old`，新版本运行 40 秒后删除。测试：`verify_update.mjs`（环境变量 `LX_UPDATE_KEY`、`LX_UPDATE_LIST`、`LX_UPDATE_SOON` 只为测试）。
- **播放引擎** `lx-runtime/src/foreign.rs` 和 `player.rs` 的 `Player::Own`：每首歌有一个 `turn`，旧歌迟到的消息不算数。
- **外部调用**：`/api/interfaces`、`/api/call`、MCP 的 `lx_call`，插件提供的 `mcp` 接口会成为单独的工具。调用时不能锁着内核，插件可能要用它。

### 录音和转换

录音在 `lx-runtime/src/record.rs`，只录播放器用各系统的按进程采集。录的是原始声音，这是用户定的：不加降噪、限幅、混响或任何处理，也不做成选项。两者都录时按不会溢出的比例写进文件，停止后由 `raise` 把整段乘同一个数，还原到原来的音量。转换在 `convert/`，macOS 用系统编码器（`apple.rs`，函数在运行时查找），其他格式交给 MPV。属性代码写错时系统只返回 -66561。

麦克风只有一个选择，在 `RecordSettingsDto.mic`，录音、音高（网页的 `sing.js`）和识曲都用它。麦克风列表只在界面要显示时才去取：在 macOS 上一启动就列会弹出权限询问，`verify_microphone.mjs` 守着这一点。

### 手机和车机

- **旧网页组件**：Chrome 58–104 的浏览器和 WebView（按 User-Agent 判断）拿到的是 `crates/lx-shell-web/src/old.html.gz`，由 `crates/lx-shell-web/old/make.mjs` 从现在的网页自动转换：postcss 改样式（`gap`、`:has`、`inset`、`color-mix`、`min()` 等），esbuild 把脚本降到 `chrome58`，`old.js` 补上缺少的接口。**改过 `ui.html` 或任何网页脚本以后要重新运行它**，忘了时单元测试 `old_browsers_have_a_page_of_their_own` 会失败。用真正的 Chromium 61 对比过车机、手机和桌面三种版式。
- **旧网页组件的登录凭证**：72 版以前 `fetch` 默认不带 cookie，应用里和设了访问令牌的网页会全部得到 401；`old/old.js` 替它补上 `credentials: 'same-origin'`。80 版左右以前，因为页面声明了 `no-referrer`，发命令时的 `Origin` 是 `null`，会被当成别的网站拒绝（403）；同一处给发往自己的请求加上 `referrerPolicy: 'origin'`。在旧浏览器里测试时要设 `LX_WEB_TOKEN`，中间也不能有改写 `Origin` 的代理，否则测不出来。
- **长列表**：`ui.html` 的 `trackRowsHtml` 超过 `LONG`（120）行时只放一个 `.rows-long`，`fillRows` 按滚动位置画出看得见的行和前后各 `AROUND` 行，其余用内边距撑开。每一行必须一样高。`.rows-long` 要保留 `overflow-anchor: none`，否则 61 版的 WebView 一滚动就跳回顶部。每秒的刷新只能改真正变了的地方，用 `setHtml`、`setText`、`setClass`；`verify_long.mjs` 会检查静止 3 秒内页面一处都不变。
- **市场不限制内容**（用户 2026-12-25 决定）：包里在文件夹中的任何文件都会安装，音源也是普通插件（`package_of` 打包时去掉 `import_source.url`）。不要加回类型、域名或功能的限制，要拦的只有技术问题：覆盖别人的文件、改内置插件、名字在 Windows 上会变成另一个文件（结尾的点和空格、`~1` 短名）。自带程序的内容算进授权的封签，换了程序要重新同意。
- **同步的失败次数**只算输错连接码的，用户按「换一个」才清零（自动换码不清，否则可以慢慢猜）。跨网络来的设备地址都是 127.0.0.1，所以不能按地址拦已配对的设备。
- **旧浏览器缺的接口**：加了新的浏览器接口以后，要确认 `old/old.js` 有没有补上。2026-12 漏过 `Blob.text()`，结果旧车机导入不了音源。
- **真实点按**：`verify_taps.mjs` 在安卓模拟器里用手指点按打开每个页面、设置分类、下拉框、播放列表和歌词，分平板、车机、车机大字三种界面。发安卓包前在安卓 8.1（自带 WebView 61）和新系统上各跑一遍。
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

## 容易踩的坑

- macOS：后台程序调用 `activateIgnoringOtherApps:` 会被拒绝，还会把窗口压回浏览器后面，后面再做什么都没用。网页点「打开应用」时只用 `SetFrontProcessWithOptions`。测试时程序要独立启动；从最前面的程序里启动的子进程有特权，结果不算数。
- 程序的启动、退出原因和内部错误记在曲库旁边的 `lx-harness.log`（`apps/lx-harness/src/journal.rs`），不写歌曲信息。用 `nohup` 启动时终端关闭不会让程序退出。
- 菜单都是自己画的，不用系统和浏览器自带的：网页在 `menu.js`（`menu`、`dropdown`、`ask`、`sure`、`showText`，不要再用 `prompt`、`confirm`、`alert`），Windows 在 `win32_app/popup.rs`（通过 `tray::menu`、`tray::choose` 使用）。图标共用 `lx-contract/assets/menu-icons.tsv`，按菜单文字的开头匹配，靠前的行优先；有图标的不到一半时整个菜单不显示图标。
- 应用和网页互相打开：网页问 `GET /api/window` 有没有窗口，`POST` 打开它，只接受本机的请求。窗口那边用 `lx_shell_web::window_does` 登记（Windows 是 `instance::bring`；macOS 应用用 `SetFrontProcessWithOptions` 到前台，`open` 和 `activate` 会被系统挡在浏览器后面；命令行版用 `mac::bring` 启动应用）。应用里的网页靠 UA 里的 `LXMusicApp` 认出自己。由 `verify_window.mjs` 检查。
- 网页每秒可能重画一次。页面里自己会滚动的区域要加进 `ui.html` 的 `INNER`，否则一重画就回到开头。
- 重绘比查询贵得多。`canvas.rs` 比较 `Look` 决定要不要重画，新页面里会变化的内容要加进去。
- 滚动位置按页面和歌单记住（`UiState::places`），键变了才会恢复；同一个键里换内容要自己把 `scroll_y` 归零。
- 互斥分组必须始终有一个启用的插件。`Kernel::fill_groups` 负责在文件被删或写坏时补上默认项，文件恢复后再切回来。
- VST3 插件的模糊搜索有两份实现：`lx-contract/src/fuzzy.rs`（窗口）和 `lx-shell-web/src/fuzzy.js`（网页）。两边共用 `assets/effect-kinds.tsv`（中文类型）和 `assets/fuzzy-cases.tsv`（测试用例），改一边要改另一边，由单元测试和 `verify_effect_search.mjs` 检查。窗口里的搜索框是自己画的，字从 `WM_CHAR` 来（`win32_app/effects.rs`）。
- 歌词的每次读取有编号（`runtime.rs` 的 `lyrics_turn`），旧的结果晚到时丢掉。不这样的话，刚开始播放就换歌词，会被先前的自动查找盖回去。
- 音源查找的顺序在 `attempts.rs`：换音源、降音质、换平台，由用户排序。`Place.spare` 是同一文件的备用地址。
- 逐行歌词里同一时间出现两三次，第二行是译文，第三行是罗马音（`synced.rs`）。
- QQ 音乐会间歇限流（2001），程序退而显示联想结果。
- 哔哩哔哩拒绝了开发时所用的网络，没有绕过。在另一台 Mac 上实测过：能搜索、出声，画面在系统的网页组件（WKWebView）里能播放。不显示的 WKWebView 不加载视频，测试时窗口要真的在屏幕上。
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
