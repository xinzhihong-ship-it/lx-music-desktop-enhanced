/**
 * @name {{NAME}}
 * @description 自定义音源模板，保存后立即生效
 * @version 1.0.0
 * @author 我
 * @homepage
 */
const { EVENT_NAMES, request, on, send } = globalThis.lx

// 声明支持的平台和音质。平台：wy tx kg kw mg，本地歌曲用 local。
const sources = {
  wy: { name: '网易云音乐', type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac'] },
}

const get = url => new Promise((resolve, reject) => {
  request(url, { method: 'GET', timeout: 10000 }, (err, resp) => err ? reject(err) : resolve(resp.body))
})

// 每次播放都会调用。返回播放地址，或抛出错误让播放器换下一个音源。
on(EVENT_NAMES.request, async({ source, action, info }) => {
  if (action !== 'musicUrl') throw new Error('不支持的操作')
  const { songmid } = info.musicInfo
  // 换成自己的接口，例如：
  // const data = await get(`https://example.com/url?source=${source}&id=${songmid}&quality=${info.type}`)
  // return data.url
  throw new Error(`请先在脚本里填写接口地址（歌曲 ${songmid}，音质 ${info.type}）`)
})

send(EVENT_NAMES.inited, { sources })
