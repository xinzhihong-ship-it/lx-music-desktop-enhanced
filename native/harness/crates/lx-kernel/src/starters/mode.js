/**
 * {{NAME}}
 *
 * 播放模式：会出现在播放模式的列表里，选中后由 next 决定下一首。
 * 得到 index（现在第几首，从 0 开始）、count（一共几首）、manual（是不是用户自己点的下一首）、
 * songs（列表里的歌）、played（放过的）。返回第几首；返回 null 就停止。
 */
lx.mode({
  id: 'mine', name: '{{TITLE}}',
  next({ index, count, songs }) {
    // 接着放同一位歌手的下一首，没有就按顺序
    const singer = songs[index]?.singer
    for (let i = 1; i < count; i++) {
      const at = (index + i) % count
      if (songs[at].singer === singer) return at
    }
    return (index + 1) % count
  },
})
