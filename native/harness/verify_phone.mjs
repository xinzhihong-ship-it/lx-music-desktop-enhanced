// The page on phones and in cars: which view it takes, that nothing sticks out at the usual sizes, the key that goes
// back, what the app is asked for before it is needed, and settings that a phone has no use for.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-phone-')), music = join(root, 'music')
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
await mkdir(join(root, 'plugins')); await mkdir(music)
const wav = Buffer.alloc(44 + 44100 * 2 * 60)
wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
wav.writeUInt32LE(44100, 24); wav.writeUInt32LE(88200, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40)
await writeFile(join(music, '一首名字特别长长长长长长长长长长长长长长长长长长长长长长的歌 - 甲.wav'), wav)

const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins'), music], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, HOME: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
let browser
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const chrome = [process.env.LX_CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p))
  if (!chrome) { console.log('no browser here, skipped'); process.exitCode = 0 }
  else {
    browser = spawn(chrome, ['--headless=new', '--use-mock-keychain', '--mute-audio', '--autoplay-policy=no-user-gesture-required', '--remote-debugging-port=0', `--user-data-dir=${join(root, 'chrome')}`, 'about:blank'])
    const ws = await new Promise(r => { let t = ''; browser.stderr.on('data', d => { t += d; const m = t.match(/ws:\/\/\S+/); if (m) r(m[0]) }) })
    const tab = (await (await fetch(`http://127.0.0.1:${new URL(ws).port}/json/list`)).json()).find(t => t.type === 'page')
    const wire = new WebSocket(tab.webSocketDebuggerUrl); await once(wire, 'open')
    let id = 0
    const waits = new Map(), broken = []
    const call = (method, params = {}) => new Promise(r => { waits.set(++id, r); wire.send(JSON.stringify({ id, method, params })) })
    wire.onmessage = e => { const m = JSON.parse(e.data); waits.get(m.id)?.(m.result || m.error); if (m.method === 'Runtime.exceptionThrown') broken.push(m.params.exceptionDetails.exception?.description) }
    const run = async code => { const r = await call('Runtime.evaluate', { expression: `(async()=>{${code}})()`, awaitPromise: true, returnByValue: true }); assert.ok(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result?.value }
    const size = (w, h) => call('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: true }).then(() => sleep(250))
    const open = async (agent, w, h, system = 'android', path = '') => {
      await call('Emulation.setUserAgentOverride', { userAgent: 'Mozilla/5.0 (Linux; Android 14) Chrome/130.0.0.0 ' + agent })
      await size(w, h)
      await run('window.leaving=1'); await call('Page.navigate', { url: web + path }); await sleep(300)
      for (let i = 0; i < 60 && !await run('return !window.leaving && typeof snap!=="undefined" && !!snap').catch(() => false); i++) await sleep(100)
      // The player runs here; the page is told that this is a phone. What it asks the app is written down.
      await run(`window.asked=[]; const real=window.fetch; window.fetch=(u,o)=>{ if(String(u).startsWith('/api/window?do=')){ asked.push(String(u).slice(15)); return Promise.resolve(new Response('{"ok":true}')) } return real(u,o) }
        const old=take; take=s=>{ if(s){ s.system='${system}'; s.platform='${system === 'android' ? 'Android' : 'iOS'} App + Web' } return old(s) }; snap=null; shown=undefined`.replace('; shown=undefined', '')
        + `; revision++; const d=await (await real('/api/snapshot')).json(); take(d); applyTheme(); render()`)
      await sleep(200)
    }
    await call('Runtime.enable'); await call('Page.enable')
    await call('Emulation.setTouchEmulationEnabled', { enabled: true }); await call('Emulation.setEmulatedMedia', { features: [{ name: 'hover', value: 'none' }] })
    const look = () => run(`return document.documentElement.className.split(' ').filter(c=>['car','drive','on-phone'].includes(c)).sort().join()`)
    /** Nothing may be wider than the screen, and the keys have to be where a finger finds them. */
    const fits = async name => {
      const r = await run(`const W=innerWidth,H=innerHeight, seen=e=>{const r=e.getBoundingClientRect(),c=getComputedStyle(e);return r.width&&r.height&&c.visibility!=='hidden'&&e.offsetParent!==null?r:null}
        const out=[]; if(document.documentElement.scrollWidth>W+1) out.push('page '+document.documentElement.scrollWidth)
        const play=[...document.querySelectorAll('#playBtn, .now-keys button:nth-child(3)')].map(seen).find(Boolean)
        if(!play||play.right>W+1||play.bottom>H+1||play.left<0||play.width<40) out.push('play '+JSON.stringify(play))
        const tabs=[...document.querySelectorAll('#tabs button')].map(seen).filter(Boolean); if(tabs.length&&(tabs.length!==5||tabs.some(t=>t.right>W+1||t.bottom>H+1||t.top<-1))) out.push('tabs')
        const st=document.getElementById('stage'); if(st.scrollWidth>st.clientWidth+1) out.push('stage '+st.scrollWidth+'>'+st.clientWidth)
        return out`)
      assert.deepEqual(r, [], name)
    }

    await open('LXMusicApp/0.1.0', 390, 844)
    await run(`await sendCmd({cmd:'play-track',track_id:snap.tracks[0].id}); return 1`)
    const PAGES = ['home', 'charts', 'shelf', 'library', 'search', 'settings', 'lyrics', 'effects', 'downloads', 'sync', 'plugins']
    for (const [w, h, agent, want] of [[390, 844, '', 'on-phone'], [320, 568, '', 'on-phone'], [844, 390, '', 'car,on-phone'], [667, 375, '', 'car,on-phone'], [1024, 600, ' LXMusicCar', 'car,drive,on-phone'], [800, 480, ' LXMusicCar', 'car,drive,on-phone'], [1920, 720, ' LXMusicCar', 'car,drive,on-phone'], [1180, 820, '', 'on-phone']]) {
      await open('LXMusicApp/0.1.0' + agent, w, h)
      assert.equal(await look(), want, `${w}×${h}`)
      for (const page of PAGES) { await run(`setPage('${page}')`); await sleep(60); await fits(`${page} at ${w}×${h}`) }
    }
    console.log('views and sizes ok')

    // The first page has its own songs, whatever list was opened. Rows, menus and choosing work there.
    await open('LXMusicApp/0.1.0', 390, 844)
    // Songs of this computer are in no list. Who has nothing else finds them on the first page.
    await run(`setPage('home')`); await sleep(200)
    assert.deepEqual(await run(`return [snap.home.list_id,snap.home.title,snap.home.tracks.length>0,snap.playlists.find(l=>l.id==='native:default').count]`), ['local:all', '本地音乐', true, 0])
    await run(`document.querySelector('.home-part[data-part=songs] .track-row').click()`); await sleep(400)
    assert.equal(await run(`return snap.playback.current_track.id===snap.home.tracks[0].id`), true)
    await run(`await sendCmd(listsCmd('add-files',{list_id:'native:default',paths:[${JSON.stringify(music)}]}))`)
    await run(`await sendCmd({cmd:'open-playlist',playlist_id:'native:history'}); setPage('home')`); await sleep(200)
    const homeRows = () => run(`return [...document.querySelectorAll('.home-part[data-part=songs] .track-row')].length`)
    const songsAt = await run(`return [snap.active_playlist_id,snap.home.list_id,snap.home.tracks.length,document.querySelector('.home-part[data-part=songs] .sec-h2').textContent]`)
    assert.deepEqual([songsAt[0], songsAt[1], songsAt[3], await homeRows()], ['native:history', 'native:default', '试听列表', songsAt[2]]); assert.ok(songsAt[2] > 0)
    await run(`document.querySelector('.home-part[data-part=songs] .track-row').click()`); await sleep(400)
    assert.deepEqual(await run(`return [snap.playback.current_track.id===snap.home.tracks[0].id,snap.active_playlist_id,page]`), [true, 'native:history', 'home'])
    await run(`songMenu([snap.home.tracks[0].id])`); await sleep(150)
    const homeMenu = await run(`return document.querySelector('.menu').innerText`); assert.match(homeMenu, /下一首播放/); assert.match(homeMenu, /从歌单移除/); assert.doesNotMatch(homeMenu, /调整位置|移动到歌单/); await run('phoneBack()')
    await run(`pickSongs(onScreen().map(t=>t.id))`); assert.match(await run(`return document.querySelector('.pick-bar').innerText`), new RegExp('已选 ' + songsAt[2] + ' 首'))
    // Chrome 61 draws what sticks to the lower edge without counting the padding there, see `.stage` in ui.html.
    assert.deepEqual(await run(`phoneEdges(24,0,48,0); document.querySelector('.home-part[data-part=songs]').scrollIntoView(); await new Promise(r=>setTimeout(r,100)); const e=document.querySelector('.pick-bar'), up=Math.min(...[...document.querySelectorAll('.tabs, .topbar')].map(b=>b.getBoundingClientRect().top)), r=[getComputedStyle(document.getElementById('stage')).paddingBottom, e.getBoundingClientRect().bottom<=up, parseFloat(getComputedStyle(e).bottom)>=48]; phoneEdges(0,0,0,0); document.getElementById('stage').scrollTop=0; return r`), ['0px', true, true], 'the bar for chosen songs is free')
    await run('unpick()')
    await run(`document.querySelector('.home-part[data-part=songs] .link-btn').click()`); await sleep(400)
    assert.deepEqual(await run(`return [page,snap.active_playlist_id]`), ['library', 'native:default'])
    console.log('home ok')

    // What the system did not install can be handed to it in another way.
    // Set up again in each step: what the program really tells comes in between.
    const stuck = note => `snap.system='android'; Object.assign(snap.update,{state:'ready',kind:'android',note:'${note}',title:'预览版 900'}); drawJobs([{id:'player-ready',title:'预览版 900 还没有装上',detail:'${note}',percent:0,state:'ask'}]);`
    await run(`setPage('home')`)
    assert.deepEqual(await run(`${stuck('拦下了')} return [...document.querySelectorAll('#jobs .job .btn')].map(b=>b.textContent)`), ['以后再说', '保存安装包', '用系统安装器打开', '重试'])
    assert.ok(await run(`${stuck('拦下了')} const r=document.querySelector('#jobs .job'); return r.scrollWidth<=r.clientWidth+1&&r.getBoundingClientRect().right<=innerWidth`), 'the buttons have room')
    await run(`${stuck('拦下了')} asked.length=0; document.querySelectorAll('#jobs .job .btn')[2].click(); document.querySelectorAll('#jobs .job .btn')[3].click()`); assert.deepEqual(await run(`return asked.filter(a=>/update/.test(a))`), ['open-update', 'install-update'])
    await run(`${stuck('拦下了')} asked.length=0; document.querySelectorAll('#jobs .job .btn')[1].click()`); assert.deepEqual(await run(`return asked.filter(a=>/need|update/.test(a))`), ['need-package'], 'not the right to read music')
    await run(`phoneSays('package',true)`); await sleep(50); assert.deepEqual(await run(`return asked.filter(a=>/update/.test(a))`), ['save-update'])
    assert.deepEqual(await run(`${stuck('')} return [...document.querySelectorAll('#jobs .job .btn')].map(b=>b.textContent)`), ['以后再说', '安装'])
    await run('drawJobs([])')
    console.log('installing ok')

    // A finger on the progress bar: at once, however it is held. Choosers open the player's own list.
    await open('LXMusicApp/0.1.0', 390, 844)
    await run(`page!=='lyrics'&&toggleLyricsStage(); if(!snap.playback.playing) await sendCmd({cmd:'toggle-play'})`); await sleep(400)
    const touch = async (points, hold = 60) => {
      const to = (type, p) => call('Input.dispatchTouchEvent', { type, touchPoints: p ? [{ x: p[0], y: p[1] }] : [] })
      await to('touchStart', points[0]); for (const p of points.slice(1)) { await sleep(16); await to('touchMove', p) }
      await sleep(hold); await to('touchEnd')
    }
    const middle = sel => run(`const r=document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]`)
    const [x, y, w] = await run(`const r=document.querySelector('.now input').getBoundingClientRect();return [r.x,r.y+r.height/2,r.width]`)
    for (const [what, part, points, hold] of [['a tap', .5, [[.5, 0]]], ['another', .2, [[.2, 0]]], ['one that slips', .7, [[.7, 0], [.7, 8], [.7, 16]]], ['a long one', .3, [[.3, 0]], 1400], ['drawn along', .6, [[.1, 0], [.4, 0], [.6, 0]], 1200], ['a little above', .4, [[.4, -13]]]]) {
      await touch(points.map(([a, b]) => [x + w * a, y + b]), hold); await sleep(250)
      const now = await run(`return (await (await fetch('/api/snapshot')).json()).playback.position_ms/1000`)
      assert.ok(Math.abs(now - part * 60) < 3, `${what}: ${now} s instead of ${part * 60}`)
    }
    // Across the page to the words and back. Down the page, along the bar and from a short way it stays.
    const words = () => run(`return document.querySelector('.lyr').classList.contains('words')`), across = async (from, to) => { await touch([from, [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2], to]); await sleep(250); return words() }
    assert.equal(await words(), false)
    assert.deepEqual([await across([300, 300], [60, 320]), await across([300, 300], [60, 320]), await across([200, 500], [215, 200]), await across([100, 300], [135, 300]), await across([80, 300], [320, 290]), await across([80, 300], [320, 290])], [true, true, true, true, false, false])
    const before = await words(); await touch([[x + w * .8, y], [x + w * .5, y], [x + w * .2, y]]); await sleep(250); assert.equal(await words(), before, 'the bar is not the page')
    await run(`document.querySelector('.now-keys button').click()`); assert.equal(await words(), true); await run(`document.querySelector('.now-keys button').click()`); assert.equal(await words(), false)
    console.log('swiping ok')

    await touch([await middle('.now [data-path=quality]')]); await sleep(300)
    assert.ok(await run(`return [...document.querySelectorAll('.menu button')].some(b=>b.innerText.includes('FLAC'))`), 'the list of the player')
    await touch([await run(`const r=[...document.querySelectorAll('.menu button')].find(b=>b.innerText.includes('FLAC')).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]`)]); await sleep(300)
    assert.deepEqual(await run(`return [snap.playback.preferred_quality,!!document.querySelector('.menu')]`), ['flac', false])
    await touch([await middle('.lyr-more')]); await sleep(300)
    const menuText = await run(`return document.querySelector('.menu').innerText`)
    for (const word of ['音质', '播放速度', '定时停止', '音效', '歌曲评论', '全部歌词设置']) assert.ok(menuText.includes(word), word)
    assert.equal(await run('return phoneBack()'), true)
    await touch([await middle('.lyr-icon')]); await sleep(200); assert.notEqual(await run('return page'), 'lyrics')
    // A finger that moves over a chooser is scrolling.
    await run(`settingsTab='play';setPage('settings')`); await sleep(200)
    const [cx, cy] = await middle('[data-path=quality]')
    await touch([[cx, cy], [cx, cy - 20], [cx, cy - 60]]); await sleep(250); assert.equal(await run(`return !!document.querySelector('.menu')`), false)
    console.log('fingers ok')

    // Turned about, the same page takes the other view and back. The setting wins over what the device says.
    await open('LXMusicApp/0.1.0', 390, 844)
    await size(844, 390); assert.equal(await look(), 'car,on-phone')
    await size(390, 844); assert.equal(await look(), 'on-phone')
    await size(1024, 600); assert.equal(await look(), 'on-phone')
    await run(`await sendCmd(options({car:'on'}))`); assert.equal(await look(), 'car,drive,on-phone')
    await run(`await sendCmd(options({car:'off'}))`); assert.equal(await look(), 'on-phone')
    await run(`await sendCmd(options({car:'auto'}))`)
    await size(390, 844)

    // Going back: what is open first, then the pages, and at the beginning the app may leave.
    const back = () => run('return phoneBack()')
    // The sleep timer in the menu of the player, and the cross of the search box.
    assert.deepEqual(await run(`return sleepItems().map(i=>i[0])`), ['15 分钟后暂停', '30 分钟后暂停', '60 分钟后暂停', '90 分钟后暂停', '其他时间…'])
    await run(`await sleepItems()[1][1]()`); await sleep(400); assert.match(await run(`await load(); return sleepItems()[0][0]`), /^剩余 (29|30) 分，选此关闭$/)
    // When the time is up, the last song can still be kept from being the last one.
    assert.equal(await run(`const p=snap.playback, was=p.sleep_timer_rem_sec; p.sleep_timer_rem_sec=0; const row=sleepItems()[0][0]; p.sleep_timer_rem_sec=was; return row`), '播完这首就停止，选此关闭')
    await run(`await sleepItems()[0][1]()`); await sleep(400); assert.equal(await run(`await load(); return sleepItems().length`), 5)
    const box = `const b=document.getElementById('globalSearch'), x=document.querySelector('.search-x'), seen=()=>getComputedStyle(x).display!=='none'`
    assert.deepEqual(await run(`setPage('search'); ${box}; b.value=''; const none=seen(); b.value='abc'; lastQuery='abc'; const some=seen(), r=x.getBoundingClientRect(), i=b.getBoundingClientRect(); const inside=r.right<=i.right&&r.left>i.left&&r.height>=i.height-1&&r.width>=32; x.click(); return [none,some,inside,b.value,lastQuery,seen(),document.activeElement===b,page]`), [false, true, true, '', '', false, true, 'search'])
    assert.deepEqual(await run(`${box}; b.value='abc'; b.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'})); return [b.value,seen()]`), ['', false])
    await run(`visited.length=0; setPage('home'); setPage('shelf'); setPage('settings'); setPage('lyrics'); showQueue(true); menu('x',[['a',()=>{}]])`)
    assert.equal(await back(), true); assert.equal(await run(`return !!document.querySelector('dialog[open]')`), false)
    assert.equal(await back(), true); assert.equal(await run('return queueBox.open'), false)
    for (const page of ['settings', 'shelf', 'home']) { assert.equal(await back(), true, page); assert.equal(await run('return page'), page) }
    assert.equal(await back(), false)
    await run('openNav(true)'); assert.equal(await back(), true); assert.equal(await back(), false)
    // A question that is closed this way counts as no.
    await run(`window.said='open'; ask('名字','').then(v=>{said=v})`); await sleep(100)
    assert.equal(await back(), true)
    assert.ok(await run(`for(let i=0;i<50&&said==='open';i++) await new Promise(r=>setTimeout(r,100)); return said==null||said===false`))
    console.log('going back ok')

    // The app is asked once, before the command goes out, and a no is told.
    await run(`window.sent=null; sendCmd({cmd:'record',action:{op:'toggle'}}).then(r=>{sent=r.ok})`); await sleep(150)
    // The player is dark under a light theme too: the signs of the system follow it, there and back.
    assert.deepEqual(await run(`return asked.filter(a=>a.startsWith('bars-'))`), ['bars-theme', 'bars-dark', 'bars-theme'])
    // A light ground of the user's own turns them dark, also while the player is open.
    assert.deepEqual(await run(`const at=asked.length, old=page, set=async c=>{snap.layout.lyric_back=c; phoneBars()}; page='lyrics'; await set('#FFF4D9'); await set('#26304A'); await set('#FFFFFF'); await set(''); page=old; phoneBars(); return asked.splice(at)`), ['bars-light', 'bars-dark', 'bars-light', 'bars-dark', 'bars-theme'])
    assert.deepEqual(await run(`return [asked.filter(a=>!a.startsWith('bars-')),sent,snap.record.on]`), [['need-microphone'], null, false])
    await run(`phoneSays('microphone',false)`); await sleep(100)
    assert.deepEqual(await run('return [sent,snap.record.on]'), [false, false])
    assert.match(await run(`return document.getElementById('toast').textContent`), /麦克风权限/)
    await run(`sendCmd({cmd:'record',action:{op:'toggle'}}).then(r=>{sent=r.ok})`); await sleep(80); await run(`phoneSays('microphone',true)`); await sleep(300)
    assert.deepEqual(await run('return [sent,snap.record.on]'), [true, true])
    await run(`await sendCmd({cmd:'record',action:{op:'toggle'}}); asked.length=0`)
    await run(`sendCmd({cmd:'desktop-lyric',action:{op:'show',on:true}})`); await sleep(80)
    assert.deepEqual(await run('return asked'), ['need-overlay']); await run(`phoneSays('overlay',false);asked.length=0`)
    // Older systems answer both questions about files at once.
    await run(`window.may=null; phoneMay('all-files').then(v=>{may=v})`); await sleep(50); await run(`phoneSays('files',true)`); await sleep(50)
    assert.equal(await run('return may'), true)
    await run('phoneEdges(30,0,20,0)')
    assert.deepEqual(await run(`const c=getComputedStyle(html0);return ['top','bottom'].map(s=>c.getPropertyValue('--safe-'+s))`), ['30px', '20px'])
    await fits('with a hole at the top')
    // The keyboard: the bars give their place to what is typed into, and come back.
    await run(`setPage('sync')`); await sleep(500)
    const field = () => run(`const e=document.getElementById('sync-code'),r=e.getBoundingClientRect(),at=y=>document.elementFromPoint(r.left+r.width/2,y)===e;return at(r.top+3)&&at(r.bottom-3)`)
    const bars = () => run(`return ['.topbar','.tabs'].map(q=>getComputedStyle(document.querySelector('.shell '+q)).display!=='none')`)
    await run(`document.querySelectorAll('details').forEach(d=>{d.open=true});document.getElementById('sync-code').focus({preventScroll:true});phoneEdges(30,0,0,0,300)`); await size(390, 440); await sleep(400)
    assert.deepEqual([await field(), await bars()], [true, [false, false]])
    await run('phoneEdges(30,0,20,0,0)'); await size(390, 844); await sleep(300)
    assert.deepEqual(await bars(), [true, true]); await run('document.activeElement.blur()')
    console.log('permissions and edges ok')

    // Settings: nothing that only a computer has.
    const texts = async () => { const all = []; for (const tab of ['play', 'lyrics', 'desktop', 'look', 'download', 'link', 'general']) all.push(await run(`settingsTab='${tab}';setPage('settings');render();return document.getElementById('stage').innerText`)); return all.join('\n') }
    let all = await texts()
    assert.equal(await run(`return document.getElementById('sideSwitch').hidden`), true, 'no other way to open it')
    for (const word of ['快捷键', 'MPV', 'OBS', '歌词岛', 'Stdio', '调整布局', '播放时阻止电脑睡眠', '托盘', '打开网页']) assert.ok(!all.includes(word), word)
    for (const word of ['车机模式', '在车载屏幕上显示歌词', '开机后自动启动', '读取全部文件', '显示桌面歌词', '麦克风']) assert.ok(all.includes(word), word)
    await open('LXMusicApp/0.1.0', 390, 844, 'ios')
    all = await texts()
    for (const word of ['开机后自动启动', '读取全部文件']) assert.ok(!all.includes(word), word)
    assert.ok(all.includes('车机模式'))
    // The keyboard of an iPhone lies over the page: what is asked and its buttons stay above it, also held sideways.
    await open('Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) LXMusicApp/0.1.0', 844, 390, 'ios')
    for (const keys of [0, 288]) {
      const end = await run(`html0.style.setProperty('--keys', '${keys}px'); const asked = askAll('插件资料', '别人安装前会看到这些', [['名称', 'a'], ['作者', ''], ['说明', ''], ['版本', '1']])
        await new Promise(r => setTimeout(r, 300)); const box = document.querySelector('dialog.pick[open]'), all = [...box.querySelectorAll('.pick-end .btn')].map(b => b.getBoundingClientRect())
        const out = { top: box.getBoundingClientRect().top, low: Math.max(...all.map(r => r.bottom)), least: Math.min(...all.map(r => r.height)) }; box.close(); html0.style.removeProperty('--keys'); return out`)
      assert.ok(end.top >= 0 && end.low <= 390 - keys && end.least > 28, keys + ' ' + JSON.stringify(end))
    }
    // On a small screen of a car the bars of the system lie over the page: a menu ends before them.
    await open('Mozilla/5.0 (Linux; Android 8.1.0) LXMusicApp/0.1.0', 1024, 600, 'android', '/?car')
    for (const at of [{ left: 600, right: 640, top: 290, bottom: 310 }, { left: 600, right: 640, top: 480, bottom: 510 }, { x: 1000, y: 540 }]) {
      const r = await run(`['24', '0', '48', '0'].forEach((v, i) => html0.style.setProperty('--safe-' + ['top', 'right', 'bottom', 'left'][i], v + 'px')); menu('x', Array.from({ length: 14 }, (_, i) => ['第 ' + i, () => {}]), { at: ${JSON.stringify(at)} })
        const box = [...document.querySelectorAll('.menu')].pop(), r = box.querySelector('.menu-pane').getBoundingClientRect(); box.close(); return [r.top, r.bottom, r.height]`)
      assert.ok(r[0] >= 24 && r[1] <= 552 && r[2] > 150, JSON.stringify([at, r]))
    }
    await run('sessionStorage.clear()')
    // The window of the app on a computer plays the sound of videos through the player, a phone does not.
    const by = () => run(`setPage('own:nobody/page'); await new Promise(r => setTimeout(r, 100)); return lxSink.by`)
    assert.equal(await by(), '')
    await open('LXMusicApp/0.1.0', 1100, 720, 'macos')
    assert.equal(await by(), 'player')
    // In the page of a plugin the player takes the sound of a video only where the web view hands it on. WebKit gives
    // silence for those: there it has to go on sounding by itself, and the user is told.
    const heard = deaf => run(`const choose = lxSink.choose, lost = lxSink.lost, loud = window.fetch; let told = 0, sent = 0, state
      lxSink.by = 'player'; choose('X'); lxSink.choose = () => {}; lxSink.lost = () => told++
      window.fetch = (u, o) => String(u).startsWith('/api/loud') ? (sent += o.body.size, Promise.resolve({ ok: true })) : loud(u, o)
      const page = () => { const n = 32000, b = new DataView(new ArrayBuffer(44 + n)), w = (o, s) => [...s].forEach((c, i) => b.setUint8(o + i, c.charCodeAt(0)))
        w(0, 'RIFF'); b.setUint32(4, 36 + n, true); w(8, 'WAVEfmt '); b.setUint32(16, 16, true); b.setUint16(20, 1, true); b.setUint16(22, 1, true); b.setUint32(24, 8000, true); b.setUint32(28, 16000, true); b.setUint16(32, 2, true); b.setUint16(34, 16, true); w(36, 'data'); b.setUint32(40, n, true)
        for (let i = 0; i < n / 2; i++) b.setInt16(44 + 2 * i, Math.sin(i / 4) * 9000, true)
        const a = document.querySelector('audio'); a.loop = true; a.src = URL.createObjectURL(new Blob([b.buffer], { type: 'audio/wav' })); a.play(); setInterval(() => parent.postMessage({ taken: !!window.taken, plays: !a.paused && a.currentTime > 0 }, '*'), 100) }
      const quiet = () => { const real = AudioContext.prototype.createMediaElementSource; AudioContext.prototype.createMediaElementSource = function (el) { if (el.isConnected) window.taken = true; const g = this.createGain(); g.gain.value = 0; real.call(this, el).connect(g); return g } }
      const f = document.createElement('iframe'), s = '<' + 'script>', e = '</' + 'script>'; f.sandbox = 'allow-scripts'
      f.srcdoc = (${deaf} ? s + '(' + quiet + ')()' + e : '') + s + lxSoundScript() + e + '<audio></audio>' + s + '(' + page + ')()' + e
      const hear = m => { if (m.source === f.contentWindow && 'taken' in m.data) state = m.data }, end = lxSoundHost(f, () => lxSink.lose())
      addEventListener('message', hear, true); document.body.append(f)
      for (let i = 0; i < 80 && !((told || sent) && state && state.plays); i++) await new Promise(r => setTimeout(r, 100))
      await new Promise(r => setTimeout(r, 300))
      end(); f.remove(); removeEventListener('message', hear, true); window.fetch = loud; lxSink.choose = choose; lxSink.lost = lost; choose('')
      return { told, sent: sent > 0, ...state }`)
    assert.deepEqual(await heard(false), { told: 0, sent: true, taken: false, plays: true })
    assert.deepEqual(await heard(true), { told: 1, sent: false, taken: false, plays: true })
    // What was taken once goes on sounding when the usual device is chosen again, also after a pause.
    const again = await run(`const said = [], made = [], Real = AudioContext; window.AudioContext = function (...a) { const c = new Real(...a); made.push(c); return c }; window.AudioContext.prototype = Real.prototype
      const route = lxSoundFrame({ say: () => said.push(1) }); window.AudioContext = Real
      const n = 16000, b = new DataView(new ArrayBuffer(44 + n)), w = (o, s) => [...s].forEach((c, i) => b.setUint8(o + i, c.charCodeAt(0))); w(0, 'RIFF'); b.setUint32(4, 36 + n, true); w(8, 'WAVEfmt '); b.setUint32(16, 16, true); b.setUint16(20, 1, true); b.setUint16(22, 1, true); b.setUint32(24, 8000, true); b.setUint32(28, 16000, true); b.setUint16(32, 2, true); b.setUint16(34, 16, true); w(36, 'data'); b.setUint32(40, n, true)
      const a = new Audio(URL.createObjectURL(new Blob([b.buffer], { type: 'audio/wav' }))), wait = ms => new Promise(r => setTimeout(r, ms)); a.loop = true
      const go = async () => { route.starts(a); await a.play(); await wait(200); return made[0]?.state }, out = []
      route.set('post'); out.push(await go()); a.pause(); await wait(1800); out.push(made[0]?.state); route.set(''); out.push(await go()); a.pause(); await wait(1800); out.push(made[0].state, made.length); made[0].close(); return out`)
    assert.deepEqual(again, ['running', 'suspended', 'running', 'suspended', 1])
    // A page may use many contexts one after the other: the place of a closed one is free again.
    const many = await run(`const f = document.createElement('iframe'), s = '<' + 'script>', e = '</' + 'script>', use = lxSink.use, choose = lxSink.choose, sink = AudioContext.prototype.setSinkId; f.sandbox = 'allow-scripts'; let lost = 0, most = 0, open = new Set(), begun = 0, id = ''
      const Real = AudioContext; window.AudioContext = function (o) { const c = new Real(o); begun++; open.add(c); most = Math.max(most, open.size); c.addEventListener('statechange', () => c.state === 'closed' && open.delete(c)); return c }; Real.prototype.setSinkId = async () => {}
      Object.defineProperty(lxSink, 'id', { get: () => 'x', configurable: true }); lxSink.use = f => { f('x'); return () => {} }
      f.srcdoc = s + lxSoundScript() + e + s + '(' + (async () => { for (let i = 0; i < 12; i++) { const c = new AudioContext(), o = c.createOscillator(); o.connect(c.destination); o.start(); await new Promise(r => setTimeout(r, i % 3 ? 400 : 5)); await c.close(); await new Promise(r => setTimeout(r, 60)) } parent.postMessage('through', '*') }) + ')()' + e
      const done = new Promise(r => addEventListener('message', m => m.source === f.contentWindow && m.data === 'through' && r())), end = lxSoundHost(f, () => lost++)
      f.style.cssText = 'position:fixed;left:0;top:0;z-index:99'; document.body.append(f); await Promise.race([done, new Promise(r => setTimeout(r, 12000))]); await new Promise(r => setTimeout(r, 300))
      const out = { lost, enough: begun > 7, open: open.size, few: most < 5 }; end(); f.remove(); window.AudioContext = Real; Real.prototype.setSinkId = sink; lxSink.use = use; delete lxSink.id; return out`)
    assert.deepEqual(many, { lost: 0, enough: true, open: 0, few: true })
    await open('', 1300, 800, 'windows')
    // The menu of the player has no row for what only says that nothing is chosen.
    assert.deepEqual(await run(`await load(); render(); dropdown(document.querySelector('select[title="定时停止播放"]')); const rows=[...menuOpen.querySelectorAll('button[data-at]')].map(b=>b.textContent.trim()); menuOpen.close(); return rows`), ['15 分钟后暂停', '30 分钟后暂停', '60 分钟后暂停', '90 分钟后暂停', '其他时间…'])
    // Only choosing another row tells anything: the one that turns the sleep timer off must not be the chosen one.
    assert.deepEqual(await run(`await sendCmd({cmd:'set-sleep-timer',minutes:30}); await load(); render(); const s=document.querySelector('select[title="定时停止播放"]'), off=[...s.options].find(o=>o.value==='0')
      if(!off||off.selected) return 'chosen already'; s.value='0'; s.dispatchEvent(new Event('change')); for(let i=0;i<30&&snap.playback.sleep_timer_rem_sec!=null;i++){ await new Promise(r=>setTimeout(r,100)); await load() } return [snap.playback.sleep_timer_rem_sec??null, s.selectedOptions[0].hidden]`), [null, true])
    assert.equal(await run(`return html0.classList.contains('on-phone')||html0.classList.contains('car')`), false)
    // The browser of a car that says nothing about itself.
    await open('', 1280, 720, 'linux', '/?car')
    assert.equal(await look(), 'car,drive'); await fits('a browser with ?car')
    await run('sessionStorage.clear()')
    assert.deepEqual(broken, [])
    console.log('settings ok')
    wire.close()
  }
} finally {
  browser?.kill(); child.kill()
  await sleep(400)
  await rm(root, { recursive: true, force: true, maxRetries: 8, retryDelay: 300 }).catch(() => {})
}
