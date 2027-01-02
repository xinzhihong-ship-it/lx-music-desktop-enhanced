// The page for web views of years ago: Chrome 58 to 104, as boxes in cars have them and cannot update them, and
// Safari before 16.4, for iPhones that stay on iOS 15.
//   node make.mjs            writes ../src/old.html.gz, ../src/mid.html.gz and ../src/old.mark from the page as it is now
// Run it after every change to the page; a unit test tells when it was forgotten. Needs postcss from the
// repository's node_modules, and esbuild: the program named in ESBUILD, or the one npx fetches.
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'
const here = new URL('.', import.meta.url), postcss = createRequire(new URL('../../../../../package.json', here))('postcss')
const read = name => readFileSync(new URL(name, here), 'utf8').replace(/\r\n/g, '\n')
const loud = process.argv.includes('-v'), tell = (...a) => loud && console.log(...a)
function esbuild(text, loader, target = 'chrome58') {
  const args = [`--loader=${loader}`, `--target=${target}`, '--charset=utf8', '--minify-whitespace', '--log-level=warning']
  const at = { input: text, maxBuffer: 1 << 26, stdio: ['pipe', 'pipe', 'inherit'] }
  return process.env.ESBUILD ? execFileSync(process.env.ESBUILD, args, at).toString() : execFileSync('npx', ['--yes', 'esbuild@0.28.2', ...args], { ...at, shell: process.platform === 'win32' }).toString()
}
const must = (text, from, to) => { if (text.split(from).length !== 2) throw Error('not once in the page: ' + from); return text.replace(from, () => to) }

// The page as lib.rs puts it together.
const line = read('../src/lib.rs').match(/const PAGES: &str = concat!\((.*)\);/)[1]
const pages = [...line.matchAll(/include_str!\("([^"]+)"\)|"((?:[^"\\]|\\.)*)"/g)].map(m => m[1] ? read('../src/' + m[1]) : JSON.parse(`"${m[2]}"`)).join('')
const ui = read('../src/ui.html')
const markOf = bytes => bytes.reduce((h, b) => Math.imul(h ^ b, 0x01000193) >>> 0, 0x811c9dc5).toString(16).padStart(8, '0')
const mark = markOf(Buffer.from(ui + pages))
let page = must(ui, '/*PAGES*/', pages)
for (const [at, file] of [['/icon.png', 'app'], ['/touch.png', 'full']]) page = page.replaceAll(at, `${at}?v=${markOf(readFileSync(new URL(`../../../assets/icons/${file}.png`, here)))}`)

const plain = page

// ---- Styles.
const FAR = String.raw`(?<![\w-])(?:min|max|clamp|color-mix)\(`
const sums = [], marks = []
/** Every `min(…)`, `color-mix(…)`… in a value, with its brackets. */
function eachSum(value, put) {
  let out = '', at = 0
  for (let m; (m = new RegExp(FAR).exec(value.slice(at)));) {
    const from = at + m.index; let to = value.indexOf('(', from) + 1
    for (let deep = 1; deep; to++) deep += value[to] === '(' ? 1 : value[to] === ')' ? -1 : 0
    out += value.slice(at, from) + put(value.slice(from, to)); at = to
  }
  return out + value.slice(at)
}
/** What an old web view cannot work out is worked out by old.js, and kept in a variable. */
const kept = sum => { let n = sums.indexOf(sum); if (n < 0) n = sums.push(sum) - 1; return `var(--o${n})` }
const parts = text => { const out = ['']; let deep = 0; for (const c of text) { if (c === ',' && !deep) { out.push(''); continue } deep += c === '(' ? 1 : c === ')' ? -1 : 0; out[out.length - 1] += c } return out.map(s => s.trim()) }
const noEnv = v => v.replace(/env\([^,()]+,\s*([^()]+)\)/g, '$1').replace(/env\([^()]*\)/g, '0px')
const last = selector => selector.trim().split(/[\s>~+]+(?![^(]*\))/).pop().replace(/:(hover|focus|active)\b/g, '')

/** A selector with `:has(…)` asks for a class instead, which old.js gives. */
function marked(s) {
  const at = s.indexOf(':has('); if (at < 0) return s
  let to = at + 5; for (let deep = 1; deep; to++) deep += s[to] === '(' ? 1 : s[to] === ')' ? -1 : 0
  const has = [s.slice(0, at), s.slice(at + 5, to - 1)]
  let n = marks.findIndex(m => m[0] === has[0] && m[1] === has[1]); if (n < 0) n = marks.push(has) - 1
  return `${has[0]}.has${n}${s.slice(to)}`
}
/** Things that are cards as well, whose box is said there. */
const SAME = { '.p-login': '.set-card', '.p-hero': '.set-card' }

function styles(css) {
  const root = postcss.parse(css)
  root.walkComments(c => c.remove())
  // Sliders cannot stand upright, so these lie down and are turned.
  root.walkRules(/^\.fx-eq( input)?$/, rule => rule.walkDecls(d => {
    if (d.prop === 'writing-mode') rule.nodes = postcss.parse('a{display:block;position:relative;left:50%;width:132px;height:22px;margin:63px 0 63px -66px;transform:rotate(-90deg)}').first.nodes
    else if (d.prop === 'width' && rule.parent.type === 'atrule') d.remove()
    else if (d.prop === 'grid-template-columns') d.value = 'repeat(10, minmax(0, 1fr))'
  }))
  root.walkAtRules(at => {
    if (at.name === 'supports' && at.params.includes('color-mix')) at.replaceWith(at.nodes)
    else if (at.name === 'container') at.remove()
  })
  root.walkRules(rule => {
    if (rule.parent.type === 'atrule' && /keyframes/.test(rule.parent.name)) return
    const fine = []
    for (let s of rule.selectors) {
      if (s.includes(':focus-visible')) continue
      s = s.replace(/:not\(([^()]*,[^()]*)\)/g, (_, list) => list.split(',').map(x => `:not(${x.trim()})`).join(''))
      // Not both of two classes: without the one, or without the other.
      const both = s.match(/:not\((\.[\w-]+)(\.[\w-]+)\)/)
      if (both) { fine.push(s.replace(both[0], `:not(${both[1]})`)); s = s.replace(both[0], `:not(${both[2]})`) }
      fine.push(marked(s))
    }
    // Unknown before Chrome 60, where it would take the others along.
    const within = fine.filter(s => s.includes(':focus-within')), rest = fine.filter(s => !within.includes(s))
    if (within.length && rest.length) rule.after(rule.clone({ selectors: within }))
    if (fine.length) rule.selectors = within.length && rest.length ? rest : fine; else rule.remove()
  })
  // A button cannot be a grid, and what it holds is to stand in its middle.
  const isButton = s => /(^|[\s>+~])button\b[^\s>+~]*$/.test(s) || !!last(s).match(/\.[\w-]+/g)?.every(c => new RegExp(`<button[^>]*class="[^">]*\\b${c.slice(1)}(?![\\w-])`).test(page))
  root.walkRules(rule => {
    const says = name => rule.nodes.find(d => d.type === 'decl' && d.prop === name), grid = says('display')
    if (grid?.value !== 'grid') return
    const middle = says('place-items') ?? says('justify-items')
    const loose = !rule.nodes.some(d => /^grid-/.test(d.prop))
    if (loose && !middle && rule.selectors.every(isButton)) grid.value = 'flex'
    else if (middle?.value === 'center' && loose) {
      grid.value = 'flex'; middle.replaceWith({ prop: 'flex-direction', value: 'column' }, { prop: 'align-items', value: 'center' }, { prop: 'justify-content', value: 'center' })
    } else if (rule.selectors.some(s => /(^|[\s>+~])button\b[^\s>+~]*$/.test(s))) console.warn('a button that is a grid:', rule.toString().slice(0, 200))
  })
  // Flexible boxes know no `gap` yet: the space becomes a margin of what is in them.
  const boxes = new Map(), first = []
  root.walkRules(rule => {
    if (rule.parent.type === 'atrule' && /keyframes/.test(rule.parent.name)) return
    const own = {}
    rule.walkDecls(d => {
      if (d.prop === 'display') own.display = d.value.replace(/\s*!important/, '')
      if (d.prop === 'flex-direction') own.column = d.value.startsWith('column')
      if (d.prop === 'flex-wrap') own.wrap = d.value !== 'nowrap'
      if (d.prop === 'flex-flow') { own.wrap = d.value.includes('wrap'); own.column = d.value.includes('column') }
      if (d.prop === 'gap') { const [y, x = y] = d.value.split(/\s+(?![^(]*\))/); own.y = y; own.x = x }
      if (d.prop === 'row-gap') own.y = d.value
      if (d.prop === 'column-gap') own.x = d.value
    })
    if (!Object.keys(own).length) return
    const said = new Map()
    for (const s of rule.selectors) {
      // It has the class of a box with a gap, but is none.
      if (/^(block|grid)$/.test(own.display) && (last(s).match(/\.[\w-]+/g) ?? []).some(c => c !== last(s) && boxes.get(c)?.x !== undefined)) said.set('margin-left:0;margin-top:0', [...(said.get('margin-left:0;margin-top:0') ?? []), `${s}>*+*`])
      const key = SAME[last(s)] ?? last(s), box = { ...(boxes.get(key) ?? {}), ...own }
      if (rule.parent.type === 'root' && !boxes.has(key) || rule.parent.type === 'root' && s.trim() === key) boxes.set(key, box)
      if (own.display === 'flex' && box.x === undefined && box.y === undefined) said.set('--gx:0px', [...(said.get('--gx:0px') ?? []), s])
      if (!/flex/.test(box.display ?? '')) { if (box.x === undefined && box.y === undefined) continue; if ('x' in own || 'y' in own) { if (!box.display) tell('no box known for', s); } continue }
      if (box.x === undefined && box.y === undefined) continue
      const x = box.x ?? '0', y = box.y ?? '0'
      const say = (text, to) => said.set(text, [...(said.get(text) ?? []), to])
      // A box of several lines has half of the space above each and half below, so that one line stays in the middle.
      const half = /^0(px)?$/.test(y) ? '0' : `calc(${y} / 2)`
      if (box.wrap) { say(`margin:${half} ${x} ${half} 0`, `${s}>*`); say(`margin:${half} ${x} ${half} 0`, `${s}>*+*`); say('margin-right:0', `${s}>:last-child`) }
      else say(box.column ? `margin-top:${y};margin-left:0` : `margin-left:${x};margin-top:0`, `${s}>*+*`)
      // Words that stand there without a box of their own: old.js looks after them.
      say(`--gx:${box.column ? '0px' : x}`, s)
    }
    const rules = [...said].map(([text, to]) => postcss.parse(`${to.join(',')}{${text}}`).first)
    if (rule.parent.type === 'root') first.push(...rules); else for (const r of rules.reverse()) rule.after(r)
  })
  // `p` has no margin to take away, and the space of the box would go with it.
  root.walkDecls('margin', d => { if (d.value === '0' && d.parent.parent.type === 'root' && d.parent.selectors.every(s => /\sp$/.test(s))) d.remove() })
  // Margins that take all the room there is are stronger than a gap.
  const all = []; root.walkRules(rule => { all.push(rule) })
  all.forEach(rule => {
    const auto = rule.nodes.filter(d => d.type === 'decl' && /^margin(-left|-right|-top|-bottom)?$/.test(d.prop) && /\bauto\b/.test(d.value))
    if (!auto.length || rule.parent.type === 'atrule' && /keyframes/.test(rule.parent.name)) return
    rule.after(postcss.rule({ selectors: rule.selectors.map(s => s.replace(/(::?[a-z-]+)?$/, m => ':not(#_)' + m)), nodes: auto.map(d => d.clone()) }))
  })
  root.prepend(...first)
  // Sliders have no colour of their own yet, so all are drawn like the ones that the page draws itself.
  root.walkRules(/\.drawn/, rule => { rule.selectors = rule.selectors.flatMap(s => [s, ...['.fx-eq input', '.fx-row input[type=range]', '.s-row input[type=range]', '.key-pop input[type=range]'].map(own => s.replace(/(input\[type=range\])?\.drawn/, own))]) })
  // Squares: what is as high as its box is wide.
  root.prepend(...postcss.parse('.p-cover::before,.lyr-art::before{content:"";display:block;padding-top:100%}').nodes)
  root.append(...postcss.parse('@media (max-width: 700px){.list-tools .play-all,.list-tools .shuffle-all{flex-basis:calc(50% - 8px)}}.car .lyr .lyr-song .lyr-art::before{display:none}.touched :focus{outline:none}.lyr-top>.join.join{margin-left:0}.lyr-top>.join.join.first{margin-left:var(--gx)}.on-phone ::-webkit-scrollbar{display:none}.tx-r{margin-right:var(--gx)}.tx-l{margin-left:var(--gx)}').nodes)
  root.walkDecls('scrollbar-width', d => {
    const thin = d.value === 'thin', at = d.parent, to = at.selectors.map(s => s.replace(/^\*$/, '') + '::-webkit-scrollbar')
    at.after(thin ? postcss.parse(`${to}{width:8px;height:8px;background:none}${to.map(s => s + '-thumb')}{background:var(--fill-more);border-radius:4px}`).nodes : postcss.parse(`${to}{display:none}`).nodes)
    d.remove()
  })
  root.walkDecls(d => {
    d.value = noEnv(d.value).replace(/(\d)(?:dvh|svh|lvh)\b/g, '$1vh')
    if (d.prop === 'inset') { const v = d.value.split(/\s+(?![^(]*\))/); d.replaceWith(...['top', 'right', 'bottom', 'left'].map((prop, i) => ({ prop, value: v[i] ?? v[i - 2] ?? v[0] }))); return }
    if (['appearance', 'mask-image'].includes(d.prop) || d.prop === 'background-clip' && d.value === 'text') d.prop = '-webkit-' + d.prop
    if (d.prop === 'cursor' && /^grab/.test(d.value)) d.value = '-webkit-' + d.value
    if (d.prop === 'font-weight' && d.value === '650') d.value = '600'
    if (d.prop === 'overflow' && d.value.includes(' ')) { const [x, y] = d.value.split(' '); d.replaceWith({ prop: 'overflow-x', value: x }, { prop: 'overflow-y', value: y }); return }
    // A colour that goes from here to there.
    if (/gradient\(/.test(d.value)) d.value = d.value.replace(/((?:rgba?|var)\([^()]*\)|#[\da-f]+|\b(?:transparent|white|black))\s+([\d.]+(?:%|px)?)\s+([\d.]+(?:%|px)?)(?=\s*[,)])/gi, '$1 $2, $1 $3')
    if (d.value === 'space-evenly') d.value = 'space-around'
    // In two words since Chrome 59.
    if (/^place-(items|content|self)$/.test(d.prop)) { const [y, x = y] = d.value.split(/\s+/), what = d.prop.slice(6); d.replaceWith({ prop: 'align-' + what, value: y }, { prop: 'justify-' + what, value: x }); return }
    if (d.prop === 'gap' || d.prop === 'row-gap' || d.prop === 'column-gap') d.prop = 'grid-' + d.prop
    if (d.prop === 'overflow-wrap' && d.value === 'anywhere') { d.prop = 'word-break'; d.value = 'break-word' }
    if (d.prop === 'aspect-ratio') { d.prop = '--ratio'; tell('ratio', d.parent.selector, d.value) }
    // Nothing is blurred behind these.
    d.value = d.value.replace(/color-mix\(in srgb, var\(--bg-(surface|sidebar)\) (\d+)%, transparent\)/g, (all, what, n) => `color-mix(in srgb, var(--bg-${what}) ${d.parent.selector.includes('pictured') ? n : 97}%, transparent)`)
    d.value = eachSum(d.value, sum => {
      if (!/%/.test(sum) || sum.startsWith('color-mix')) return kept(sum)
      const [a, b] = parts(sum.slice(sum.indexOf('(') + 1, -1)), [much, less] = a.endsWith('%') ? [a, b] : [b, a], plain = eachSum(less, kept)
      tell('share', d.parent.selector.slice(0, 60), d.prop, sum)
      if (sum.startsWith('min(') && d.prop === 'width') { d.after({ prop: 'max-width', value: much }); return plain }
      return plain
    })
  })
  return esbuild(root.toString(), 'css')
}
page = page.replace(/<style>([\s\S]*?)<\/style>/, (_, css) => `<style>${styles(css)}</style>`)

// ---- Boxes with a gap of their own, written in the page.
page = page.replaceAll('display:grid;place-items:center"', 'display:flex;align-items:center;justify-content:center"')
const gaps = new Set()
page = page.replace(/style="([^"]*display:flex[^"]*?);gap:(\d+)px([^"]*)"/g, (_, a, n, b) => { const g = n + (/flex-wrap:wrap/.test(a + b) ? 'w' : ''); gaps.add(g); return `data-g="${g}" style="${a}${b}"` })
page = page.replace('<style>', () => '<style>' + [...gaps].map(g => { const n = parseInt(g); return `[data-g="${g}"]{--gx:${n}px}` + (g === n + 'w' ? `[data-g="${g}"]>*{margin:${n / 2}px ${n}px ${n / 2}px 0}[data-g="${g}"]>:last-child{margin-right:0}` : `[data-g="${g}"]>*+*{margin-left:${n}px}`) }).join(''))
page = page.replaceAll('aspect-ratio:${', '--ratio:${')
page = must(page, "bar.matches(':hover, :has(:focus-visible)')", "bar.matches(':hover')")

// ---- Scripts.
const from = page.indexOf('<script>'), to = page.lastIndexOf('</script>')
// Kinds of letters in a pattern are written out.
const kinds = new Map()
const kind = name => {
  if (!kinds.has(name)) {
    const is = new RegExp(`\\p{${name}}`, 'u'), sign = c => c < 0x10000 ? '\\u' + c.toString(16).padStart(4, '0') : `\\u{${c.toString(16)}}`
    let out = '', first = -1
    for (let c = 0; c <= 0x32000; c++) {
      const yes = c < 0x32000 && !(c >= 0xd800 && c < 0xe000) && is.test(String.fromCodePoint(c))
      if (yes && first < 0) first = c
      if (!yes && first >= 0) { out += first === c - 1 ? sign(first) : sign(first) + '-' + sign(c - 1); first = -1 }
    }
    kinds.set(name, out)
  }
  return kinds.get(name)
}
const code = must(must(page.slice(from + 8, to), '{}]*)(.*?)([^', '{}]*)([^]*?)([^'), '{}]*)$/su', '{}]*)$/u')
  .replace(/(\/?)\\p\{([\w=]+)\}/g, (_, alone, name) => alone ? `/[${kind(name)}]` : kind(name))
// esbuild only sees the script, not handlers in the HTML or the markup generated by that script.
// Parse complete HTML handlers without running them and check for unsupported operators in templates too.
function checkInline(markup, target) {
  const start = markup.indexOf('<script>'), end = markup.lastIndexOf('</script>')
  for (const m of markup.matchAll(/\s(on[a-z]+)\s*=\s*(["'])([\s\S]*?)\2/gi)) {
    const body = m[3].replaceAll('&quot;', '"').replaceAll('&#39;', "'").replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&')
    try {
      if (target === 'chrome58' && /\?\.|\?\?|&&=|\|\|=/.test(body)) throw Error('move this handler into a script')
      if (start < 0 || m.index < start || m.index > end) new Function('event', body)
    } catch (err) { throw Error(`${target} inline ${m[1]}: ${err.message}: ${body.slice(0, 160)}`) }
  }
}
const filled = text => text.replace('/*SUMS*/[]', () => JSON.stringify(sums)).replace('/*HAS*/[]', () => JSON.stringify(marks))
const help = filled(read('old.js'))
page = page.slice(0, from) + '<script>' + esbuild(help, 'js') + '</script><script>' + esbuild(code, 'js') + page.slice(to)
tell(sums, marks)
const odd = page.match(/new RegExp\("(?:[^"\\]|\\.)*","[a-z]*"\)/); if (odd) throw Error('a pattern the old ones do not know: ' + odd[0])
checkInline(page, 'chrome58')
if (process.env.OLD_HTML) writeFileSync(process.env.OLD_HTML, page)
writeFileSync(new URL('../src/old.html.gz', here), gzipSync(page, { level: 9 }))

// ---- The page for Safari before 16.4. It has flexible boxes with gaps, `min()` and blurred glass; it lacks mixed
// colours, `:has`, boxes that ask for their own width, and below 15.4 `dvh`, dialogs and masks without a prefix.
sums.length = marks.length = 0
function midStyles(css) {
  const root = postcss.parse(css), narrow = []
  root.walkComments(c => c.remove())
  root.walkAtRules(at => {
    if (at.name === 'supports' && at.params.includes('color-mix')) at.replaceWith(at.nodes)
    else if (at.name === 'container') { narrow.push(at.params); at.walkRules(rule => { rule.selectors = rule.selectors.map(s => '.tight ' + s) }); at.replaceWith(at.nodes) }
  })
  if (narrow.join() !== '(max-width: 250px)') throw Error('mid.html knows one box that asks for its width: ' + narrow)
  root.walkRules(rule => {
    if (rule.parent.type === 'atrule' && /keyframes/.test(rule.parent.name)) return
    rule.selectors = rule.selectors.map(marked)
    // Unknown below 15.4, where it would take the others along.
    const seen = rule.selectors.filter(s => s.includes(':focus-visible')), rest = rule.selectors.filter(s => !seen.includes(s))
    if (seen.length && rest.length) { rule.after(rule.clone({ selectors: seen })); rule.selectors = rest }
  })
  root.walkDecls(d => {
    d.value = d.value.replace(/([\d.]+)(?:dvh|svh|lvh)\b/g, 'calc(var(--vh, 1vh) * $1)')
    d.value = d.value.includes('color-mix(') ? eachSum(d.value, sum => sum.startsWith('color-mix(') ? kept(sum) : sum.replace(/color-mix\((?:[^()]|\([^()]*\))*\)/g, kept)) : d.value
    if (d.prop === 'scrollbar-width' && d.value === 'none') d.parent.after(postcss.rule({ selectors: d.parent.selectors.map(s => s.replace(/^\*$/, '') + '::-webkit-scrollbar'), nodes: [postcss.decl({ prop: 'display', value: 'none' })] }))
    if (['mask-image', 'user-select', 'backdrop-filter'].includes(d.prop) && !d.parent.nodes.some(o => o.prop === '-webkit-' + d.prop)) d.before({ prop: '-webkit-' + d.prop, value: d.value })
  })
  return esbuild(root.toString(), 'css', 'safari15')
}
let mid = plain.replace(/<style>([\s\S]*?)<\/style>/, (_, css) => `<style>${midStyles(css)}</style>`)
mid = must(mid, "bar.matches(':hover, :has(:focus-visible)')", "bar.matches(':hover')")
const start = mid.indexOf('<script>'), end = mid.lastIndexOf('</script>')
const less = filled(read('old.js').replace(/\/\*CAR\*\/[\s\S]*?\/\*END\*\//g, '')).replace('/*MORE*/', () => "for (const el of document.querySelectorAll('.lcd')) { const on = el.clientWidth > 0 && el.clientWidth <= 250; if (on !== el.classList.contains('tight')) el.classList.toggle('tight', on) }")
mid = mid.slice(0, start) + '<script>' + esbuild(less + read('mid.js'), 'js', 'safari15') + '</script><script>' + esbuild(mid.slice(start + 8, end), 'js', 'safari15') + mid.slice(end)
checkInline(mid, 'safari15')
if (process.env.OLD_HTML) writeFileSync(process.env.OLD_HTML.replace(/(\.\w+)$/, '-mid$1'), mid)
writeFileSync(new URL('../src/mid.html.gz', here), gzipSync(mid, { level: 9 }))
writeFileSync(new URL('../src/old.mark', here), mark)
console.log(`mid ${mid.length} characters, ${gzipSync(mid, { level: 9 }).length} bytes packed`)
console.log(`${page.length} characters, ${gzipSync(page, { level: 9 }).length} bytes packed, page ${mark}`)
