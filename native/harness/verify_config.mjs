// The JSON files of the built-in plugins: they show the settings of the player, changes in them count,
// changes elsewhere appear in them, and mistakes are explained and change nothing.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-check-'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const plugins = join(root, 'plugins')
await mkdir(join(plugins, 'overrides'), { recursive: true })
const place = id => join(plugins, 'overrides', id.replaceAll('.', '-') + '.plugin.json')
const read = async id => JSON.parse(await readFile(place(id), 'utf8'))
async function run(check) {
  const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', plugins], { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
  try {
    const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
    const web = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
    const command = async (cmd, args = {}) => (await fetch(web + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    const state = async () => (await fetch(web + '/api/snapshot')).json()
    const yes = async (cmd, args) => { const r = await command(cmd, args); assert.equal(r.ok, true, r.error); return r }
    const plugin = async id => (await state()).plugins.find(p => p.manifest.id === id)
    const until = async (test, hint) => {
      const end = Date.now() + 8000
      do { if (await test()) return; await sleep(200) } while (Date.now() < end)
      assert.fail(hint)
    }
    // As the editor on the page does it.
    const edit = async (id, change) => {
      const path = (await yes('fork-plugin-for-edit', { plugin_id: id })).message, m = await read(id)
      change(m)
      return command('save-user-plugin', { relative_path: path, content: JSON.stringify(m) })
    }
    await check({ command, state, yes, plugin, until, edit })
  } finally { child.kill(); await once(child, 'exit') }
}
const DOWN = 'integration.downloader', SCRIPTS = 'source.lx-sandbox', LYRIC = 'lyrics.desktop-overlay'
try {
  await run(async ({ command, state, yes, plugin, until, edit }) => {
    // Every module says what it holds, and all of it can be written back unchanged.
    let fields = 0
    for (const { manifest: m } of (await state()).plugins.filter(p => p.built_in && !/^(theme|layout|language|font)\./.test(p.manifest.id))) {
      const r = await edit(m.id, () => {})
      assert.equal(r.ok, true, m.id + r.error)
      const file = await read(m.id), keys = Object.keys(file.config)
      fields += keys.length
      if (keys.length) assert.deepEqual(Object.keys(file.config_help).filter(k => !keys.includes(k)), [], m.id)
      else assert.match(JSON.stringify(file.config_help), /没有可以调的参数|port/, m.id)
      assert.equal((await plugin(m.id)).is_overridden, false, m.id)
    }
    assert.ok(fields > 80, String(fields))
    console.log(fields, 'settings in files')

    // File to player.
    assert.equal((await edit(DOWN, m => { m.config.parallel = 5; m.config.name = '歌手 - 歌名'; m.config.max_file_mb = 100 })).ok, true)
    let s = (await state()).transfers.settings
    assert.deepEqual([s.parallel, s.name], [5, '歌手 - 歌名'])
    assert.equal((await plugin(DOWN)).is_overridden, true)
    for (const [id, change, seen] of [
      [LYRIC, c => { c.size = 44; c.mode = 'single' }, s => [s.desktop_lyric.size, s.desktop_lyric.mode, 44, 'single']],
      ['dsp.pitch', c => { c.percent = 90 }, s => [s.sound.pitch.percent, 90]],
      ['dsp.equalizer', c => { c.bands = [1, 2, 3, 4, 5, -1, -2, -3, -4, -15] }, s => [s.sound.equalizer.bands.join(), '1,2,3,4,5,-1,-2,-3,-4,-15']],
      ['lyrics.karaoke-engine', c => { c.translation = false; c.lyric_size = 130 }, s => [s.playback.show_translation, s.options.lyric_size, false, 130]],
      ['library.native-sqlite', c => { c.add_first = false }, s => [s.lists.add_first, false]],
      ['integration.device-sync', c => { c.port = 24111 }, s => [s.sync.port, 24111]],
      ['integration.folia-link', c => { c.on = false }, s => [s.folia.link.on, false]],
      ['integration.recognizer', c => { c.seconds = 8 }, s => [s.recognition.seconds, 8]],
      ['integration.video-stage', c => { c.quality = '720p' }, s => [s.video.wanted, '720p']],
    ]) {
      const r = await edit(id, m => change(m.config))
      assert.equal(r.ok, true, id + ': ' + r.error)
      const v = seen(await state())
      assert.deepEqual(v.slice(0, v.length / 2), v.slice(v.length / 2), id)
    }
    // Off is no obstacle: the setting waits.
    await yes('toggle-plugin', { plugin_id: LYRIC })
    assert.equal((await edit(LYRIC, m => { m.config.size = 50 })).ok, true)
    await yes('toggle-plugin', { plugin_id: LYRIC })
    assert.equal((await state()).desktop_lyric.size, 50)
    console.log('files change the player')

    // Player to file.
    await yes('download', { action: { op: 'set', settings: { parallel: 2 } } })
    await until(async () => (await read(DOWN)).config.parallel === 2, 'the file follows')
    assert.equal((await read(DOWN)).config.max_file_mb, 100)
    console.log('the player changes files')

    // Mistakes: told, and nothing changes.
    for (const [change, why] of [
      [c => { c.parallel = 99 }, /1 到 6/], [c => { c.parallel = '3' }, /整数/], [c => { c.paralel = 3 }, /没有「paralel」.*parallel/],
      [c => { c.name = '歌手' }, /歌名/], [c => { c.gbk = 1 }, /true 或 false/],
    ]) {
      const before = await readFile(place(DOWN), 'utf8'), r = await edit(DOWN, m => { m.config.picture = false; change(m.config) })
      assert.equal(r.ok, false); assert.match(r.error, why)
      assert.equal(await readFile(place(DOWN), 'utf8'), before)
      assert.equal((await state()).transfers.settings.picture, true)
    }
    assert.match((await edit(DOWN, m => { m.id = 'x.y' })).error, /id 不能改/)
    assert.match((await command('save-user-plugin', { relative_path: 'overrides/integration-downloader.plugin.json', content: '{\n "id": "a",\n}' })).error, /第 3 行.*逗号/)

    // The same from another editor: the file stays as it was written, the settings as they were.
    const good = await readFile(place(DOWN), 'utf8')
    await writeFile(place(DOWN), good.replace('"parallel": 2', '"parallel": 44'))
    await until(async () => /1 到 6/.test((await plugin(DOWN)).problem), 'a wrong value is told')
    assert.match(await readFile(place(DOWN), 'utf8'), /"parallel": 44/)
    assert.match((await state()).status_message, /有错/)
    // A setting changed meanwhile survives the repair of the file.
    await yes('download', { action: { op: 'set', settings: { by_list: true } } })
    await writeFile(place(DOWN), good.replace('"parallel": 2', '"parallel": 4'))
    await until(async () => (await state()).transfers.settings.parallel === 4, 'repaired')
    assert.deepEqual([(await plugin(DOWN)).problem, (await state()).transfers.settings.by_list], ['', true])
    await until(async () => (await read(DOWN)).config.by_list === true, 'the file has it too')
    const fine = await readFile(place(DOWN), 'utf8')
    await writeFile(place(DOWN), fine.replace('"config": {', '"config": '))
    await until(async () => /第 \d+ 行/.test((await plugin(DOWN)).problem), 'a broken file is told')
    assert.equal((await state()).transfers.settings.parallel, 4)
    await writeFile(place(DOWN), fine)
    await until(async () => (await plugin(DOWN)).problem === '', 'whole again')
    assert.equal((await state()).transfers.settings.parallel, 4)
    console.log('mistakes are explained')

    await yes('reset-plugin-override', { plugin_id: DOWN })
    s = (await state()).transfers.settings
    assert.deepEqual([s.parallel, s.by_list, s.name, existsSync(place(DOWN))], [3, false, '歌名 - 歌手', false])
    assert.equal((await plugin(DOWN)).is_overridden, false)
    assert.equal((await edit(SCRIPTS, m => { m.config.idle_seconds = 60; m.config.steps = ['quality'] })).ok, true)
    await yes('options', { action: { op: 'set', settings: { api_port: 24500 } } })
    console.log('back to the usual settings')
  })

  // Changed while the player was closed, beside a file of an older version that must not undo a choice.
  await writeFile(place(SCRIPTS), (await readFile(place(SCRIPTS), 'utf8')).replace('"idle_seconds": 60', '"idle_seconds": 77'))
  const old = await read('integration.open-api')
  await writeFile(place('integration.webdav-sync'), JSON.stringify({ ...old, id: 'integration.webdav-sync', name: '我的同步', config: { lxmc: true, json: true } }))
  await run(async ({ state, plugin, until }) => {
    const p = await plugin(SCRIPTS)
    assert.deepEqual([p.manifest.config.idle_seconds, p.manifest.config.steps], [77, ['quality']])
    assert.equal((await state()).options.api_port, 24500)
    assert.equal((await read('integration.open-api')).config.api_port, 24500)
    const w = await plugin('integration.webdav-sync')
    assert.deepEqual([w.problem, w.manifest.name], ['', '我的同步'])
    await until(async () => !('lxmc' in (await read('integration.webdav-sync')).config), 'what never did anything is gone')
    console.log('after a restart')
  })
  console.log('config passed')
} finally { await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }) }
