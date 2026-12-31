// Everything can be changed by a plugin: pages and entries of its own, every command, and every named thing of
// the interface. The lists of commands and of things are found here, not written down, so new ones count too.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-ui-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const music = join(root, 'music')
await mkdir(join(root, 'plugins')); await mkdir(music)
const wav = Buffer.alloc(44 + 44100 * 2 * 60)
wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
wav.writeUInt32LE(44100, 24); wav.writeUInt32LE(88200, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40)
await writeFile(join(music, '一 - 甲.wav'), wav); await writeFile(join(music, '一 - 甲.lrc'), '[00:01.00]第一句\n[00:20.00]第二句')
await writeFile(join(music, '二 - 乙.wav'), wav)

const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins'), music], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
let browser
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(web + '/api/snapshot')).json()
  const give = async body => { const r = await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }), t = await r.text(); try { return JSON.parse(t) } catch { return { ok: false, error: t } } }
  const cmd = async (cmd, args = {}) => { const r = await give({ cmd, ...args }); assert.equal(r.ok, true, cmd + ': ' + r.error); return r }
  const until = async (what, test, seconds = 12) => {
    let s
    for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(60)) if (await test(s = await state())) return s
    assert.fail(what + ': ' + s.status_message + ' ' + JSON.stringify(s.scripts) + JSON.stringify(s.ui).slice(0, 1500))
  }
  await cmd('create-user-plugin', { group_id: 'integration', slug: 'ui', name: '界面' })
  const ID = 'user.integration.ui'
  let count = 0
  const plugin = async code => {
    const mark = 'ready ' + ++count
    await cmd('save-user-plugin', { relative_path: 'scripts/ui.js', content: code + `\nconsole.log('${mark}')` })
    return until('script', s => { const one = s.scripts.find(x => x.id === ID); assert.ok(one?.state !== 'failed', one?.error); return one?.log.includes(mark) })
  }

  // ---- Pages, entries, controls ----
  let s = await plugin(`
    let name = 'A', step = 500
    lx.page({ id: 'mine', name: '我的工具', icon: '收藏', at: '左下角', after: '设置', note: '示例', pages: [
      { id: 'main', name: '常用', show: () => ['文字', { name: '步长', choice: [[250, '四分之一'], [500, '一半']], value: step, do: v => { step = v; return typeof v + v } },
        { name: '名字', input: name, do: v => { name = v } }, { name: '音量', slider: [0, 100, 5], value: 30, do: { cmd: 'set-volume', volume: '$value' } }, { name: '里面', page: 'deep', args: { a: 1 } }, { buttons: [{ name: '打开', do: () => ({ page: 'deep', args: { a: 2 } }) }] }] },
      { id: 'web', name: '网页', show: () => ({ html: '<p id=a></p><script>lx.on(d=>{document.getElementById("a").textContent=d;lx.send("got "+d)})</' + 'script>', data: name, do: v => { lx.emit('html', v); return '' } }) }] })
    lx.page({ id: 'deep', name: '里面', at: false, show: args => { if (args.a === 9) throw new Error('坏了'); return '参数 ' + args.a } })
    lx.add('歌曲菜单', { name: '记下来', do: (_, about) => '记下 ' + about.song.name })
    lx.on('html', v => console.log(v))
    lx.style('body { background: url(https://example.com/a.png) }')`)
  assert.deepEqual(s.ui.entries.map(e => [e.at, e.name, e.after]), [['左下角', '我的工具', '设置'], ['歌曲菜单', '记下来', '']])
  await until('addresses in looks are refused', s => s.ui.styles.length === 0 && s.scripts.find(x => x.id === ID).log.some(l => l.includes('lx.style')))
  const ui = action => cmd('ui', { action })
  const page = async (id, args = {}) => { await ui({ op: 'look', page: `${ID}/${id}`, args }); const s = await until(id, s => s.ui.pages.some(p => p.id === `${ID}/${id}` && JSON.stringify(p.args) === JSON.stringify(args) && !p.loading)); return s.ui.pages.find(p => p.id === `${ID}/${id}` && JSON.stringify(p.args) === JSON.stringify(args)) }
  let p = await page('mine')
  assert.deepEqual(p.tabs, [[ID + '/main', '常用'], [ID + '/web', '网页']])
  p = await page('main')
  assert.deepEqual([p.name, p.blocks.map(b => b.kind)], ['我的工具', ['text', 'row', 'row', 'row', 'row', 'buttons']])
  const press = (act, value, more = {}) => ui({ op: 'press', run: act.run, value, ...more })
  await press(p.blocks[1].controls[0].act, '250')
  await until('a number stays a number', s => s.status_message === 'number250' && s.ui.pages.find(x => x.id === ID + '/main').blocks[1].controls[0].value === '250')
  await press((await page('main')).blocks[3].controls[0].act, 45)
  await until('a command with the value', s => s.playback.volume === 45)
  const go = (await state()).ui.go
  await press((await page('main')).blocks[5].controls[0].act, null)
  s = await until('opens a page', s => s.ui.go > go)
  assert.deepEqual([s.ui.go_to.page, s.ui.go_to.args], [ID + '/deep', { a: 2 }])
  assert.equal((await page('deep', { a: 2 })).blocks[0].name, '参数 2')
  assert.match((await page('deep', { a: 9 })).error, /坏了/)
  const song = s.tracks[0]
  await press(s.ui.entries[1].act, null, { tracks: [song.id] })
  await until('a song menu knows its song', s => s.status_message === '记下 ' + song.title)
  assert.match((await give({ cmd: 'ui', action: { op: 'press', run: 'nobody#1' } })).error, /没有运行/)
  console.log('pages, entries and controls')

  // ---- Every command ----
  // The names are read from the source of the player; what a command needs is learnt from its complaints.
  const source = (await readFile(new URL('./crates/lx-contract/src/lib.rs', import.meta.url), 'utf8')).match(/pub enum KernelCommand \{([^]*?)\n\}/)[1]
  const kebab = n => n.replace(/(?<!^)[A-Z]/g, c => '-' + c).toLowerCase()
  // Two with a password in them are not written down anywhere and so can come from the player alone.
  const names = [...source.replace(/#\[serde\(skip\)\]\s*\w+[^\n]*/g, '').matchAll(/^ {4}([A-Z]\w*)/gm)].map(m => kebab(m[1]))
  assert.ok(names.length > 80, String(names.length))
  // For the user alone: what plugins may do.
  const ALONE = ['save-user-plugin', 'create-user-plugin', 'remove-user-plugin', 'toggle-plugin', 'activate-plugin', 'reload-user-plugins', 'fork-plugin-for-edit', 'reset-plugin-override', 'reveal-plugin', 'allow-program', 'script', 'ui', 'apply-preset']
  assert.deepEqual(ALONE.filter(n => !names.includes(n)), [])
  const open = names.filter(n => !ALONE.includes(n))
  await plugin(`const got = new Set()
    for (const name of ${JSON.stringify(open)}) lx.command(name, () => { got.add(name); return '' })
    for (const name of ${JSON.stringify(ALONE)}) lx.command(name, () => 0)
    lx.page({ id: 'got', name: '接管', at: false, show: () => [...got].join() })`)
  const fit = async (name, turn = 0) => {
    let ops = []
    const body = { cmd: name }, plain = r => String(r.error || '').replace(/ at line.*/, '')
    const fields = () => [body.action, body].filter(o => o && typeof o === 'object').flatMap(o => Object.keys(o).filter(k => !['cmd', 'op'].includes(k) && typeof o[k] !== 'object').map(k => [o, k]))
    const next = why => turn + 1 < ops.length ? fit(name, turn + 1) : why
    for (let i = 0; i < 25; i++) {
      const r = await give(body), e = plain(r)
      if (r.ok) return ''
      let m = e.match(/missing field `(\w+)`/)
      if (m) {
        if (m[1] === 'action') body.action = {}
        else if (m[1] === 'op') body.action.op = '?'
        else (typeof body.action === 'object' ? body.action : body)[m[1]] = 'x'
        continue
      }
      m = e.match(/unknown variant `(.*?)`, expected (?:one of )?`([\w-]+)`/)
      if (m) { if (body.action?.op === m[1]) { ops = [...e.split('expected')[1].matchAll(/`([\w-]+)`/g)].map(m => m[1]); body.action.op = ops[turn] } else for (const [o, k] of fields()) if (o[k] === m[1]) o[k] = m[2]; continue }
      if (/invalid type: map, expected a string/.test(e) && body.action) { body.action = 'x'; continue }
      // Which field it was is not said: the one with which the complaint goes away or becomes another.
      let better = false
      find: for (const [o, k] of fields()) for (const guess of ['1', 1, false, [], {}]) {
        const old = o[k]; o[k] = guess
        const now = await give(body)
        if (now.ok || plain(now) !== e && !/invalid type/.test(plain(now)) || plain(now) !== e && /invalid type: string/.test(plain(now))) { better = true; break find }
        o[k] = old
      }
      if (!better) return next(e + ' ' + JSON.stringify(body))
    }
    return next('no fitting arguments: ' + JSON.stringify(body))
  }
  const why = Object.fromEntries(await Promise.all(open.map(async name => [name, await fit(name)])))
  await sleep(500)
  const got = (await page('got')).blocks[0].name.split(',')
  assert.deepEqual(open.filter(n => !got.includes(n)).map(n => `${n}: ${why[n]}`), [], 'commands that no plugin can take over')
  const log = (await state()).scripts.find(x => x.id === ID).log.join('\n')
  assert.deepEqual(ALONE.filter(n => !log.includes(`「${n}」只归用户自己`)), [], 'commands of the user alone')
  console.log(open.length, 'commands can be taken over,', ALONE.length, 'belong to the user')

  // ---- Everything on the pages ----
  const chrome = [process.env.LX_BROWSER, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].find(p => p && existsSync(p))
  if (!chrome) console.log('skipped: the interface needs a browser')
  else {
    await plugin('')
    await cmd('play-track', { track_id: (await state()).tracks[0].id }); await cmd('toggle-play')
    browser = spawn(chrome, ['--headless=new', '--use-mock-keychain', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${join(root, 'browser')}`, '--window-size=1500,900', '--no-first-run', 'about:blank'], { windowsHide: true })
    const at = await new Promise((done, fail) => { let t = ''; browser.stderr.on('data', d => { t += d; const m = t.match(/ws:\/\/[^\s/]+/); if (m) done(m[0].replace('ws', 'http')) }); setTimeout(() => fail(Error('no browser')), 15000).unref() })
    const tab = (await (await fetch(at + '/json/list')).json()).find(t => t.type === 'page')
    const socket = new WebSocket(tab.webSocketDebuggerUrl); await once(socket, 'open')
    let id = 0; const waits = new Map(), broken = []
    socket.onmessage = e => { const m = JSON.parse(e.data); waits.get(m.id)?.(m); if (m.method === 'Runtime.exceptionThrown') broken.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text) }
    const call = (method, params = {}) => new Promise(r => { waits.set(++id, r); socket.send(JSON.stringify({ id, method, params })) })
    const run = async code => { const r = (await call('Runtime.evaluate', { expression: `(async()=>{${code}})()`, awaitPromise: true, returnByValue: true })).result; assert.ok(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value }
    await call('Runtime.enable'); await call('Page.enable'); await call('Page.navigate', { url: web }); await sleep(1500)
    // Goes over all pages and all parts of the settings, and gives what can be seen there: its name and where it stands.
    const all = async () => run(`
      const seen = {}, wait = ms => new Promise(r => setTimeout(r, ms))
      await load()
      for (const [p, tab] of [...['home','songlist','charts','shelf','library','search','accounts','downloads','effects','recognize','sync','sources','lyrics'].map(p => [p]), ...['play','lyrics','desktop','look','download','keys','link','general'].map(t => ['settings', t])]) {
        setPage(p); if (tab) settingsTab = tab; render(); await wait(120); render()
        const list = Own.all(), rest = new Set(), at = document.createTreeWalker(document.body, 5, { acceptNode: n => n.nodeType === 1 && (n.matches('script, style, option, dialog, #toast, #jobs, [data-raw], .lyr-lines, .track-row, .hot-row, .pill-btn[data-id], .p-tile[data-cmd*=open-songlist], [data-page=plugins], [data-cmd*=more]') || !n.getClientRects().length) ? 2 : 1 })
        // Whatever else is there to read or to press, found without the help of the program.
        for (let n = at.nextNode(); n; n = at.nextNode()) {
          if (n.nodeType === 3) { if (/[\\p{L}\\p{N}]/u.test(n.data)) rest.add('text ' + n.parentElement.tagName + '.' + n.parentElement.className + ' ' + n.data.trim().slice(0, 30)) }
          else if (n.matches('button, input, select, textarea, a, [onclick], [data-cmd]')) rest.add('control ' + n.outerHTML.slice(0, 120))
        }
        seen[p + (tab ? ' ' + tab : '')] = Object.assign(list, { rest: [...rest] })
      }
      return { seen, rest: Object.fromEntries(Object.entries(seen).map(([k, v]) => [k, v.rest])) }`)
    // The first time some pages still wait for what the platforms say.
    await all()
    // The search for a new version and the words searched for most come when they come: what is compared below has to be there by then.
    for (const end = Date.now() + 60000; await run(`await load(); return snap.update.state === 'checking' || !!snap.search.hot_loading`) && Date.now() < end;) await sleep(500)
    await sleep(1500)
    const before = (await all()).seen
    const things = Object.values(before).flat()
    assert.ok(new Set(things.map(t => t.name)).size > 150, String(things.length))
    const nameless = things.filter(t => !t.name).map(t => t.html)
    assert.deepEqual([...new Set(nameless)], [], 'things without a name cannot be changed')
    const words = [...new Set(things.map(t => t.name))]
    // Hidden, one and all. What was hidden with something around it is fine too.
    await plugin(`for (const what of ${JSON.stringify(words)}) lx.change(what.replace(/[›>]/g, '*'), { hide: true })`)
    const now = await all(), rest = Object.entries(now.rest).flatMap(([p, list]) => list.map(t => p + ': ' + t))
    const left = Object.entries(now.seen).flatMap(([p, list]) => list.filter(t => t.name !== '插件中心' && words.includes(t.name)).map(t => p + ': ' + t.name))
    assert.deepEqual([...new Set(left)], [], 'things that cannot be hidden')
    assert.deepEqual(rest, [], 'things the program does not know as changeable')
    // Another name for everything.
    await plugin(`for (const what of ${JSON.stringify(words)}) lx.change(what.replace(/[›>]/g, '*'), { name: '新' + what })`)
    const old = Object.entries((await all()).seen).flatMap(([p, list]) => list.filter(t => words.includes(t.name) && !t.shown.startsWith('新')).map(t => p + ': ' + t.name + ' = ' + t.shown))
    assert.deepEqual([...new Set(old)], [], 'things that cannot be renamed')
    // And back again, as if nothing had been, however often the page was drawn meanwhile.
    await run(`setPage('settings'); for (let i = 0; i < 80; i++) { render(); await new Promise(r => setTimeout(r)) }`)
    await plugin('')
    const after = (await all()).seen
    const same = list => [...new Set(list.map(t => t.name))].sort()
    // What comes from the platforms changes by itself.
    for (const p of Object.keys(before)) if (!['songlist', 'charts', 'search', 'home'].includes(p)) assert.deepEqual(same(after[p]), same(before[p]), p + ' is as before')
    console.log(words.length, 'things of the interface can be hidden and renamed')

    // Another control sets the same thing, though the plugin names the place where it was before; entries in the settings; an own page in the browser.
    await plugin(`lx.change('设置 › 外观 › 歌词页字号', { choice: [[80, '小'], [140, '大']] })
      lx.add('设置 › 播放 › 播放', { name: '插件的开关', switch: true, do: v => { console.log('switch ' + v) } })
      lx.change('command:next-track', { do: () => { console.log('mine') } })
      let n = 1
      lx.page({ id: 'web', name: '网页', at: '侧栏', icon: 'M3 5h18v14H3zM10 9v6l5-3z', show: () => ({
        html: '<button style="width:100%;height:100vh">全屏</button><script>lx.on(d=>lx.send("got "+d));document.querySelector("button").onclick=()=>document.fullscreenElement?document.exitFullscreen():document.body.requestFullscreen()</' + 'script>',
        data: n, do: v => { console.log(v); if (n < 2) { n++; lx.refresh() } }
      }) })`)
    const heard = text => until(text, s => s.scripts.find(x => x.id === ID).log.includes(text))
    await run(`await load(); setPage('settings'); settingsTab = 'lyrics'; render(); let pick; for (let i = 0; i < 50 && !pick; i++) { pick = [...document.querySelectorAll('.s-row')].find(r => r.textContent.includes('歌词页字号'))?.querySelector('[data-own] select'); if (!pick) { await new Promise(done => setTimeout(done, 100)); await load(); render() } } pick.value = '140'; pick.dispatchEvent(new Event('change', { bubbles: true }))`)
    await until('the new control sets the old thing', s => s.options.lyric_size === 140)
    await run(`setPage('settings'); settingsTab = 'play'; render(); const row = [...document.querySelectorAll('[data-own-entry]')].find(r => r.textContent.includes('插件的开关')); if (row.closest('.s-card').previousElementSibling.textContent.trim() !== '播放') throw Error('in the wrong group'); row.querySelector('input').click()`)
    await heard('switch false')
    const sidebarIcon = await run(`const row = document.querySelector('[data-own-act*="/web"]')
      const svg = row.querySelector('.nav-left svg')
      row.click()
      return ['width', 'height', 'stroke', 'stroke-width', 'fill'].map(k => svg.getAttribute(k))`)
    assert.deepEqual(sidebarIcon, ['17', '17', 'var(--accent)', '1.7', 'none'])
    await heard('got 1'); await heard('got 2')
    // Use a detached stage to exercise pending states without replacing the live video.
    const loading = await run(`const box = document.createElement('div'), saved = snap.ui.pages, original = page
      const id = page.slice(4), pending = { id, args: {}, loading: true, blocks: [], tabs: [] }
      try {
        snap.ui.pages = []
        Own.draw(box)
        const first = box.querySelector('[role=status] .own-ghost')
        snap.ui.pages = [pending]
        Own.draw(box)
        const stable = first && first === box.querySelector('.own-ghost')
        pending.blocks = [{ kind: 'text', name: 'retained' }]
        Own.draw(box)
        const retained = !box.querySelector('.own-wait') && box.textContent.includes('retained')
        pending.blocks = []; pending.error = 'failure'
        Own.draw(box)
        const failed = !box.querySelector('.own-wait') && box.textContent.includes('failure')
        page = original + '-detail'
        Own.draw(box)
        const pulse = box.querySelectorAll('.own-pulse i').length
        pending.tabs = [[id, 'A'], [page.slice(4), 'B']]
        Own.draw(box)
        return [stable, retained, failed, pulse, box.querySelector('.own-tabs .on')?.textContent]
      } finally { page = original; snap.ui.pages = saved }`)
    assert.deepEqual(loading, [true, true, true, 5, 'B'])
    console.log('plugin loading: stable grid, existing content, errors, detail, tab selection')
    const marketRanks = await run(`const saved = marketOrder, prev = hubText, scope = marketShow
      try {
        hubText = ''; marketShow = 'all'
        const items = [[30,1,'07'],[14,10,'08'],[null,null,'09']].map(([downloads,downloads_7d,day],i)=>({
          downloads,downloads_7d,updated:'2026-01-'+day,id:'demo'+i,name:'demo'+i,kind:'功能',size:1000,programs:[],installed:''
        }))
        const s = {...snap, market:{...snap.market,state:'ready',items,local_stats:false}}
        return ['downloads_7d','downloads','updated'].map(key=>{
          marketOrder=key
          const box=document.createElement('div');box.innerHTML=marketPage(s)
          return [[...box.querySelectorAll('.p-head strong')].slice(0,3).map(e=>e.textContent),box.querySelectorAll('.market-rank').length]
        })
      } finally { marketOrder = saved; hubText = prev; marketShow = scope }`)
    assert.deepEqual(marketRanks, [[['demo1','demo0','demo2'],2],[['demo0','demo1','demo2'],2],[['demo2','demo1','demo0'],0]])
    console.log('market order: weekly downloads, lifetime downloads, date and missing counts')
    const frame = await run(`const f = document.querySelector('.own-frame iframe'); return [f.getAttribute('sandbox'), f.srcdoc.includes("default-src 'none'"), f.contentDocument === null]`)
    assert.deepEqual(frame, ['allow-scripts', true, true])
    // A real user gesture, from inside the sandbox. The lyrics renderer must not cancel it.
    await call('Page.bringToFront')
    await call('Emulation.setFocusEmulationEnabled', { enabled: true })
    const clickFrame = async () => {
      await sleep(500)
      const [x, y] = await run(`const f = document.querySelector('.own-frame iframe'), r = f.getBoundingClientRect()
        const x = r.left + r.width/2, y = r.top + r.height/2
        if (document.elementFromPoint(x,y) !== f) throw Error('iframe covered by ' + document.elementFromPoint(x,y)?.outerHTML.slice(0,150))
        return [x, y]`)
      await call('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y })
      for (const type of ['mousePressed', 'mouseReleased']) await call('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 })
    }
    await clickFrame()
    await until('plugin enters fullscreen', () => run(`return document.fullscreenElement === document.querySelector('.own-frame iframe') && !!document.fullscreenElement`))
    await run('await load(); render(); fullDraw()')
    await sleep(750)
    assert.equal(await run(`const f = document.fullscreenElement; return !!f && f.matches('.own-frame iframe') && f.clientWidth === innerWidth && f.clientHeight === innerHeight && !full.on && fullBar().hidden`), true)
    await clickFrame()
    await until('plugin exits fullscreen', () => run('return !document.fullscreenElement'))
    console.log('sandboxed plugin fullscreen: enter, redraw, fill viewport, exit')
    assert.deepEqual(broken, [], 'errors of the page')
    console.log('controls, groups and own pages in the browser')
  }

  // ---- What a new plugin can begin with ----
  const starters = (await readFile(new URL('./crates/lx-contract/assets/starters.tsv', import.meta.url), 'utf8')).trimEnd().split('\n').map(l => l.split('\t')[0])
  for (const starter of starters) await cmd('create-user-plugin', { group_id: 'integration', slug: 'from-' + starter, name: `它's "${starter}"`, starter })
  s = await until('the starters run', s => starters.every(x => s.scripts.find(p => p.id === 'user.integration.from-' + x)?.state === 'running') && s.playback_modes.includes(`它's "mode"`) && s.charts.some(c => c.name === '新歌榜'))
  const started = Object.fromEntries(starters.map(x => [x, s.scripts.find(p => p.id === 'user.integration.from-' + x)]))
  for (const [x, p] of Object.entries(started)) assert.deepEqual(p.log.filter(l => /没有|出错|rror/.test(l)), [], x)
  assert.ok(s.ui.entries.some(e => e.name === `它's "page"`))
  for (const [x, what] of [['page', /新页面/], ['shelf', /新页面 2/], ['change', /改动界面/], ['platform', /新平台/], ['mode', /新播放模式/], ['command', /接管操作 2/]]) assert.match(started[x].does, what)
  // The library of content: looking for something, more of it, everything about one, and episodes the player can take.
  const SHELF = 'user.integration.from-shelf', seen = async (id, args, test) => { await ui({ op: 'look', page: `${SHELF}/${id}`, args }); const s = await until(id, s => s.ui.pages.some(p => p.id === `${SHELF}/${id}` && !p.loading && !p.error && p.blocks.length && test(p))); return s.ui.pages.find(p => p.id === `${SHELF}/${id}` && test(p)) }
  const tiles = p => p.blocks.find(b => b.kind === 'tiles')?.items.length || 0
  p = await seen('main', {}, p => tiles(p) === 12)
  await press(p.blocks.at(-1).controls[0].act, null); p = await seen('main', {}, p => tiles(p) === 24)
  await press(p.blocks.at(-1).controls[0].act, null); p = await seen('main', {}, p => tiles(p) === 30 && p.blocks.at(-1).kind === 'tiles')
  await press(p.blocks[0].controls[0].act, ' 示例节目 7 '); p = await seen('main', {}, p => tiles(p) === 1)
  const { page: deep, args: about } = p.blocks[1].items[0].act; assert.equal(deep, SHELF + '/one')
  p = await seen('one', about, p => p.args.id === '7')
  assert.deepEqual([p.blocks.find(b => b.kind === 'songs').songs.length, p.blocks.at(-1).items.length, p.blocks.at(-1).name], [24, 14, '人物 14'])
  await ui({ op: 'songs', title: '示例节目 7', songs: p.blocks.find(b => b.kind === 'songs').songs })
  await until('the episodes are songs of the player', s => s.tracks.length === 24 && s.tracks[1].title === '第 2 集')
  for (const x of starters) await cmd('remove-user-plugin', { plugin_id: 'user.integration.from-' + x })
  console.log(starters.length, 'beginnings for new plugins')

  // ---- The examples of PLUGINS.zh-CN.md ----
  const doc = await readFile(new URL('./PLUGINS.zh-CN.md', import.meta.url), 'utf8')
  const examples = [...doc.slice(doc.indexOf('## 加页面、按钮和菜单')).matchAll(/```js\n([^]*?)```/g)].map(m => m[1])
  assert.ok(examples.length >= 7)
  await plugin(`const errors = e => console.log('wrong: ' + e.message);\n` + examples.map(c => `(async () => {${c}})().catch(errors)`).join('\n;'))
  s = await until('the examples work', s => s.playback_modes.includes('隔一首') && s.charts.some(c => c.name === '新歌榜') && s.ui.entries.length === 5)
  assert.deepEqual(s.scripts.find(x => x.id === ID).log.filter(l => /wrong|没有/.test(l) && !l.includes('programs/tool.exe')), [])
  assert.deepEqual(s.ui.entries.map(e => e.name), ['我的工具', '复制歌名', '随便听听', '我的开关', '看视频'])
  assert.equal(s.ui.changes.length, 6)
  for (const name of ['复制歌名', '随便听听']) {
    const e = s.ui.entries.find(e => e.name === name)
    await press(e.act, null, { tracks: [song.id] })
    await sleep(400); assert.doesNotMatch((await state()).status_message ?? '', /无效|不能|失败/, name)
  }
  assert.equal((await page('tools')).blocks.length, 4)
  console.log(examples.length, 'examples of the documentation work')

  await cmd('toggle-plugin', { plugin_id: ID })
  s = await until('goes with its plugin', s => !s.ui.entries.length && !s.ui.changes.length)
} finally {
  browser?.kill(); child.kill()
  if (child.exitCode === null) await once(child, 'exit')
  if (browser && browser.exitCode === null) await once(browser, 'exit')
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }).catch(() => {})
}
console.log('interface verified')
