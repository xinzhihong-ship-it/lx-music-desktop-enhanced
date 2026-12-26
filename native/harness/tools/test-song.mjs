// A folder with songs for the scripts that need something to play: tones of 12 seconds, each named "title - singer".
import { mkdir, writeFile } from 'node:fs/promises'
import { join } from 'node:path'

export async function songs(folder, names = ['第一首 - 甲', '第二首 - 乙'], seconds = 12) {
  await mkdir(folder, { recursive: true })
  for (const [n, name] of names.entries()) {
    const rate = 44100, count = rate * seconds, wav = Buffer.alloc(44 + count * 2)
    wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22)
    wav.writeUInt32LE(rate, 24); wav.writeUInt32LE(rate * 2, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(count * 2, 40)
    for (let i = 0; i < count; i++) wav.writeInt16LE(Math.round(3000 * Math.sin(2 * Math.PI * (300 + n * 110) * i / rate)), 44 + i * 2)
    await writeFile(join(folder, name + '.wav'), wav)
  }
  return folder
}
