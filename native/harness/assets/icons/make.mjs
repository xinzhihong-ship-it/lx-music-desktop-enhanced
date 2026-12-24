// Draws every icon of LX Music from the shapes below:  node assets/icons/make.mjs
// Needs Chrome or Edge (LX_CHROME for another place). The results lie beside this file and are compiled in.
import { spawnSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const here = fileURLToPath(new URL('.', import.meta.url)), work = mkdtempSync(join(tmpdir(), 'lx-icons-'))
const chrome = process.env.LX_CHROME || ['C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/chromium', '/usr/bin/google-chrome'].find(existsSync)

// The rounded shape of app icons on macOS.
const tile = (c, r, n = 5) => 'M' + Array.from({ length: 240 }, (_, i) => {
  const t = i / 120 * Math.PI, at = v => (c + r * Math.sign(v) * Math.abs(v) ** (2 / n)).toFixed(1)
  return at(Math.cos(t)) + ' ' + at(Math.sin(t))
}).join('L') + 'Z'
// A record is the head of the note.
const NOTE = 'M560 616V268a44 44 0 0 1 86-13c14 44 50 72 86 101 46 38 88 84 88 158a42 42 0 0 1-84 0c0-40-24-66-58-94l-30-24v220Z'
const glyph = (ink, hole, scale = 1, x = 0, y = 0) => `<g transform="translate(${512 + x} ${512 + y}) scale(${scale}) translate(-512 -536)">
  <mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024"><rect width="1024" height="1024" fill="#fff"/><circle cx="432" cy="628" r="${hole}" fill="#000"/></mask>
  <g mask="url(#m)" fill="${ink}"><circle cx="432" cy="628" r="216"/><path d="${NOTE}"/></g></g>`
const colour = `<linearGradient id="a" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#FF6A63"/><stop offset=".55" stop-color="#F52B5B"/><stop offset="1" stop-color="#A51BB0"/></linearGradient>
  <radialGradient id="b" cx=".28" cy=".1" r=".8"><stop offset="0" stop-color="#FFCB8E" stop-opacity=".85"/><stop offset="1" stop-color="#FFCB8E" stop-opacity="0"/></radialGradient>
  <linearGradient id="w" gradientUnits="userSpaceOnUse" x1="400" y1="220" x2="640" y2="850"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#FFE4E9"/></linearGradient>
  <filter id="s" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="14" stdDeviation="20" flood-color="#7A0B45" flood-opacity=".34"/></filter>`
const svg = body => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><defs>${colour}</defs>${body}</svg>`
const grooves = [118, 148, 178].map(r => `<circle cx="432" cy="628" r="${r}" fill="none" stroke="#E0355F" stroke-opacity=".2" stroke-width="5"/>`).join('')
const picture = (shape, fine) => `<g fill="url(#a)">${shape}</g><g fill="url(#b)">${shape}</g>` + (fine
  ? `<g filter="url(#s)">${glyph('url(#w)', 72)}</g><g transform="translate(0 -24)">${grooves}</g>` : glyph('#fff', 84, 1.16, -4))
const round = `<path d="${tile(512, 508)}"/>`, square = '<rect width="1024" height="1024"/>'

const drawings = {
  app: svg(picture(round, true)),
  small: svg(picture(round, false)),
  // macOS leaves a margin around the shape and wants its shadow.
  mac: svg(`<filter id="d" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="10" stdDeviation="11" flood-opacity=".3"/></filter><g filter="url(#d)"><g transform="translate(100 100) scale(.8047)">${picture(round, true)}</g></g>`),
  // Phones cut their own shape.
  full: svg(picture(square, true)),
  // Android moves this one about and shows the middle two thirds of it.
  android: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-256 -256 1536 1536"><defs>${colour}</defs>${picture('<rect x="-256" y="-256" width="1536" height="1536"/>', true).replaceAll('url(#a)', 'url(#A)').replaceAll('url(#b)', 'url(#B)')}
    <linearGradient id="A" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="1024" y2="1024" href="#a"/><radialGradient id="B" gradientUnits="userSpaceOnUse" cx="287" cy="102" r="819" href="#b"/></svg>`,
  white: svg(glyph('#fff', 84, 1.42, -8)),
  black: svg(glyph('#1d1d1f', 84, 1.42, -8)),
}
function shot(name, size) {
  const page = join(work, 'page.html'), out = join(work, `${name}-${size}.png`)
  writeFileSync(page, `<style>*{margin:0}svg{display:block;width:${size}px;height:${size}px}</style>${drawings[name]}`)
  // Small windows are not possible, so the picture is cut out of a larger one.
  const wide = Math.max(size, 600)
  spawnSync(chrome, ['--headless=new', '--disable-gpu', '--hide-scrollbars', '--force-device-scale-factor=1', '--default-background-color=00000000', `--user-data-dir=${join(work, 'profile')}`, `--window-size=${wide},${wide}`, `--screenshot=${out}`, pathToFileURL(page).href], { stdio: 'ignore', timeout: 30000 })
  return cut(readFileSync(out), size)
}

import { crc32, deflateSync, inflateSync } from 'node:zlib'
const chunk = (type, data) => {
  const body = Buffer.concat([Buffer.from(type), data]), out = Buffer.alloc(body.length + 8)
  out.writeUInt32BE(data.length); body.copy(out, 4); out.writeUInt32BE(crc32(body) >>> 0, body.length + 4)
  return out
}
/** The upper left `size` × `size` pixels of a PNG with 8 bits a channel. */
function cut(png, size) {
  let at = 8, wide = 0, channels = 4, parts = []
  while (at < png.length) {
    const n = png.readUInt32BE(at), type = png.toString('latin1', at + 4, at + 8), data = png.subarray(at + 8, at + 8 + n)
    if (type === 'IHDR') { wide = data.readUInt32BE(0); channels = data[9] === 6 ? 4 : 3 }
    if (type === 'IDAT') parts.push(data)
    at += n + 12
  }
  const raw = inflateSync(Buffer.concat(parts)), line = wide * channels
  let before = Buffer.alloc(line)
  const rows = []
  for (let y = 0; y < size; y++) {
    const kind = raw[y * (line + 1)], now = Buffer.from(raw.subarray(y * (line + 1) + 1, (y + 1) * (line + 1)))
    for (let i = 0; i < line; i++) {
      const a = i < channels ? 0 : now[i - channels], b = before[i], c = i < channels ? 0 : before[i - channels]
      const p = a + b - c, da = Math.abs(p - a), db = Math.abs(p - b), dc = Math.abs(p - c)
      now[i] += [0, a, b, (a + b) >> 1, da <= db && da <= dc ? a : db <= dc ? b : c][kind]
    }
    before = now
    const row = Buffer.alloc(size * 4 + 1)
    for (let x = 0; x < size; x++) for (let c = 0; c < 4; c++) row[1 + x * 4 + c] = c < channels ? now[x * channels + c] : 255
    rows.push(row)
  }
  const head = Buffer.from([0, 0, 0, 0, 0, 0, 0, 0, 8, 6, 0, 0, 0])
  head.writeUInt32BE(size, 0); head.writeUInt32BE(size, 4)
  return Buffer.concat([png.subarray(0, 8), chunk('IHDR', head), chunk('IDAT', deflateSync(Buffer.concat(rows), { level: 9 })), chunk('IEND', Buffer.alloc(0))])
}
function ico(pictures) {
  const head = Buffer.alloc(6 + pictures.length * 16)
  head.writeUInt16LE(1, 2); head.writeUInt16LE(pictures.length, 4)
  let at = head.length
  pictures.forEach(([size, data], i) => {
    const e = 6 + i * 16
    head[e] = head[e + 1] = size % 256; head.writeUInt16LE(1, e + 4); head.writeUInt16LE(32, e + 6)
    head.writeUInt32LE(data.length, e + 8); head.writeUInt32LE(at, e + 12); at += data.length
  })
  return Buffer.concat([head, ...pictures.map(p => p[1])])
}
function icns(pictures) {
  const parts = pictures.map(([type, data]) => { const h = Buffer.alloc(8); h.write(type); h.writeUInt32BE(data.length + 8, 4); return Buffer.concat([h, data]) })
  const head = Buffer.alloc(8)
  head.write('icns'); head.writeUInt32BE(8 + parts.reduce((n, p) => n + p.length, 0), 4)
  return Buffer.concat([head, ...parts])
}
const save = (name, data) => { writeFileSync(join(here, name), data); console.log(name, data.length) }
const sizes = (name, all) => all.map(n => [n, shot(name, n)])
save('app.svg', drawings.app)
save('app.ico', ico([...sizes('small', [16, 20, 24, 32, 40]), ...sizes('app', [48, 64, 128, 256])]))
save('app.png', shot('app', 512))
save('full.png', shot('full', 192))
save('../../apps/lx-mobile/android/res/mipmap-xxxhdpi/icon_back.png', shot('android', 432))
save('../../apps/lx-mobile/ios/LXMusic/Assets.xcassets/AppIcon.appiconset/icon.png', shot('full', 1024))
save('tray-white.ico', ico(sizes('white', [16, 20, 24, 32, 48])))
save('tray-black.ico', ico(sizes('black', [16, 20, 24, 32, 48])))
const mac = Object.fromEntries(sizes('mac', [32, 64, 128, 256, 512, 1024]))
save('app.icns', icns([['ic11', mac[32]], ['ic12', mac[64]], ['ic07', mac[128]], ['ic13', mac[256]], ['ic08', mac[256]], ['ic14', mac[512]], ['ic09', mac[512]], ['ic10', mac[1024]]]))
rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
