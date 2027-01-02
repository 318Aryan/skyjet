// ChatGPT's listening from end to end without the app: the real app/src/ear.rs and ui/src/ear.ts, with the page in a hidden, muted Edge.
// node ear.mjs <test program> <folder whose "codex" is signed in> <16 kHz clips...>. The clips go to OpenAI: computer voices only.
import http from 'node:http'; import { spawn } from 'node:child_process'; import { readFileSync, mkdtempSync } from 'node:fs'; import { stripTypeScriptTypes } from 'node:module'; import { tmpdir } from 'node:os'; import { join } from 'node:path'
const [exe, data, ...clips] = process.argv.slice(2)
const code = stripTypeScriptTypes(readFileSync(new URL('../../ui/src/ear.ts', import.meta.url), 'utf8').replace(/^import .*$/gm, '')).replace('export const', 'const')
const page = `<script type="module">const invoke = (_, a) => fetch('/say', { method: 'POST', body: JSON.stringify(a) })
const listen = (_, f) => { new EventSource('/orders').onmessage = e => f({ payload: JSON.parse(e.data) }) }
${code}
hear()</script>`
let out, app
const srv = http.createServer((q, r) => {
  if (q.url === '/orders') { r.writeHead(200, { 'content-type': 'text/event-stream' }); r.flushHeaders(); out = r; return start() }
  if (q.url === '/say') { let b = ''; q.on('data', d => b += d); q.on('end', () => { app.stdin.write(b + '\n'); r.end() }); return }
  r.writeHead(q.url === '/' ? 200 : 404, { 'content-type': 'text/html' }); r.end(q.url === '/' ? page : '')
}).listen(0, '127.0.0.1', () => { edge = spawn('C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', ['--headless=new', '--mute-audio', '--user-data-dir=' + mkdtempSync(join(tmpdir(), 'ear-')), `http://127.0.0.1:${srv.address().port}/`], { stdio: 'ignore' }) })
let edge
function start() {
  if (app) return
  app = spawn(exe, ['ear::tests::live', '--exact', '--ignored', '--nocapture'], { env: { ...process.env, EAR_DATA: data, EAR_CLIPS: clips.join(';') }, stdio: ['pipe', 'pipe', 'inherit'] })
  let buf = ''
  app.stdout.on('data', d => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const l = buf.slice(0, i); buf = buf.slice(i + 1); if (l.startsWith('PAGE ')) out.write(`data: ${l.slice(5)}\n\n`); else if (l.trim()) console.log(l) } })
  app.on('exit', c => { edge.kill(); process.exit(c ?? 1) })
}
