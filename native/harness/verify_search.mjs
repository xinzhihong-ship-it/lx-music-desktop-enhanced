import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { createServer } from 'node:http'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { songs } from './tools/test-song.mjs'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(plugins)
const music = await songs(join(root, 'music'))
const env = { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root }
async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins, music], { env, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const state = async () => (await fetch(base + '/api/snapshot')).json()
    const command = async (cmd, args = {}) => {
      const result = await (await fetch(base + '/api/command', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ cmd, ...args })
      })).json()
      assert.equal(result.ok, true, cmd + ' ' + result.error)
      return result.snapshot
    }
    const waitFor = async (condition, hint) => {
      const until = Date.now() + 40000
      let snap
      do {
        snap = await state()
        if (condition(snap)) return snap
        await sleep(160)
      } while (Date.now() < until)
      assert.fail(hint + ' ' + snap.status_message)
    }
    await check(state, command, waitFor)
  } finally {
    if (child.exitCode === null) {
      const closed = once(child, 'exit')
      child.kill()
      await closed
    }
  }
}

async function verifySource(cmd, waitFor, song, wav) {
  const content = await readFile(wav.id.slice('path:'.length))
  const requests = []
  const host = createServer((req, res) => {
    if (req.url === '/remote.js') {
      res.writeHead(200, {'Content-Type':'application/javascript'})
      res.end(script('remote'))
    } else {
      requests.push(req.url)
      res.writeHead(200, {'Content-Type':'audio/wav','Content-Length':content.length})
      res.end(content)
    }
  })
  host.listen(0, '127.0.0.1')
  await once(host, 'listening')
  const base = 'http://127.0.0.1:' + host.address().port
  function script(name) {
    return `/**
 * @name Loopback ${name}
 * @version 1.0.0
 * @author LX test
 */
const { EVENT_NAMES, on, send } = globalThis.lx;
on(EVENT_NAMES.request, async ({source, action, info}) => {
  if(source!=='tx' || action!=='musicUrl') throw new Error('Unexpected request');
  return '${base}/${name}-'+info.type+'.wav';
});
send(EVENT_NAMES.inited,{sources:{tx:{name:'QQ',type:'music',actions:['musicUrl'],qualitys:['128k','320k','flac']}}});`
  }
  try {
    const path = join(root, 'local.js')
    await writeFile(path, script('local'))
    await cmd('set-auto-skip-on-error', {enabled:false})
    for (const name of ['local','remote']) {
      if (name==='local') await cmd('import-lx-source-script', {path})
      else await cmd('import-lx-source-online', {url:base+'/remote.js'})
      await cmd('play-track', {track_id:song.id})
      await waitFor(s=>s.playback.playing && !s.playback.loading && s.playback.current_track.id===song.id && s.playback.position_sec>=1, name + ' JS playback')
      assert.equal(requests.at(-1), '/' + name + '-flac.wav')
      await cmd('toggle-play')
      await waitFor(s=>!s.playback.playing, 'pause custom source')
    }
    console.log('local and URL imports, preferred quality, test audio', requests)
  } finally { host.close() }
}

let device
await run(async (state, cmd, waitFor) => {
  const initial = await state()
  const [first, second] = initial.tracks
  assert.ok(first && second)
  device = initial.audio_devices[1] ?? initial.audio_devices[0]
  await cmd('set-audio-device', {device})
  await cmd('set-preferred-quality', {quality:'flac'})
  await cmd('set-speed', {speed_percent:125})
  await cmd('set-playback-mode', {index:1})
  await cmd('set-volume', {volume:0})
  if (process.argv.includes('--audio')) {
    await cmd('play-track', {track_id:first.id})
    await waitFor(s=>s.playback.playing && s.playback.position_sec>=1, 'local playback')
    await cmd('toggle-play')
    await waitFor(s=>!s.playback.playing, 'pause')
    console.log('local WAV decoded and paused')
  }
  await cmd('search-online', {source:'all',query:'钢琴',search_lists:false})
  await cmd('search-online', {source:'kg',query:'周杰伦',search_lists:true})
  const lists = await waitFor(s=>!s.catalog_loading, 'playlist search')
  assert.ok(lists.search_songlists.length && lists.search_songlists.every(p=>p.source==='kg'), lists.status_message)
  const pl = lists.search_songlists[0]
  await cmd('open-songlist', {source:pl.source, name:pl.name, playlist_id:pl.id})
  const opened = await waitFor(s=>!s.catalog_loading, 'playlist detail')
  assert.equal(opened.active_playlist_id,'songlist:kg:'+pl.id, opened.status_message)
  assert.ok(opened.tracks.length && opened.tracks.every(t=>t.platform==='kg'))
  console.log('playlist',pl.name,opened.tracks.length)
  if (process.argv.includes('--audio')) {
    await cmd('next-track')
    await waitFor(s=>s.playback.playing && s.playback.current_track.id===second.id, 'queue isolation')
    await cmd('toggle-play')
    await waitFor(s=>!s.playback.playing, 'pause second')
    console.log('queue survived browsing')
  }
  await cmd('toggle-plugin', {plugin_id:'source.netease-public'})
  await cmd('search-online',{source:'all', query:'钢琴', search_lists:true})
  const all = await waitFor(s=>!s.catalog_loading,'aggregate playlists')
  const platforms = [...new Set(all.search_songlists.map(item=>item.source))]
  assert.ok(!platforms.includes('wy') && platforms.length>=2,platforms)
  console.log('aggregate playlists',platforms)
  await cmd('search-online',{source:'tx',query:'钢琴',search_lists:false})
  const songs = await waitFor(s=>!s.catalog_loading,'QQ search')
  assert.ok(songs.tracks.length && songs.tracks.every(t=>t.platform==='tx'), songs.status_message)
  console.log('QQ search',songs.tracks.length,songs.active_playlist_title)
  if (process.argv.includes('--audio')) await verifySource(cmd, waitFor, songs.tracks[0], first)
})
await run(async (state,cmd,waitFor) => {
  const s = await state()
  assert.equal(s.playback.preferred_quality,'flac')
  assert.equal(s.playback.speed_percent,125)
  assert.equal(s.playback.active_device,device)
  assert.equal(s.last_search_source,'tx')
  assert.equal(s.search_history[0],'钢琴')
  assert.equal(s.search_history.filter(q=>q==='钢琴').length,1)
  assert.deepEqual((await cmd('clear-search-history')).search_history,[])
  assert.equal(s.plugins.find(p=>p.manifest.id==='source.netease-public').enabled,false)
  await cmd('toggle-plugin',{plugin_id:'source.netease-public'})
  console.log('preferences and plugin selection persisted after restart')
  await cmd('search-online',{source:'wy',query:'周杰伦',search_lists:true})
  const lists = await waitFor(s=>!s.catalog_loading,'NetEase playlists')
  const pl = lists.search_songlists[0]
  assert.ok(pl,lists.status_message)
  await cmd('open-songlist',{source:'wy',name:pl.name,playlist_id:pl.id})
  const result = await waitFor(s=>!s.catalog_loading,'NetEase playlist')
  assert.ok(result.tracks.length && result.tracks.every(t=>t.platform==='wy'),result.status_message)
  console.log('NetEase playlist',result.tracks.length,'of',pl.track_count)

})
await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
