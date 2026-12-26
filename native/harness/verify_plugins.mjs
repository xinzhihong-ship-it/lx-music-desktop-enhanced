import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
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
await writeFile(join(music,'第一首 - 甲.lrc'),'[00:00.250]<0,400>测<400,500>试')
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
      const until = Date.now() + 9000
      let snap
      do {
        snap = await state()
        if (process.env.VERBOSE) console.log(hint,snap.playback.playing,snap.playback.loading,snap.playback.position_ms,snap.status_message)
        if (condition(snap)) return snap
        await sleep(160)
      } while (Date.now() < until)
      assert.fail(hint + ' ' + snap.status_message)
    }
    await check(state, command, waitFor, (path, options)=>fetch(base+path, options))
  } finally {
    if (child.exitCode === null) {
      const closed = once(child, 'exit')
      child.kill()
      await closed
    }
  }
}


await run(async(state,cmd,waitFor,get)=>{
  let initial = await state()
  await cmd('set-volume', { volume: 0 })
  initial = await cmd('play-track', { track_id: initial.tracks[0].id })
  const lyric = await waitFor(s=>s.lyrics_lines[0]?.text==='测试','local timed lyrics')
  assert.equal(lyric.lyrics_lines[0].words[1].start,400)
  assert.equal(lyric.lyrics_lines[0].time_ms,250)
  assert.match(await (await get('/lyric')).text(),/00:00.250/)
  await cmd('set-eq-preset',{index:2})
  assert.equal((await cmd('toggle-plugin',{plugin_id:'dsp.equalizer'})).playback.active_eq_preset,0)
  assert.equal((await cmd('toggle-plugin',{plugin_id:'dsp.equalizer'})).playback.active_eq_preset,2)
  const deskLyric = (op, args = {}) => cmd('desktop-lyric', { action: { op, ...args } })
  let desk = await deskLyric('set', { settings: { size: 400, locked: true, played: '#07C556', place: [12, -8] } })
  assert.deepEqual([desk.desktop_lyric.size, desk.desktop_lyric.locked, desk.desktop_lyric.played, desk.desktop_lyric.place], [96, true, '#07C556', [12, -8]])
  assert.equal((await deskLyric('show', { on: true })).playback.desktop_lyrics_open, true)
  assert.equal((await cmd('toggle-plugin', { plugin_id: 'lyrics.desktop-overlay' })).playback.desktop_lyrics_open, false)
  assert.equal((await cmd('toggle-plugin', { plugin_id: 'lyrics.desktop-overlay' })).playback.desktop_lyrics_open, true)
  await new Promise(resolve => setTimeout(resolve, 500))
  await state()
  const status = await (await get('/status?filter=name,singer')).json()
  assert.deepEqual(status,{name:initial.playback.current_track.title,singer:initial.playback.current_track.artist})
  assert.equal((await get('/volume?volume=101')).status,400)
  assert.equal((await get('/volume?volume=5',{headers:{Origin:'https://external.invalid'}})).status,403)
  assert.equal((await get('/volume?volume=0')).status,200)
  assert.equal((await get('/mute?mute=true')).status,200)
  assert.equal((await state()).playback.muted,true)
  await get('/mute?mute=false')
  const stream = await get('/subscribe-player-status?filter=name')
  const reader = stream.body.getReader()
  let received=''
  const decoder=new TextDecoder()
  while(!received.includes('\n\n')){
    const {value,done}=await reader.read()
    assert.equal(done,false)
    received+=decoder.decode(value,{stream:true})
    assert.ok(received.length<8192)
  }
  assert.match(received,/event: name\ndata: /)
  await reader.cancel()
  await cmd('toggle-plugin',{plugin_id:'integration.open-api'})
  assert.equal((await get('/status')).status,404)
  await cmd('toggle-plugin',{plugin_id:'integration.open-api'})
  const adjusted=await cmd('update-layout',{font_size:18})
  assert.equal(adjusted.layout.font_size,18)
  console.log('OpenAPI, SSE, plugin isolation and font sizing ok')
})
await run(async(state,cmd)=>{
  const initial = await state()
  const track_id = initial.tracks[0].id
  for (const id of ['library.search-history','library.dislike-list','library.artwork','integration.tray-hotkeys','integration.webdav-sync']) {
    assert.equal(initial.plugins.find(p=>p.manifest.id===id)?.enabled,true,id)
  }
  const hidden = await cmd('toggle-dislike',{track_id})
  assert.equal(hidden.disliked_count,1)
  assert.equal(hidden.tracks.length,initial.tracks.length-1)
  const unfiltered = await cmd('toggle-plugin',{plugin_id:'library.dislike-list'})
  assert.equal(unfiltered.tracks.length,initial.tracks.length)
  await cmd('toggle-plugin',{plugin_id:'library.dislike-list'})
  await cmd('toggle-plugin',{plugin_id:'library.artwork'})
  console.log('independent plugin toggles ok')
})
await run(async(state,cmd)=>{
  const restored = await state()
  assert.equal(restored.playback.active_eq_preset,2)
  assert.deepEqual([restored.desktop_lyric.size, restored.desktop_lyric.locked, restored.playback.desktop_lyrics_open], [96, true, true])
  assert.equal(restored.layout.font_size,18)
  assert.equal(restored.disliked_count,1)
  assert.equal(restored.plugins.find(p=>p.manifest.id==='library.artwork').enabled,false)
  await cmd('toggle-plugin',{plugin_id:'library.artwork'})
  assert.equal((await cmd('clear-dislikes')).disliked_count,0)
  console.log('restart persistence and restore ok')
})
if (process.argv.includes('--mpv')||process.env.LX_TEST_MPV_NULL) await run(async(state,cmd,waitFor)=>{
  const s=await state()
  const [first,second]=s.tracks
  await cmd('set-volume',{volume:0})
  try{
    await cmd('activate-plugin',{plugin_id:'audio.mpv-adapter'})
    await cmd('play-track',{track_id:first.id})
    const playing=await waitFor(s=>s.playback.playing && s.playback.position_sec>=1,'mpv play')
    console.log(playing.playback.active_engine,playing.playback.position_sec,playing.playback.duration_sec)
    await cmd('toggle-play')
    await waitFor(s=>!s.playback.playing,'mpv pause')
    // MPV reports the buffered audio clock while paused. Allow one 200 ms player tick.
    await cmd('seek-ms',{position_ms:6750})
    await waitFor(s=>Math.abs(s.playback.position_ms-6750)<200,'mpv seek')
    await cmd('set-speed',{speed_percent:150})
    await cmd('toggle-play')
    await waitFor(s=>s.playback.playing && s.playback.position_sec>=7,'mpv resume')
    await cmd('next-track')
    await waitFor(s=>s.playback.current_track.id===second.id && s.playback.playing && s.playback.position_sec>=1,'mpv next')
    console.log('mpv pause, seek, speed, resume and next ok')
    await cmd('add-to-play-queue',{track_id:second.id})
    await cmd('seek',{position_sec:12})
    await waitFor(s=>s.playback.playing && s.playback.queue_count===0 && s.playback.current_track.id===second.id && s.playback.position_sec<4,'auto queue')
    console.log('natural end consumes queued track ok')
  } finally {
    await cmd('activate-plugin',{plugin_id:'audio.rust-native'})
    await sleep(500)
  }
})

await run(async (state,cmd)=>{
  const list=Array.from({length:135},(_,i)=>({id:'wy_'+i,name:'单曲 '+i,singer:'测试歌手',source:'wy',meta:{songId:i}}))
  const source_path=join(root,'collection.json')
  await writeFile(source_path,JSON.stringify({type:'playList_v2',data:[{name:'完整列表',list}]}))
  const imported=await cmd('import-backup',{source_path})
  const playlist_id=imported.playlists.find(p=>p.name==='完整列表').id
  assert.equal((await cmd('open-playlist',{playlist_id})).tracks.length,135)
  const filtered=await cmd('filter-current-playlist',{keyword:'单曲 134'})
  assert.equal(filtered.tracks.length,1)
  assert.equal(filtered.tracks[0].title,'单曲 134')
  assert.equal((await cmd('filter-current-playlist',{keyword:''})).tracks.length,135)
  await cmd('rename-playlist',{playlist_id,new_name:'新名称'})
  assert.equal((await state()).active_playlist_title,'新名称')
  await cmd('delete-playlist',{playlist_id})
  assert.ok(!(await state()).playlists.some(p=>p.id===playlist_id))
  console.log('135-track import, filter, rename and delete ok')
})
await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch(() => {})
