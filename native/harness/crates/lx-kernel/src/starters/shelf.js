/**
 * {{NAME}}
 *
 * 内容库：封面墙、查找、加载更多，点开是详情、人物和分集。放分集的是播放器自己，
 * 所以自动放下一集、倍速、定时关闭、车机和锁屏上的按钮都已经有了。
 * 把 list 和 detail 换成自己的内容就能用。访问的网站要先写进清单（.plugin.json）的 permissions。
 */

// ---- 内容从哪里来：只改这两个函数 ----
const SIZE = 12
const samples = Array.from({ length: 30 }, (_, i) => ({ id: String(i + 1), name: `示例节目 ${i + 1}`, cover: '', count: 24 }))

/** 一页内容。more 表示后面还有没有。 */
async function list(text, page) {
  // const { statusCode, body } = await lx.fetch(`https://api.example.com/list?q=${encodeURIComponent(text)}&page=${page}`)
  // if (statusCode !== 200) throw new Error('网站没有正常回答：' + statusCode)
  const all = samples.filter(s => s.name.includes(text))
  return { items: all.slice((page - 1) * SIZE, page * SIZE), more: all.length > page * SIZE }
}
/** 一个节目的全部资料。people 有多少写多少，不要截断。 */
async function detail(id) {
  const one = samples.find(s => s.id === id)
  if (!one) throw new Error('没有这个节目')
  return {
    ...one, about: '这里写简介。',
    people: Array.from({ length: 14 }, (_, i) => ({ name: `演员 ${i + 1}`, role: i ? '' : '主演', cover: '' })),
    episodes: Array.from({ length: one.count }, (_, i) => ({ id: String(i + 1), name: `第 ${i + 1} 集`, seconds: 60, url: `https://media.example.com/${id}/${i + 1}.mp3` })),
  }
}

// ---- 列表 ----
let words = '', items = [], page = 0, more = true
async function next() {
  const mine = words, got = await list(words, page + 1)
  if (mine !== words) return   // 等回答的时候又换了查找的字
  items = items.concat(got.items); page++; more = got.more
}
lx.page({
  id: 'main', name: '{{TITLE}}', icon: '收藏', at: '侧栏', after: '主页',
  show: async () => {
    if (!page) await next()
    return [
      { name: '查找', input: words, hint: '名称', do: text => { words = text.trim(); items = []; page = 0; more = true } },
      items.length ? { tiles: items.map(s => ({ name: s.name, note: `${s.count} 集`, cover: s.cover, icon: '♪', page: 'one', args: { id: s.id } })) } : '没有找到',
      more && { buttons: [{ name: '加载更多', do: next }] },
    ]
  },
})

// ---- 详情。页面会重画很多次，拿到的资料要留着，不要每次都去问网站 ----
const known = new Map()
async function one(id) {
  if (!known.has(id)) {
    if (known.size >= 20) known.delete(known.keys().next().value)
    known.set(id, await detail(id))
  }
  return known.get(id)
}
lx.page({
  id: 'one', name: '{{TITLE}}', at: false,
  show: async ({ id }) => {
    const s = await one(id), last = lx.store.get('last', {})[id]
    return [
      s.cover && { image: s.cover },
      { title: s.name, note: last ? `上次放到「${last}」` : `${s.episodes.length} 集` },
      s.about,
      { songs: s.episodes.map(e => ({ source: 'https', id: `{{SLUG}}-${id}-${e.id}`, name: e.name, singer: s.name, cover: s.cover, duration: e.seconds, meta: { url: e.url } })) },
      { group: `人物 ${s.people.length}`, items: s.people.map(p => ({ name: p.name, note: p.role, cover: p.cover })) },
    ]
  },
})

// ---- 记住每个节目放到哪一集 ----
lx.on('track', track => {
  const [, show] = track?.id.match(/{{SLUG}}-(.+)-[^-]+$/) || []
  if (!show) return
  const last = lx.store.get('last', {})
  last[show] = track.name
  // 只留最近的 200 个，保存的数据有大小限制。
  lx.store.set('last', Object.fromEntries(Object.entries(last).slice(-200)))
  lx.refresh('one')
})
