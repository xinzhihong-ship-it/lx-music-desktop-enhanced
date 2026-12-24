/**
 * {{NAME}}
 *
 * 音乐平台：会出现在搜索和排行榜里。写了哪些函数就有哪些功能，还可以写 songlists、songlist、plaza、
 * tags、hot、tips、lyrics、cover、comments，参数和返回见 plugins 文件夹里的「插件开发说明.md」。
 * 要访问的网站先写进插件清单的 permissions：{ "kind": "net-domains", "scope": ["api.example.com"] }
 */
// 换成你的服务器返回的内容
const all = [
  { id: '1', name: '第一首', singer: '歌手甲', album: '专辑', duration: 200 },
  { id: '2', name: '第二首', singer: '歌手乙', album: '专辑', duration: 180 },
]

lx.platform({
  id: '{{SLUG}}', name: '{{TITLE}}',
  charts: [{ id: 'new', name: '新歌榜' }],
  async search({ text, page }) {
    // const { body } = await lx.fetch('https://api.example.com/search?q=' + encodeURIComponent(text) + '&page=' + page)
    const songs = all.filter(song => (song.name + song.singer).includes(text))
    return { songs, total: songs.length }
  },
  async chart({ id }) { return { songs: all } },
  async url({ song, quality }) {
    // 返回能直接播放的地址，quality 是 128k、320k 或 flac
    throw new Error('还没有写播放地址')
  },
})
