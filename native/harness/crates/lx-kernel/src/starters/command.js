/**
 * {{NAME}}
 *
 * 接管操作：界面、快捷键、手机和 AI 发出的每一条命令都先经过这里。
 * usual() 是原来的做法，可以在前后加自己的事，也可以传一条改过的命令，或者不调用它。
 * 出错时播放器会用原来的做法。命令名和参数见 plugins 文件夹里的「插件开发说明.md」。
 */
// 晚上十点以后，音量最多 40
lx.command('set-volume', (cmd, usual) => {
  const late = new Date().getHours() >= 22 || new Date().getHours() < 6
  return usual(late && cmd.volume > 40 ? { ...cmd, volume: 40 } : cmd)
})

lx.command('next-track', async (cmd, usual) => {
  const before = lx.now.track?.name
  await usual()
  if (before) console.log('跳过了 ' + before)
})
