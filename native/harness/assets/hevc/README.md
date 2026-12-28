# LX 内置视频兼容播放

宿主按需加载 HEVC 兼容播放组件。桌面端和新版 Android 可以转为 H.264。iOS 新版页面将解码结果直接画到视频上层，使用原音轨的播放时间。普通音频、原生可播放的视频和未声明 `data-lx-hevc` 的插件不会创建转码 Worker。插件包内不需要解码器、可执行文件或新服务。

## 构建和验证

Rust 编译直接嵌入当前平台的 `worker.min.js` 或 `ios-worker.min.js`。重建或升级第三方库时在本目录执行以下命令，随后重新构建宿主。

```sh
npm ci --ignore-scripts
npm run build
npm test
```

有带 libx265 的 FFmpeg 时，还可以执行 `node test-frames.mjs`。可用 `FFMPEG` 环境变量指定可执行文件。测试在内存中生成三段移动图案，核对 75 帧和回拖后的时间、像素变化，不涉及真实剧集。

修改 `bridge.js` 后也要运行 `node crates/lx-shell-web/old/make.mjs` 更新旧设备页面。打包时保留本目录的两份许可。依赖为 @hevcjs/core 1.9.3（MIT，见 [LICENSE-hevcjs](LICENSE-hevcjs)）和 mp4box 2.6.0（BSD-3-Clause，见 [LICENSE](LICENSE)）。esbuild 只参与构建。

## 运行约定

参见 [插件开发说明](../../PLUGINS.zh-CN.md)。转码发生在播放端，Docker 和 Linux 服务只提供本地资源。视频初始化段与后续媒体段需分开提交。每次 append 后等待 updateend，第一段实际画面编码完成前不会生成 AVC 初始化段。保留音轨，使用原生播放器时钟、拖动和结束事件。当前适用于音视频分轨的 fMP4。

插件 iframe 仍使用原来的沙箱。宿主只为匹配来源的 iframe 创建指定的 Worker，传递独立的 MessagePort。没有插件自定义 Worker URL、网络请求或新的程序权限。关闭 MediaSource、下一次连接或移除 iframe 时释放旧任务。

桌面与 Android 的转码还取决于安全上下文、WebAssembly、WebCodecs 的 H.264 编码器和 MSE。在这些能力不完整的环境里仍需原生 HEVC 或已有的 H.264 片源。转码会增加 CPU 负载。

## iOS 的直接绘制路径

iOS 新版内置页面通过 `ios-frame.js` 将视频分片送到单独的 `ios-worker.min.js`。音频仍通过系统 MSE 或 ManagedMediaSource 播放。支持分轨、带音频、4:2:0 的常规 SDR 片源。Worker 最多同时送出三幅未确认的画面，显示端按媒体时钟绘制并丢弃过时帧。缓存回拖从对应分片重新解码，窗口移除时同步释放压缩样本。Worker 内压缩数据限制为 96 段、48 MiB，单段仍受 16 MiB 上限约束。关闭媒体源时移除画布、停止任务。

这条路径不调用系统 H.264 编码器。内置画面数据在 canvas 上，原生 video 元素的宽高和视频帧计数可能为零。诊断时应同时确认播放时钟、画布像素变化与绘制时间。iOS 老版页面、早期不支持 SIMD 的 WebAssembly 环境及无音轨视频不在此路径的覆盖范围内。

`build.mjs` 只在打包期间从固定版本的依赖导出时间戳、参数集和 Annex B 辅助函数。升级依赖时先运行上述离线测试和实际播放回归。


## 客户端内置 libmpv

保持原生视频优先。宿主使用兼容模式时，Windows 内置窗口可从程序旁加载 `libmpv-2.dll`。移走 DLL 并重启即可回到原有转码路径。Android 打包时给 `apps/lx-mobile/android/build.mjs` 传入 `--mpv-libs <目录>`，库位于该目录下的 `<ABI>/libmpv.so`。有 VideoEncoder 的 Android 保留原有转码路径。iOS 使用上文的 Worker。插件无需额外权限，不能指定媒体地址、动态库路径或 mpv 命令。

`mpv-worker.js` 按分片传入初始化数据与单独的视频片段，要求 mov、单轨、trun 标志 0xf01、每个媒体段最多 240 帧，合计输入不超过 8 MiB。Windows 使用 libmpv 的内存读取和软件渲染接口。Android 兼容路径直接调用同一动态库内的 FFmpeg 6 HEVC 解码和缩放接口，不创建 mpv 播放器或计时器。要求导出 libavcodec 60、libavutil 58 及 swscale 的相应符号，版本不匹配时返回错误。最长边 640 像素，每次最多保留三帧等待显示。关闭或拖动时丢弃过期帧。画面按音轨时钟绘制，勿只看 video.videoWidth。

旧 Android WebView 61 在不透明源中不能打开 MediaSource 的 blob URL。对带 LXMPV 标记的 Chromium 50–69，仅在软件 HEVC 模式用 srcObject 绑定时，由宿主通过独立 MessageChannel 接收 AAC 片段并回传媒体时钟。保留 allow-scripts 沙箱和原有 CSP，不共享父页 DOM。宿主只创建本地 MediaSource，单个音频片段上限 2 MiB，移除页面时释放资源。

离线回归包括 `node assets/hevc/test-clock.mjs`、`node assets/hevc/test-ios.mjs`、`node assets/hevc/test.mjs` 与 `node assets/hevc/test-frames.mjs`。修改页面脚本后运行 `node crates/lx-shell-web/old/make.mjs` 重新生成旧版页面并重编客户端。

## Linux GTK 内置窗口

WebKitGTK 能报告支持 H.265，却可能一直等不到第一帧。通过 `LX_GTK_SOFT_VIDEO=1` 启动内置窗口可选择直接绘制。运行环境已有 `WEBKIT_DISABLE_COMPOSITING_MODE=1` 或 `LIBGL_ALWAYS_SOFTWARE=1` 时同样启用。此选择只在 Linux 内置窗口启动时生效。普通网页和 Docker 服务入口继续按客户端能力选择解码方式。

此路径需要 WebAssembly SIMD、MediaSource 和 AAC 支持。声明 `data-lx-hevc` 的 iframe 使用内置 Worker，通过消息端口接收画面，音频时钟仍由 WebKit 管理。AVC 继续使用原生 SourceBuffer。播放页合并重叠快照、重复的心跳和同一分片的重发，避免多个大回复相互覆盖。离开页面后不会将排队的消息转发给新播放器。

## 全屏与小尺寸屏幕

iOS 通过主页面请求原生窗口隐藏系统栏，将视频、画布和控件作为整体显示。退出或移除播放器后恢复。车机首次打开视频时根据底栏和内容区高度调整位置，后续刷新保留用户滚动位置。

运行 `node assets/hevc/test-gtk.mjs`、`node assets/hevc/test-video-window.mjs` 和 `node assets/hevc/test-car.mjs` 检查以上行为。实机或模拟器还需核对实际显示尺寸、有效帧与媒体时间，单看播放状态不足以确认画面正常。
