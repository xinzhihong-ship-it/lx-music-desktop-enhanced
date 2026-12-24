/**
 * {{NAME}}
 *
 * 改界面：lx.change(名称, 改法)，名称就是界面上看到的中文，前面可以加上所在的地方，* 代表任意文字。
 * 改法有 name、note、hide、before、after、do，或者换成别的控件。
 * lx.add(位置, 内容) 加一项，lx.style(CSS) 改网页和 Mac 应用的样子。
 * 改坏了不要紧：在插件中心停用这个插件，界面就恢复原样。
 */
lx.change('下载管理', { name: '下载', after: '主页' })
lx.change('设置 › 外观 › 歌词页字号', { choice: [[80, '小'], [100, '中'], [140, '大']] })

lx.add('歌曲菜单', { name: '搜这位歌手', do: (_, about) => ({ cmd: 'search-online', query: about.song.singer, source: 'all' }) })
lx.add('播放栏', { name: '随机播放', icon: '随机', do: { cmd: 'play-all', shuffle: true } })

// 去掉下面的注释试试
// lx.change('平台音乐', { hide: true })
// lx.style('.lcd-title { letter-spacing: 1px }')
