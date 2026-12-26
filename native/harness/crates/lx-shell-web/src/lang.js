// The page in other languages. It is written in Chinese; every text that appears is looked up here before it is seen.
// The rules are those of lx-contract/src/lang.rs.
const CHINESE = /[\u4e00-\u9fff]/
let words = null, spoken = ''
const wordsOf = (table, own) => {
  const exact = new Map(), shapes = new Map()
  for (const [from, to] of [...table, ...own]) {
    if (!from.includes('{}')) { exact.set(from, to); continue }
    const parts = from.split('{}')
    shapes.set(from, { parts, to, weight: [...parts.join('')].filter(c => CHINESE.test(c)).length, length: parts.join('').length })
  }
  return { exact, shapes: [...shapes.values()].sort((a, b) => b.weight - a.weight || b.length - a.length), known: new Map() }
}
const gapsOf = ({ parts }, text) => {
  const first = parts[0], last = parts.at(-1)
  if (text.length < first.length + last.length || !text.startsWith(first) || !text.endsWith(last)) return null
  let rest = text.slice(first.length, text.length - last.length)
  const out = []
  for (const part of parts.slice(1, -1)) {
    const at = rest.indexOf(part)
    if (at < 0) return null
    out.push(rest.slice(0, at)); rest = rest.slice(at + part.length)
  }
  return [...out, rest]
}
const findWords = (text, depth) => {
  const to = words.exact.get(text)
  if (to !== undefined) return to
  if (depth > 3 || !CHINESE.test(text)) return null
  for (const shape of words.shapes) {
    const gaps = gapsOf(shape, text)
    if (!gaps) continue
    const said = gaps.map(g => findWords(g, depth + 1))
    const named = i => shape.weight === 2 && shape.parts[i].endsWith('「') && shape.parts[i + 1].startsWith('」') && !gaps[i].includes('」')
    if (shape.weight > 2 || said.every((s, i) => s !== null || !CHINESE.test(gaps[i]) || named(i))) {
      let next = 0
      return shape.to.replace(/\{(\d?)\}/g, (_, n) => { const i = n === '' ? next : +n; next++; return said[i] ?? gaps[i] ?? '' })
    }
  }
  for (const between of ['\n', '  ·  ', ' · ']) {
    if (!text.includes(between)) continue
    const parts = text.split(between), said = parts.map(p => findWords(p, depth + 1))
    if (said.some(s => s !== null)) return said.map((s, i) => s ?? parts[i]).join(between)
  }
  const [, before, inner, after] = text.match(/^([^\p{L}\p{N}「」（）《》{}]*)(.*?)([^\p{L}\p{N}「」（）《》{}]*)$/su)
  if (inner && inner.length < text.length) { const to = findWords(inner, depth + 1); if (to !== null) return before + to + after }
  return null
}
const say = text => {
  if (!words || !CHINESE.test(text)) return text
  let to = words.known.get(text)
  if (to === undefined) {
    if (words.known.size > 4000) words.known.clear()
    const flat = text.replace(/\s+/g, ' ')
    to = findWords(text, 0) ?? (flat !== text ? findWords(flat, 0) : null) ?? text
    words.known.set(text, to)
  }
  return to
}
// Names, lyrics, comments and what is typed stay as they are.
const AS_IS = '.lyr-lines, .lyr-song > strong, .lyr-song > small, .talk-item p, .t-name > span:first-child, .t-alb, textarea, script, style, [data-raw]'
// Names that are ours and not those of a song.
const OURS = new Set(['未知歌手', '本地导入', '试听列表'])
// What stood there before, for whoever looks for something by its name.
const written = new WeakMap()
const plain = node => { const w = written.get(node); return w && w[0] === node.data ? w[1] : node.data }
const plainOf = (el, key) => { const now = el.getAttribute(key), w = written.get(el)?.[key]; return w && w[0] === now ? w[1] : now }
const sayAll = root => {
  if (root.nodeType === 3) { if (OURS.has(root.data) || !root.parentElement?.closest(AS_IS)) { const to = say(root.data); if (to !== root.data) { written.set(root, [to, root.data]); root.data = to } } return }
  if (root.nodeType !== 1 || root.closest(AS_IS) && !OURS.has(root.textContent)) return
  const walk = document.createTreeWalker(root, 5, { acceptNode: n => n.nodeType === 1 && n.matches(AS_IS) && !OURS.has(n.textContent) ? 2 : 1 })
  for (let n = root; n; n = walk.nextNode()) {
    if (n.nodeType === 3) { const to = say(n.data); if (to !== n.data) { written.set(n, [to, n.data]); n.data = to } continue }
    for (const name of ['title', 'placeholder', 'aria-label', 'label']) {
      const now = n.getAttribute(name)
      if (now && CHINESE.test(now)) { const to = say(now); if (to !== now) { written.set(n, { ...written.get(n), [name]: [to, now] }); n.setAttribute(name, to) } }
    }
  }
}
const nearestLanguage = () => {
  const name = (navigator.language || 'zh-CN').toLowerCase()
  return !name.startsWith('zh') ? 'en-us' : /tw|hk|mo|hant/.test(name) ? 'zh-tw' : 'zh-cn'
}
async function speak(language) {
  if (!language?.base) return
  const base = language.base === 'auto' ? nearestLanguage() : language.base, key = JSON.stringify([base, language.strings])
  if (key === spoken) return
  // What was said in another language cannot be taken back.
  if (words) return location.reload()
  spoken = key
  const table = ['en-us', 'zh-tw'].includes(base) ? (await (await fetch('/api/lang?base=' + base)).text()).split('\n').filter(Boolean).map(l => l.split('\t')) : []
  if (!table.length && !language.strings?.length) return
  words = wordsOf(table, language.strings || [])
  document.documentElement.lang = base === 'zh-cn' ? 'zh-CN' : base === 'zh-tw' ? 'zh-TW' : 'en'
  for (const name of ['alert', 'confirm', 'prompt']) { const own = window[name].bind(window); window[name] = (text, ...more) => own(say(String(text)), ...more) }
  new MutationObserver(all => {
    for (const m of all) m.type === 'childList' ? m.addedNodes.forEach(sayAll) : m.type === 'characterData' ? sayAll(m.target) : m.target.closest(AS_IS) || sayAll(m.target)
  }).observe(document.body, { childList: true, characterData: true, subtree: true, attributes: true, attributeFilter: ['title', 'placeholder'] })
  sayAll(document.body)
}

