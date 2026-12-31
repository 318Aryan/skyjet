// What Skyjet's own hearing makes of the spoken requests, on this PC only. node hear.mjs <bench_voice.exe> <heard.json>
import { execFileSync } from 'node:child_process'; import { mkdtempSync, writeFileSync } from 'node:fs'; import { tmpdir } from 'node:os'; import { join } from 'node:path'; import { TASKS } from './tasks.mjs'
const [exe, out] = process.argv.slice(2), dir = mkdtempSync(join(tmpdir(), 'skyjet-say-')), wav = (i) => join(dir, i + '.wav')
writeFileSync(join(dir, 'say.txt'), TASKS.map((t) => t[2]).join('\r\n'))
execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(import.meta.dirname, 'say.ps1'), dir])
const log = execFileSync(exe, ['say', ...TASKS.map((_, i) => wav(i))], { cwd: join(import.meta.dirname, '../../crates/skyfall-voice'), encoding: 'utf8', maxBuffer: 1e8 })
const heard = {}, plain = (s) => s.toLowerCase().replace(/[^a-z0-9 ]/g, '').split(' ').filter(Boolean).join(' '); let same = 0
for (const part of log.split(/^(?=.*\.wav: onset)/m).filter((p) => /\.wav: onset/.test(p))) {
  const [name, , said] = TASKS[+part.match(/(\d+)\.wav: onset/)[1]], finals = {}
  for (const l of part.split('\n').filter((l) => l.includes('"final"'))) { const e = JSON.parse(l.slice(l.indexOf('{'))); finals[e.utterance] = e.text }
  heard[name] = Object.values(finals).join(' ')
  if (plain(heard[name]) === plain(said)) same++; else console.log(`${name}\n  said:  ${said}\n  heard: ${heard[name]}`)
}
writeFileSync(out, JSON.stringify(heard, null, 1)); console.log(`${same} of ${TASKS.length} word for word`)
