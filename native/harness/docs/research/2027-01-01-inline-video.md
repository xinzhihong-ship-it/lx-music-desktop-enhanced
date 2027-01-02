# 自绘页面内的 iOS 原生视频

**调整后采用（Adapt）。** 2027-01-01，用户提出。把可验证的播放宿主、脚本取源和可取消的媒体读取分开交付。正式授权内核、具体业务和旧设备验收各有独立条件。未注册内核时 `protected` 为假，预取关闭。

## 待验证的判断

原版的自绘脚本块没有 AVPlayer 画面接口。要保留现有 HTML 控件，新的原生图层必须在同一个窗口正确透出。最低成本的实验先用原生色块替代解码，主文档和沙箱切换布局前后 5 次真实操作必须全部命中。之后换真实自包含 MP4，检查图像、音轨、跳转、后台、会话和资源释放。错点、旧答复进入新会话、越权放行或凭据出现在公共状态，任一出现就先修复再验。明文测试只决定宿主方案是否可用，不决定授权业务是否通过。

## 选择依据

- 原则 5「能换成插件，再求做得快」让界面、选集、画质、连播留在独立脚本。曾考虑只靠浏览器媒体扩展，但 iPhone 到 Safari 17.1 才引入 Managed Media Source，不能覆盖本次所有系统。[WebKit 17.1 说明](https://webkit.org/blog/14735/webkit-features-in-safari-17-1/)
- 原则 6「留在播放器里，不挡界面」决定用 [AVPlayerLayer](https://developer.apple.com/documentation/avfoundation/avplayerlayer) 和透明 WKWebView。控件留在上层，画面层不接触摸。父页面负责外层、安全区与裁剪，iframe 负责本地矩形。曾考虑把播放视图加在网页上方，这会增加手势转交和控件重建成本。
- 原则 2「结果要对，再求快」决定每次打开都有新会话，未通过域名、类型、区间或凭据检查时终止播放。用 [AVAssetResourceLoaderDelegate](https://developer.apple.com/documentation/avfoundation/avassetresourceloaderdelegate) 接管读取，使用[禁止外部引用](https://developer.apple.com/documentation/avfoundation/avassetreferencerestrictions/forbidall)和[重定向回调](https://developer.apple.com/documentation/foundation/urlsessiontaskdelegate/urlsession%28_%3Atask%3Awillperformhttpredirection%3Anewrequest%3Acompletionhandler%3A%29)逐跳校验。只检查开始地址无法约束后续请求。拖动采用 [Apple QA1820](https://developer.apple.com/library/archive/qa/qa1820/_index.html) 的串行追赶方式。按[中断指南](https://developer.apple.com/library/archive/documentation/Audio/Conceptual/AudioSessionProgrammingGuide/HandlingAudioInterruptions/HandlingAudioInterruptions.html)处理可能没有结束通知的中断，等待用户再次播放。
- 原则 7「保持轻，再图开发方便」决定使用系统解码、最多两个并行读取、每次最多 256 KiB，不保留已播数据。苹果的[前向缓冲时长](https://developer.apple.com/documentation/avfoundation/avplayeritem/preferredforwardbufferduration)是期望值，不能当成进程内存上限。没有引入新解码依赖。
- 原则 4「测过再发布，没测的写明」决定分开记录产品网络入口、离线样片、模拟器和真实设备。此项服务于 [GOALS.md](../../GOALS.md) 的兼容性和资源护栏，本次不宣称改善安卓滑动。

## 分项实验

1. Mac 上用单独的 UIKit + WKWebView 原型，两种宽度和顺序，iOS 27.3 模拟器 XCTest 点按。主页面和 iframe 各两次、布局切换一次，5 次命中。故采用下层原生画面方案。Chrome 另用测试桥检查深色主题、动态背景、全屏与透明裁剪，只用于页面逻辑。
2. 按[复验方法](../inline-video.zh-CN.md#复验方法)跑实际 QuickJS 和 Swift。冒名回答者、仅有全域权限、未显示的参数页、失效脚本和迟到回复都被拒绝。给两个同名页面传不同参数，刷新其中一个失败不影响另一个。独立审查检出换源中途关闭的竞态，已将旧会话的停止提前到新请求发出之前。源码和两份压缩页面分别覆盖立即停止、离开和再次换源。用合成异常标记验证取源函数、定时器和异步请求的异常不进入公开状态。便携网络客户端还用阻塞的本地 HTTP 响应检查取消后服务端断开且不重试。
3. 初轮产品入口对授权样片报 `domainDenied`。系统将多个公开主机解析到 198.18.0.0/15 保留网段。拒绝行为正确，但不能由此推断成功联网、真实重定向和停止网络下载都通过。未降低网络门槛。
4. Mac 上改用测试专用字节读取器，AVFoundation 对项目已有授权素材 Caminandes 1（Blender Foundation，CC BY 3.0）报告 90 秒，在 0、72、1 秒提取 320 × 180 图像，并读到 8192 个 PCM 采样。7 次读取共 1,572,880 字节，最大一次 262,144 字节，取消后没有新增读取。
5. iOS 27.3 模拟器独立测试版与产品共用网页、QuickJS、解码、控制和会话代码，仅测试输入替换成固定文件。暂停 5.18 秒，拖到 61.25 秒，再回 5 秒保持暂停。1.5 倍播放 9 次采样拟合 1.517 倍。全屏、旋转、滚动和横屏点击通过。前台恢复后 8.60 秒保持不变，3 秒后复查仍暂停。另测同一文件最后两秒，10 个会话全部结束，自动切换 9 次。模拟器主进程 RSS 开始 269648 KiB、采样峰值 302752 KiB、停止 15 秒后 198336 KiB，测试文件句柄归零。该数据不含 WebKit 子进程，不能代替长时间连续多集内存检查。
6. Mac 使用 macOS 27.4 和 Xcode 27.3。按 [Apple 兼容表](https://developer.apple.com/xcode/system-requirements/)，可将部署目标设为 iOS 15，模拟器从 17 起。[Apple 运行时目录](https://devimages-cdn.apple.com/downloads/xcode/simulators/index2.dvtdownloadableindex)给 15、16 列出的 macOS 和 Xcode 上限均为 26.99.0。本机请求 17.0 与 17.0.1 下载均退出 70。备选 vphone 的 [16.6.1 试验](https://lakr233.github.io/vphone-cli/research/Guest/ios16_bringup.html)与 [17.7 试验](https://lakr233.github.io/vphone-cli/research/Guest/ios17_bringup.html)只到桌面，不能证明 15 或 17.0 上的实际视频表现。

## 复测改变了哪些做法

1. 只设置 4 秒系统偏好仍会读完大半集。90 秒 Caminandes 1 的 iPhone 模拟器样本，播放位置 10 秒时前向缓冲 73.2 秒，暂停在 12 秒时已达 77.4 秒。改为观察已加载的时间段后，恢复时仍出现过 53 秒。增加分批读取和每 250 毫秒重算的字节额度后，同一素材的 iPhone 模拟器在第 10 秒采到 2.7 秒，iPad 模拟器采到 4.4 秒。它们是单点观测，不能当成硬上限。暂停也不能要求系统马上释放已经解码的帧。
2. 限读后还要验证用户能否继续观看。相同的暂停恢复脚本在两台模拟器上各做五次，早一版各有一次进度未增长，约五秒后仍有 5.4 和 6.3 秒缓冲。读取端若在等播放点消耗数据，播放器也可能在等缓冲。现在恢复和等待时重新计算读取门槛，已获得音频、仍想播放且有数据时，按照 [Apple 等待状态说明](https://developer.apple.com/documentation/avfoundation/avplayer/timecontrolstatus-swift.enum/waitingtoplayatspecifiedrate)尝试一次立即播放。测试以真实进度推进为准。
3. 取消时同时结束资源请求和调用 `cancelLoading` 曾出现重复结束警告，三次复跑中两次触发。现在先撤销权限，再由同一串行队列结束已接受的请求、移除委托和取消资源。改后初测和八次复跑未见警告，实际每次最多取 262144 字节。
4. 只确认浏览器的音频元素暂停，不能保证播放器的状态已更新。测试在页面仍显示播放时送达旧网络错误、结束和暂停事件。交接期间锁定原声音编号，等状态和元素均暂停。加载中的音乐延后消费取流结果，避免重试或跳歌。异步音频引擎必须用本次暂停的票号确认，并共用调用方的截止时间和会话检查。模拟器使用全零 WAV 验证原生和网页音频的时钟交接，不评价听感。
5. 个别干净安装首次打开能看到页面，但后续请求提示需要访问令牌。现在在 [WKHTTPCookieStore 写入完成](https://developer.apple.com/documentation/webkit/wkhttpcookiestore/setcookie%28_%3Acompletionhandler%3A%29)后才打开本地主页，保留 HttpOnly、SameSite 和原服务端鉴权。修正后的产品与独立样片版分别重开三次，均进入主页。

## 回归记录

- 两台 iOS 27.3 模拟器沿用同一脚本。点暂停前剩余 2～6 秒，约两秒后点继续。六秒内要有一条播放中的样本前进超过 0.45 秒，末次采样仍在播放且前进至少一秒。host7 和 host8 的 iPhone 结果分别为 4/5 和 5/5，iPad 也分别为 4/5 和 5/5。host8 的首次复查均已推进。后续在 iPhone 从约 66 秒回拖到 17 秒时系统曾报告仍有 55 秒数据可用。读取限额不代表系统已丢弃旧的媒体区间。
- host8 的 iPhone 模拟器连续十次播放同一片尾，十次收到结束，九次自动换源。应用主进程 RSS 在开始前、采样峰值、停止 15 秒后分别为 130544、176320、110416 KiB。文件打开数归零。host9 在播放到 11.50 秒时停用插件，注册页撤下，文件打开数从 1 降到 0。
- 交接保护跟随音乐任务声明的播放意图，独立于视频暂停、换源和离页。只等网页观察到一次暂停会丢掉紧接着的用户恢复，旧的音量命令也可能比暂停更晚返回。播放器现在为浏览器出声分配递增的意图编号，保持媒体编号不变。网页丢弃旧播放状态，播放器忽略旧编号回报。旧页面缺少该字段时保留按媒体编号校验的行为。源码和两份兼容页面都用实际的 `take`、`load`、`sendCmd` 和 `playHere` 处理人为乱序的响应。
- host10 独立复验发现，先返回暂停，再返回加载中和播放中两条旧回复，会把意图号从新值退到零再退到旧值，导致网页多播一次。host11 的网页接口在持有内核锁时为完整和增量快照统一编号，分开记录进程和快照顺序。网页合并列表、驱动声音前先丢弃同一进程的旧回复。原生窗口快照不加字段。三套页面按原时序重测，并覆盖引擎切换、重启和无编号的旧宿主。
- Windows 只测播放器进程，使用项目 `weight.mjs` 各跑三轮，按中位数对照。打开 1247 首的歌单后，开工基线与 host8 的静置专用内存分别为 14.4 和 14.1 MiB，静置单核 CPU 为 0.15% 和 0.08%，播放本地音乐时为 1.52% 和 0.54%。三项均未超过 20 MiB、0.5%、3% 的护栏。这组数据早于最终的音乐状态序号调整，不能据此断言最终版本更快或手机视频解码占用更低。

## 尚不能下结论的部分

iOS 15、16、17.0 真机均未验证。没有授权内核就无法验证真实加密内容。模拟器静音测试可验证控制和时钟，实际外放、音画同步、真实锁屏和来电、授权正剧跨集和画质、持续内存和退出后真实媒体下载仍要逐项验收。不能以该研究签发发布版本。
