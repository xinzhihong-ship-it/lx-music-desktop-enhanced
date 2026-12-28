/**
 * {{NAME}}
 *
 * 脚本插件：保存后立即重新运行，关闭插件就停止。可用的内容：
 *   lx.on('track', track => …)   切歌，track 为 { id, name, singer, album, duration, source, cover } 或 null
 *   lx.on('state', state => …)   播放、暂停、跳转或音量变化，state 为 { playing, volume, position（毫秒）}
 *   lx.on('line', line => …)     唱到新的一句，line 为 { text, translation, roman, time } 或 null
 *   lx.now                       上面这些的当前值：track、playing、volume、position、line
 *   lx.run({ cmd: 'next-track' })  控制播放器，返回 Promise。常用命令：toggle-play、next-track、prev-track、
 *                                seek-ms { position_ms }、set-volume { volume }、toggle-like { track_id }、
 *                                search-online { query, source }、lists { action: { op: 'play', list_id } }、
 *                                sound { action: { op: 'curve', id: '流行' } }
 *   lx.page({ id, name, at: '左下角', show: () => [ … ] })   加一个页面
 *   lx.add('歌曲菜单', { name, do: (_, about) => … })        在界面任何地方加一项
 *   lx.change('下载管理', { name: '下载' })   改界面上的任何一项：name、note、hide、before、after 或换控件
 *   lx.command('next-track', (cmd, usual) => …)   接管播放器的任何操作，usual() 是原来的做法
 *   lx.provide、lx.call、lx.emit、lx.platform、lx.mode、lx.style   见 plugins 文件夹里的「插件开发说明.md」
 *   lx.action('名称', () => …)   在插件中心增加一个按钮
 *   lx.notice('文字')            显示一条提示
 *   lx.store.get(键, 默认值) / set(键, 值) / delete(键)   保存自己的数据
 *   lx.fetch(网址, { method, headers, body })   返回 { statusCode, headers, body }。
 *                                域名要先写进插件清单（.plugin.json）的 permissions：
 *                                { "kind": "net-domains", "scope": ["api.example.com"] }
 *   lx.utils                     md5、AES、RSA、Buffer、zlib，与音源脚本相同
 *   setTimeout、setInterval、console.log（输出到插件中心的日志）
 *
 * 这里不是 Node.js，也不是浏览器：没有 require、document、fetch，也不需要另外带程序。
 * 联网用 lx.fetch，页面用 lx.page，保存用 lx.store，放歌交给播放器。
 */
let played = lx.store.get('played', 0)

lx.on('track', track => {
  if (!track) return
  lx.store.set('played', ++played)
  console.log(`第 ${played} 首：${track.name} - ${track.singer}`)
})

lx.action('听过多少首', () => lx.notice(`这个插件启用后共播放了 ${played} 首歌`))
