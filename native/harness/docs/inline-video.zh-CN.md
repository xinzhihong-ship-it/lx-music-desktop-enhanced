# iOS 内嵌视频接入与验证

**给插件作者**　先读[脚本接口和示例](../PLUGINS.zh-CN.md#内嵌原生视频)。只把不含凭据的播放编号交给页面。提供方没有正式接入前，`protected` 一直为 `false`。普通视频块、其他平台和旧客户端继续走各自现有的播放方式。

**给宿主和内核维护者**　宿主的第一版输入是一个可随机读取、长度稳定的资源。系统播放器接收的是自包含 MP4。播放地址、内容的使用权和每次播放所需的材料由已授权的脚本和正式内核负责。宿主不解释凭据格式，不实现任何业务签名或解密算法。

## 接口落点

1. 脚本通过 `lx.nativeVideo(resolve)` 在自己的 QuickJS 运行实例注册。父页面只给当前自绘 iframe 分配通信端口，校验实际窗口和页面，父页面生成 128 位随机会话编号。`WKScriptMessageHandlerWithReply` 只接受本应用主页的主框架。页面不能提供原生 URL、任意请求头、文件路径或网络读取命令。
2. Rust 的 `bus::ask_from` 记录页面回答者。`inline_video.rs` 将页面归属、运行实例、授权域、请求和一次性回调绑在一起。同名插件重启也是新实例。原生层和脚本停用都能撤销会话。取源只走 QuickJS 私有操作 14 与应用内 C 回调，参数只在调用期间借用。Swift 立即复制本次必要的字节。不要把地址、凭据、原始异常、HTTP 请求或响应放进页面、公共事件、诊断、崩溃附注、命令、历史、存储或 MCP。
3. `InlineSource.swift` 是产品的媒体入口。`InlineTransport` 只读这一份资源。每次请求都按会话检查域名，禁止 HTTP、IP 字面量、非 443 端口、内网和保留地址。重定向最多三跳，逐跳重建请求。接受 `206`、有效的 `Content-Range` 和 `video/mp4`、`application/mp4` 或 `application/octet-stream`。不接受整个文件的 `200`、自动压缩、外部引用、播放清单或网页。域名授权沿用插件清单的域及子域，单独的 `*` 不授权原生读取。清单应尽量列出实际使用的媒体主机和 CDN。
4. `InlineMedia.swift` 为每个会话新建不可复用的内部资源标识。媒体读取、提供方和控制层分别只见到各自需要的参数。`AVPlayerLayer` 在同一窗口的透明 WKWebView 下面，不接触摸。内外两层都报告实际矩形和可见裁剪区。字幕、控制、画质、选集和下一集由插件决定。一个应用同时只有一个内嵌会话。
5. `InlinePlayback` 串行执行跳转，加载或拖动期间分别保留最后的播放意图和最新目标。在页面结束、换源、脚本停用或内存告警时静音、暂停、撤销取源、取消读取与待处理的跳转、分离播放器和观察者。进入非活动状态或中断时暂停。回来后查询真实进度，用户明确播放才继续。播放结束只用本次会话的 `ended` 触发下一集，插件应按会话去重并防止主动查询状态重复触发。

## 如何试用

在「插件中心」本地导入 `LX-inline-example.lxplugin`，核对权限并启用「内嵌视频体验」。示例来自[这两个源文件](../tests/inline-example/scripts/)，可用 LX 的插件开发工具重新打包。它不随产品启用。打开同名页面，点播放，拖动、暂停、换集、全屏，再停止。默认静音，支持调音量和打开连播。示例使用 Blender Foundation 的 Caminandes 公开影片（CC BY 3.0）。正常产品仅在点播时向声明的媒体域名取视频。若当前网络将媒体域名指向保留地址，预期会看到域名未获准的提示。请保留这项检查。

启动视频时，宿主会让本地播放器线程执行暂停。浏览器播放只在此屏启用了本地出声时参与交接，须等播放器状态和本机网页音频元素都已停下才开始视频。交接期间旧歌曲的迟到事件不能触发重试、切歌或反向切换。仍在加载的音乐等用户恢复后再处理取流结果。音乐重新在本机播放会暂停视频。屏幕仅遥控其他设备时，不要求远端浏览器静音。

自定义音频引擎通过 `pause(on, confirm)` 接收暂停要求，真正停止出声后调用可选的 `confirm?.()`。此回调只确认当前歌曲的这次暂停。旧歌的回报、普通 `lx.playing` 通知和仅收到暂停命令都不算确认。自定义引擎仍在等待下载、无法确认，或在 1 秒内没有回应时，视频返回 `audio`。不支持确认的旧引擎可切回内置引擎再试。

## 供应方需要实现什么

脚本取源和原生媒体下载是两条不同的请求。每次取源结束都会调用脚本登记的清理函数，包括成功、出错、换源、停止与超时。首个并发结果返回时应撤销其余取源请求，不能使已经交给播放器的授权失效。旧答复会丢弃。iOS 上 `lx.request` 返回的取消函数会关闭这一次请求的已连接套接字，阻止后续重试。已进入系统的 DNS 查询或 TCP 建连仍可能在系统调用返回后才退出。`lx.fetch` 不提供取消句柄，取源时请使用 `lx.request` 并登记 `onCancel`。禁止用脚本取源函数代替原生媒体下载。媒体本身走原生可取消的 URLSession 和提供方读取器。

在原生模块内实现 [InlineMediaProvider](../apps/lx-mobile/ios/LXMusic/InlineMedia.swift)，用正式 SDK 的接口接入。App 启动、加载脚本前调用一次 `InlineMedia.registerProvider(已获授权的适配器.self)`。重复注册会返回 `false`。只在内核真实可用时注册。不得仅为显示支持而注册占位实现。

```swift
protocol InlineMediaReader: AnyObject {
    func read(offset: Int64, count: Int,
              completion: @escaping InlineMediaReply) throws -> InlineMediaCancel
}

protocol InlineMediaProvider: InlineMediaReader {
    init(key: Data, reader: InlineMediaReader) throws
    func cancel()
}
```

- `init` 为当次打开创建独立实例。输入是短期不透明材料和只可读取该资源的 `reader`。初始化不得阻塞主线程或自行访问网络。凭据非空且最多 64 KiB。适配器负责校验授权、清理自身持有的材料和 SDK 的缓存。普通 Swift `Data` 和 JS 引擎可能有临时副本，宿主不承诺全进程内存逐字节擦除。
- `reader.read` 的偏移对应原始资源。适配器对外的 `read` 偏移对应交给 AVFoundation 的 MP4。两侧均按字节寻址。`InlineMediaBlock` 含 `data: Data` 和稳定的 `totalLength: Int64`。同一会话内容和长度不可改变。除了读到原始资源尾部，必须返回完整区间。需要先读取文件尾的索引也走这个接口。
- 每次最大 `maximumReadLength` 为 256 KiB，每会话最多两个并行区间，最多八个待处理的 AV 请求。返回的 `InlineMediaCancel` 是可重复调用的取消函数，必须连同关联读取一起取消。可从任意线程回调一次 `Result<InlineMediaBlock, InlineMediaError>`，取消后可以不回调。不得阻塞调用线程等待同一队列，也不得直接回传供应方异常、响应正文或密钥。单次读取 35 秒无结果结束会话，首次启动超时 30 秒。
- `cancel()` 收到后要立刻停止整个实例的任务、声音和缓存，不能对下一会话生效。宿主只固定 16 字节文件头，不保存已播片段。使用临时网络会话，不带 Cookie 或认证存储，不用磁盘 URL 缓存。当前不开下一集预取，`prefetch` 固定为 `false`。
- 系统前向缓冲偏好设为 4 秒。宿主另根据播放点所在的连续缓冲区间控制发起读取的节奏。正常播放达到 6 秒先停，剩余 3 秒再取。暂停时缓冲达到 1 秒就停止新读取。恢复和等待起播时重新判断是否达到 6 秒，避免当前位置不动却等它消耗缓冲。完成音频交接、用户仍要求播放且已有可播数据时，若系统还在等，每次等待最多尝试一次立即起播。寻址和首次加载优先取得必要的索引和画面。已有读取允许完成，系统上报有延迟，因此这些数值是调度阈值，不能当成 AVFoundation 的总内存上限。
- 读取队列本身每 250 毫秒重新分配一次额度，未用余额不累积。获知时长前每轮 256 KiB，之后按平均码率的 0.75 秒估算，向上对齐到 16 KiB，最低 16 KiB，最高 2 MiB。该额度约束交给播放器的字节，不限制系统保留的解码面。无读取需求时没有定时轮询。高码率、低速网络或复杂索引仍可能需要等待。
- 不支持 HLS、多资源清单、要求独立联网的 SDK 或仅能渲染到专用受保护视图的 SDK。若正式接口要求这些能力，须先确认供应方支持的播放面、取消和授权模型，再扩展原生协议。不要把插件网页当作网络转发器。
- 域名控制只决定哪些主机可读。播放权和官方来源真实性仍由授权插件及供应方核实。系统解析预查和 URLSession 的连接地址统计不能锁死两次解析间的 DNS 结果，后者还可能缺失。应只授予可信媒体域名。不得为通过网络测试放开保留网段。

## 复验方法

从 `native/harness` 运行。Node 用独立测试桥验证页面行为。Rust 用真实 QuickJS 检查伪冒页面、过期回复、撤销与私密标记。macOS 的离线媒体检查需要 macOS 13 或更新。`FILM` 指向获授权的带音轨 MP4。下面的独立素材检查采用项目使用的 Caminandes 1，Blender Foundation，CC BY 3.0。

```sh
node tests/inline-video.mjs
node tests/inline-resolver.mjs
node tests/inline-video.mjs --packed mid
node tests/inline-video.mjs --packed old
node tests/inline-video.mjs --sample
cargo test --locked -p lx-runtime --lib inline_video_is_private_and_belongs_to_one_script_run
cargo test --locked -p lx-runtime --features portable-net --lib cancelling_a_script_request_disconnects_a_blocked_read
cargo test --locked -p lx-runtime --lib local_pause
ios=apps/lx-mobile/ios/LXMusic
out=$(mktemp -d "$PWD/inline-tests.XXXXXX")
xcrun swiftc -swift-version 5 -parse-as-library "$ios/InlineControls.swift" tests/InlineControlsTests.swift -o "$out/controls"
"$out/controls"
xcrun swiftc -swift-version 5 -parse-as-library -target "$(uname -m)-apple-macosx13.0" \
  "$ios"/{InlineRanges,InlineMedia,InlineSource}.swift tests/{InlineFixture,InlineMediaTests}.swift -o "$out/media"
"$out/media" --file "$FILM"
"$out/media" --caminandes
```

最后一条单独走真实 HTTPS 与重定向，需要允许公开媒体域名的正常网络。记录失败原因即可，切勿记录带参数的地址。素材测试只把字节来源换成测试目录下的只读文件，实际解析、图像、音频、按需跳转与取消仍由宿主和 AVFoundation 执行。

在独立模拟器测试工程中，可指定仅测试 target 用 `tests/InlineFixture.swift` 替代 `InlineSource.swift`，只读包内固定的 `fixture.mp4`。这个 target 仅验证界面、会话和真实解码，不进入分发。产品 target 必须使用 `InlineSource.swift`，不编译测试读取器，也不包含影片。以生产入口测试时，示例脚本只替换 QuickJS 取源部分并声明准确域名，绝不把临时播放地址写进安装包。

## 旧设备与授权业务的验收表

iOS 15、16、17.0 各自使用真机、正式 SDK、授权插件及真实加密内容，逐项记录机型、版本、构建、结果和去敏证据。明文素材和新版模拟器都不能勾选以下项目。

- 冷启动后点播，核对首帧、实际出声、同步、时长、缓冲、进度与首播时间。
- 加载中连续拖动、暂停、继续，再次拖动，核对最后一次选择。测试倍速、音量、静音。滚动、全屏、横竖屏、iPad 分屏和安全区都检查图层边界与触摸命中。
- 连续切画质和集数、播完自动下一集，核对会话、旧声音、迟到回调、位置继承和单次跳集。停用、退出、锁屏、来电、拔耳机、回前台时核对真实进度，禁止自动重播。
- 用 Instruments 跟踪连续多集的内存、解码面与网络。分别记录启动、每集峰值、切换后与退出后的稳定占用。检查旧任务取消、退出后零新增媒体请求和无残留声音。记录真实网络重定向与拒绝、网络中断、内存告警、凭据过期和无内核降级。
- 验收记录只存计数、耗时、固定错误码和去敏画面。不得保存密钥、签名地址、请求头或原始抓包。未完成的设备和场景逐项标记未验证。
