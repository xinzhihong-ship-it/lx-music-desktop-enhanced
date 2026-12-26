// Writes the signed list of a release, which every player reads to find out about it.
//   LX_UPDATE_PEM=<private key> node tools/update-index.mjs <release> <date> <page> <notes.txt> <out.json> kind=file=url …
// kind is windows-x64, macos-arm64 or android. The number has to be RELEASE of the program inside, see
// crates/lx-contract/src/update.rs. The key is never part of the repository; whoever has it can update every player.
import { createHash, createPublicKey, createSign, createVerify } from 'node:crypto'
import { readFile, writeFile } from 'node:fs/promises'

const [release, date, page, notes, out, ...packages] = process.argv.slice(2)
const say = text => { console.error(text); process.exit(1) }
if (!packages.length || !process.env.LX_UPDATE_PEM) say('LX_UPDATE_PEM=<key> node update-index.mjs <release> <date> <page> <notes.txt> <out.json> kind=file=url …')
if (!/^\d+$/.test(release) || !/^\d{4}-\d\d-\d\d$/.test(date) || !page.startsWith('https://')) say('release, date or page')
const source = await readFile(new URL('../crates/lx-contract/src/update.rs', import.meta.url), 'utf8')
if (source.match(/RELEASE: u32 = (\d+)/)?.[1] !== release) say(`RELEASE in the source is not ${release}`)
const files = {}
for (const one of packages) {
  const [kind, file, url] = one.split(/=(.*?)=(.*)/s)
  if (!['windows-x64', 'macos-arm64', 'android'].includes(kind) || !url?.startsWith('https://')) say(one)
  const data = await readFile(file)
  files[kind] = { url, size: data.length, sha256: createHash('sha256').update(data).digest('hex') }
}
const data = JSON.stringify({ release: +release, title: `预览版 ${release}`, date, notes: (await readFile(notes, 'utf8')).trim(), page, files })
const key = await readFile(process.env.LX_UPDATE_PEM, 'utf8'), signature = createSign('sha256').update(data).sign(key, 'base64')
// Players only know the one public key.
const runtime = await readFile(new URL('../crates/lx-runtime/src/update.rs', import.meta.url), 'utf8'), known = runtime.match(/const KEY: &str = "([^"]+)"/)[1]
if (createPublicKey(key).export({ type: 'spki', format: 'der' }).toString('base64') !== known) say('this is not the key the players know')
if (!createVerify('sha256').update(data).verify(createPublicKey(key), signature, 'base64')) say('the signature does not hold')
await writeFile(out, JSON.stringify({ format: 1, data, signature }, null, 1) + '\n')
console.log(`${out}: ${Object.entries(files).map(([k, f]) => `${k} ${f.size}`).join(', ')}`)
