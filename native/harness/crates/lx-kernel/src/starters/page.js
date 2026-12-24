/**
 * {{NAME}}
 *
 * 新页面：在左下角加一项，点开就是这里写的内容，网页、Mac 和 Windows 上都能用。
 * at 可以写：侧栏、左下角、播放栏、歌词、主页，或界面上任何一个名称。
 * 内容的全部写法见 plugins 文件夹里的「插件开发说明.md」。
 */
let size = lx.store.get('size', 10)

lx.page({
  id: 'main', name: '{{TITLE}}', icon: '收藏', at: '左下角',
  pages: [
    { id: 'home', name: '常用', show: () => [
      '这一页由插件画出来，改完保存马上生效。',
      { group: '播放', items: [
        { name: '音量', slider: [0, 100, 5], value: lx.now.volume, unit: '%', do: { cmd: 'set-volume', volume: '$value' } },
        { name: '找几首歌', note: '「歌曲」那一页显示多少首', choice: [[5, '5 首'], [10, '10 首'], [20, '20 首']], value: size, do: v => { size = v; lx.store.set('size', v) } },
      ] },
      { buttons: [{ name: '上一首', do: 'prev-track' }, { name: '播放 / 暂停', do: 'toggle-play' }, { name: '下一首', do: 'next-track' }] },
    ] },
    { id: 'songs', name: '歌曲', show: async () => {
      const name = lx.now.track?.singer
      if (!name) return ['先播放一首歌，这里会列出同一位歌手的歌。']
      const { songs } = await lx.call('search', { source: 'wy', text: name, page: 1 })
      return [{ title: name }, { songs: songs.slice(0, size) }]
    } },
  ],
})
