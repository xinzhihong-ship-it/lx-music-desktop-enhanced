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

### 播放列表

`play-all`、`queue` 命令和 `/api/queue` 在 `runtime/queue.rs`。正在播放的列表（`playback_view`）与屏幕上的列表（`current_view`）是两回事。从里面移除或移动一首歌后，它变成 `playing:` 开头的独立列表，不影响原来的歌单。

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
- 界面文字直接写中文，显示时查 `assets/lang/*.tsv`（`中文<Tab>译文`，变化的部分写 `{}`，顺序不同时写 `{0}`、`{1}`）。加了新文字就在两张表里各加一行，`lx-contract` 的测试会检查空格数。歌名、歌词、评论用 `draw_plain`／`Pane::plain`，网页用 `data-raw`，它们不翻译。
- 密码、令牌、cookie 用 `secret.rs` 加密保存，快照里只有“是否已填写”。不要写进导出文件、日志和错误信息。
- 不能由网页或 MCP 决定启动哪个程序（`OptionsAction::from_afar`）。

## 编译和测试

Windows 版用 `stable-x86_64-pc-windows-gnullvm` 与 LLVM-MinGW 编译，需要把 LLVM-MinGW 的 `libunwind.a` 放到 `target\unwind`：

```bash
export PATH="/path/to/llvm-mingw-ucrt-x86_64/bin:$HOME/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnullvm CARGO_BUILD_JOBS=2
export CARGO_BUILD_RUSTFLAGS="-Lnative=$(cygpath -m "$PWD")/target/unwind"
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

2026-12-22 在 QEMU 的 Debian 12 里装 Docker 实际构建并运行过，镜像压缩后约 42 MB。测过网页、搜索、MCP、保存、重启恢复和健康检查，空闲 CPU 约 0.25%。没有在真正的 NAS 上运行过，也没有做 ARM 镜像。那次之后加的功能没有在镜像里试过。

- 依赖 `ogg_pager` 要求 Rust 1.89 以上，镜像用 1.99。
- Docker 会用 root 建 `./data`。`docker-entrypoint.sh` 先把它交给 uid 1000，再以这个文件夹的主人身份运行程序；不要改回 `USER lx`，否则什么都保存不了，也没有提示。
- 软件模拟下完整编译约 50 分钟。源码目录里多一个文件，编译缓存就会失效。

### macOS

2026-12-22 用同样的办法编出了 `aarch64-apple-darwin` 和 `x86_64-apple-darwin`（最低 macOS 11）。Intel 版之后没有再编过。

- zig 只带 `libSystem`，没有苹果的 SDK，所以要自己做一个只供链接的目录，用 `SDKROOT` 指向它：`usr/lib/libSystem.tbd` 从 `ziglang/lib/libc/darwin` 复制，再给 `libobjc`、`AudioToolbox`、`CoreAudio`、`CoreFoundation`、`Foundation` 各写一个 `.tbd`。
- `.tbd` 里列出链接时报缺少的符号：`AudioObject*` 属于 CoreAudio，其余 `Audio*` 属于 AudioToolbox，`CF*` 属于 CoreFoundation。现在一共 17 个，升级 `cpal` 后可能变化。`mac.rs` 另外需要 `libobjc` 的 `objc_*`、`class_add*`、`sel_registerName`；AppKit 和 WebKit 在运行时用 `dlopen` 载入，不用链接。
- 另外设置 `MACOSX_DEPLOYMENT_TARGET=11.0`，`--sysroot` 指向解开的 `rust-std-*-apple-darwin`，其余与 Linux 相同。
- `vendor/cpal` 是 cpal 0.16.0 加两处修复，升级 rodio 到 0.22 以上后可以删掉：一、不改的话，优化过的程序在 macOS 上列出声音设备时会崩溃，调试版没有这个问题。二、不改的话，列出设备时会给每个设备建一个 audio unit，设备同时能录音（多数声卡、虚拟声卡）时 macOS 就询问麦克风，程序一启动就卡住，直到有人回答。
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
- 哔哩哔哩拒绝了开发时所用的网络，没有绕过，因此它的播放和视频只用模拟数据测过。
- 汽水音乐（`soda.rs`，代号 `qs`）只用它公开分享页的接口，不登录、不做签名、不解密。会员歌曲那里只有 30～60 秒试听，程序按时长认出来并报错，让“换平台”接手，不要当成完整歌曲播放。歌单广场（`catalog/plaza.rs`）和歌单搜索也只用公开接口。搜索只有一页，接口的翻页参数不起作用；搜索结果里翻唱很多。它的编号超过 2^53，网页里会失真，所以榜单在这里用 1～4 编号，歌单和歌曲编号一律当文字传。
- 原版的歌单由 `original::lists_once` 在后台合并一次，偏好 `original_lists` 记下合并过的文件夹，因此在这里删掉的歌不会回来。`SongSource::List` 只为读取旧版本存下的记录而保留。

## 与原版的差别

有意不做：

- 自动检查更新：预览版要自己到 Releases 页面看，「设置 → 连接与备份 → 关于」里有入口。发布时用 `v版本-native.序号` 这样的标签，标成预发布，不要标成 Latest：原版的更新器会跳过带自定义标记的预发布版，写成别的样子会让旧版用户误更新。
- 咪咕排行榜的网页链接：原版的这个链接也已失效。
- 播放栏进度条样式、窗口大小档位、平台别名：由布局插件和自由调整窗口代替。
- 原版的自定义主题不会导入，官方主题会对应到同名主题。
- 默认的 GitCode 仓库已不存在，歌曲索引不预填地址。
- 汽水音乐是新加的平台，原版没有。同步到手机时不发送它的歌。

还没有做：

- Audirvana 引擎。原版只在 macOS 上有，要装 Audirvana 才能写和测。
- 界面字体没有选项，只能在主题文件里写 `font_family`。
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
