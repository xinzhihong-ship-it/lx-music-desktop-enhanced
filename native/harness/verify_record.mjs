// The recorder: the voice, the music or both, formats, folder, stopping, settings, and the switch of the plugin.
// Without a sound card the player hears a tone of 440 Hz as music and one of 330 Hz as voice.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, mkdir, readdir, readFile, rm, stat } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = await mkdtemp(join(tmpdir(), 'lx-record-'))
await mkdir(join(root, 'plugins'))
const exe = process.env.LX_TEST_EXE || fileURLToPath(new URL('./target/release/lx-harness.exe', import.meta.url))
const seen = new Set()
const child = spawn(exe, ['--headless', '--web', '--bind', '127.0.0.1:0', '--plugins-dir', join(root, 'plugins')],
  { env: { ...process.env, LX_NATIVE_DATA_DIR: root, APPDATA: root, LX_NULL_AUDIO: '1' }, windowsHide: true })
// How strong a tone is in a channel of a WAV file with 24 bits.
const strength = (wav, tone, channel) => {
  assert.equal(wav.toString('latin1', 0, 4) + wav.toString('latin1', 8, 12), 'RIFFWAVE')
  let at = 12, format
  for (;; at += 8 + wav.readUInt32LE(at + 4) + wav.readUInt32LE(at + 4) % 2) {
    const id = wav.toString('latin1', at, at + 4)
    if (id === 'fmt ') format = { channels: wav.readUInt16LE(at + 10), rate: wav.readUInt32LE(at + 12), bits: wav.readUInt16LE(at + 22) }
    if (id === 'data') break
  }
  assert.equal(format.bits, 24)
  const size = wav.readUInt32LE(at + 4), frame = format.channels * 3, count = Math.floor(size / frame)
  assert.equal(at + 8 + size, wav.length, 'the header knows the length')
  let re = 0, im = 0, from = Math.floor(count / 4), many = Math.floor(count / 2)
  for (let i = 0; i < many; i++) {
    const v = wav.readIntLE(at + 8 + (from + i) * frame + channel * 3, 3) / 8388608, w = .5 - .5 * Math.cos(2 * Math.PI * i / many)
    re += v * w * Math.cos(2 * Math.PI * tone * i / format.rate); im += v * w * Math.sin(2 * Math.PI * tone * i / format.rate)
  }
  return { level: 4 * Math.hypot(re, im) / many, seconds: count / format.rate, ...format }
}
try {
  const [line] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) })
  const base = line.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0]
  const state = async () => (await fetch(base + '/api/snapshot')).json()
  const command = async (cmd, args = {}, ok = true) => {
    const r = await (await fetch(base + '/api/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ cmd, ...args }) })).json()
    assert.equal(r.ok, ok, `${cmd} ${JSON.stringify(args)} ${r.error}`)
    return ok ? r.snapshot : r.error
  }
  const act = (op, args = {}, ok = true) => command('record', { action: { op, ...args } }, ok)
  const set = (settings, ok = true) => act('set', { settings }, ok)
  const until = async (test, hint) => {
    let s
    for (let i = 0; i < 200; i++, await sleep(100)) if (test(s = await state())) return s
    assert.fail(`${hint}: ${JSON.stringify(s.record)} ${s.status_message}`)
  }
  const take = async (settings, ms = 1800) => {
    if (settings) await set(settings)
    await act('start')
    await until(s => s.record.started > 0, 'started')
    await sleep(ms)
    await act('stop')
    const s = await until(s => !s.record.on, 'stopped')
    assert.equal(s.record.error, '')
    return s.record.last
  }

  let s = await state()
  assert.deepEqual([s.record.enabled, s.record.on, s.record.settings.what, s.record.settings.format], [true, false, 'both', 'flac'])
  assert.equal(s.record.settings.source, 'player', 'only the sound of the player unless told otherwise')
  assert.match(await set({ source: 'radio' }, false), /player/)
  await set({ source: 'computer' }); await set({ source: 'player' })
  const folder = join(root, 'my recordings')
  assert.match(await set({ folder: 'here' }, false), /完整路径/)
  assert.match(await set({ format: 'tape' }, false), /格式/)
  assert.match(await set({ what: 'everything' }, false), /录音内容/)
  s = await set({ folder, format: 'wav' })
  assert.deepEqual([s.record.folder, s.record.settings.what], [folder, 'both'])

  const near = (a, b) => Math.abs(a - b) < b * .25
  // Loudness of the tones when alone, to compare the mix with.
  let file = await take({ what: 'music' })
  assert.equal(dirname(file), folder)
  assert.match(basename(file), /^录音 \d{4}-\d\d-\d\d \d\d\.\d\d\.\d\d.*\.wav$/)
  let wav = await readFile(file)
  const music = strength(wav, 440, 0)
  assert.ok(music.level > .02 && strength(wav, 330, 0).level < music.level / 30, 'music alone')
  assert.ok(music.seconds > 1.2 && music.seconds < 6, `${music.seconds} s`)
  wav = await readFile(await take({ what: 'voice' }))
  const voice = strength(wav, 330, 1)
  assert.ok(voice.level > .02 && strength(wav, 440, 1).level < voice.level / 30, 'voice alone, on both sides')
  wav = await readFile(await take({ what: 'both', voice: 50, music: 100 }))
  assert.ok(near(strength(wav, 440, 0).level, music.level) && near(strength(wav, 330, 0).level, voice.level / 2), 'both, the voice at half')
  // Too loud for the file: all of it is quieter by the same, and no other tones come up.
  wav = await readFile(await take({ what: 'both', voice: 300, music: 300 }))
  const [one, two] = [440, 330].map(t => strength(wav, t, 0).level)
  assert.ok(near(one / two, music.level / voice.level) && [110, 220, 550, 770, 880, 990].every(t => strength(wav, t, 0).level < one / 300), 'loud, and nothing but the two tones')
  await take({ what: 'split', voice: 100, music: 100 })
  const pair = (await readdir(folder)).filter(n => /人声|音乐/.test(n)).sort()
  assert.equal(pair.length, 2, pair.join())
  for (const name of pair) {
    wav = await readFile(join(folder, name))
    const [own, other] = name.includes('人声') ? [330, 440] : [440, 330]
    assert.ok(strength(wav, own, 0).level > 30 * strength(wav, other, 0).level, name)
  }
  console.log(`voice, music, both and apart; ${music.rate} Hz, ${music.bits} bits`)

  // One microphone for all that listens, and how loud it is.
  assert.equal((await state()).record.mics.length, 0, 'nobody asked yet')
  await act('devices')
  s = await until(s => s.record.mics.length > 0, 'microphones')
  assert.deepEqual([s.record.mics.length, s.record.usual_mic, s.record.settings.mic], [2, s.record.mics[0], ''])
  s = await set({ mic: s.record.mics[1] })
  assert.equal(s.record.settings.mic, s.record.mics[1])
  const level = async () => {
    const reader = (await fetch(base + '/api/microphone')).body.getReader(), { value } = await reader.read()
    await reader.cancel()
    return JSON.parse(Buffer.from(value).toString().match(/data: (.*)\n\n/)[1])
  }
  s = await act('test', { on: true })
  assert.equal(s.record.testing, true)
  await sleep(300)
  const loud = await level()
  assert.ok(loud > 50 && loud <= 100, `level ${loud}`)
  s = await act('test', { on: false })
  assert.equal(s.record.testing, false)
  await sleep(1300)
  assert.equal(await level(), null, 'closed again')
  await act('devices')
  await set({ mic: '' })
  console.log('microphones, their level and the choice ok')

  // The other formats are made from the lossless recording, which goes away then.
  const magic = { flac: b => b.toString('latin1', 0, 4) === 'fLaC', mp3: b => b.toString('latin1', 0, 3) === 'ID3' || b[0] === 0xff && b[1] >= 0xe0, aac: b => b.toString('latin1', 4, 8) === 'ftyp', alac: b => b.toString('latin1', 4, 8) === 'ftyp' }
  const usable = Object.fromEntries(s.transfers.formats.map(f => [f.id, f.usable]))
  for (const [format, test] of Object.entries(magic)) {
    if (usable[format] === false) { console.log(format, 'cannot be made here'); continue }
    await take({ what: 'both', format }, 900)
    const end = { flac: '.flac', mp3: '.mp3', aac: '.m4a', alac: '.m4a' }[format]
    let made
    for (let i = 0; i < 200 && !made; i++, await sleep(100)) {
      const names = await readdir(folder), found = names.filter(n => n.endsWith(end) && !n.includes('.lxpart'))
      const one = found.find(n => !names.includes(n.slice(0, -end.length) + '.wav') && !seen.has(n))
      if (one && (await stat(join(folder, one))).size > 2000) made = one
    }
    assert.ok(made, `${format}: ${(await readdir(folder)).join()} ${(await state()).status_message}`)
    seen.add(made)
    assert.ok(test(await readFile(join(folder, made))), format + ' is what it says')
    console.log(`${format} ok`)
  }

  // One recording at a time, and none without the plugin.
  await act('toggle')
  await until(s => s.record.started > 0, 'started by the switch')
  assert.match(await act('start', {}, false), /正在录音/)
  await command('toggle-plugin', { plugin_id: 'lyrics.recorder' })
  s = await until(s => !s.record.on, 'ended with the plugin')
  assert.equal(s.record.enabled, false)
  assert.match(await act('start', {}, false), /停用/)
  await command('toggle-plugin', { plugin_id: 'lyrics.recorder' })
  console.log('settings, switch and errors ok')
} finally {
  child.kill()
  await sleep(300)
  await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
