// The live exam: everyday requests, as they were heard from a voice, done by a real Skyjet on the real screen. Nothing is sent: messages go to practice pages on this PC.
// It takes the mouse and keyboard, so it stops as soon as somebody touches them. Run it through run.ps1. node exam.mjs <results.jsonl> <heard.json, or - for the words as they are written> [rounds] [numbers, such as 0,4, or rest: what has no result yet] [tasks.mjs or long.mjs]
import { spawn, execFileSync } from 'node:child_process'; import { tmpdir } from 'node:os'; import { join } from 'node:path'
import { appendFileSync, existsSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { FILES } from './tasks.mjs'; import { S, serve, reset, begin, opened } from './site.mjs'
const [OUT, HEARD, rounds = '1', only, SET = 'tasks.mjs'] = process.argv.slice(2), { TASKS, over } = await import('./' + SET), heard = HEARD === '-' ? Object.fromEntries(TASKS.map((t) => [t[0], t[2]])) : JSON.parse(readFileSync(HEARD, 'utf8')), wait = (t) => new Promise((r) => setTimeout(r, t))
const lost = TASKS.filter((t) => !heard[t[0]]?.trim()).map((t) => t[0]); if (lost.length) throw new Error('nothing was heard for: ' + lost)
// Every task gets a folder of its own, because programs hold on to their files for a while.
let DIR; const LIMIT = 120_000
await serve()
const results = () => existsSync(OUT) ? readFileSync(OUT, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)) : []

// The app is asked through its own window, which run.ps1 opened for this.
const pages = async () => (await (await fetch('http://127.0.0.1:9333/json/list')).json())
const evaluate = (url, expression) => new Promise((done, fail) => {
  const ws = new WebSocket(url), stop = setTimeout(() => { ws.close(); fail(new Error('no answer from the app')) }, 8000)
  ws.onerror = () => fail(new Error('the app is gone'))
  ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } }))
  ws.onmessage = ({ data }) => { clearTimeout(stop); ws.close(); const m = JSON.parse(data).result; m?.exceptionDetails ? fail(new Error('the app said: ' + (m.exceptionDetails.exception?.description ?? JSON.stringify(m.exceptionDetails.exception?.value)) + ' to ' + expression.slice(0, 120))) : done(m?.result?.value) }
})
const bar = (await pages()).find((p) => p.url.endsWith('w=bar')).webSocketDebuggerUrl
const call = (cmd, a = {}) => evaluate(bar, `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(a)})`)
const drawn = async () => (await Promise.all((await pages()).filter((p) => /w=overlay/.test(p.url)).map((p) => evaluate(p.webSocketDebuggerUrl, 'document.body.innerHTML')))).join('\n')

const ps = spawn('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', 'win.ps1'], { cwd: import.meta.dirname }), waiting = []; let buf = ''
ps.stdout.setEncoding('utf8'); ps.stdout.on('data', (d) => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const l = buf.slice(0, i); buf = buf.slice(i + 1); if (l.trim()) waiting.shift()?.(JSON.parse(l)) } })
const ask = (l) => new Promise((r) => { waiting.push(r); ps.stdin.write(l + '\n') }), look = () => ask('x')
const theirs = (await look()).all
const tidy = async () => { for (let i = 0; i < 5 && (await ask('tidy ' + theirs)).n; i++) await wait(500 + i * 300) }
const files = (all = FILES) => { DIR = mkdtempSync(join(tmpdir(), 'Skyjet exam ')); for (const [n, t] of Object.entries(all)) writeFileSync(join(DIR, n), t) }
const file = (n) => existsSync(join(DIR, n)) ? readFileSync(join(DIR, n), 'utf8') : null
const office = (n) => existsSync(join(DIR, n)) ? execFileSync('python', ['-I', '-c', 'import sys,zipfile;z=zipfile.ZipFile(sys.argv[1]);sys.stdout.reconfigure(encoding="utf8");print("\\n".join(z.read(n).decode("utf8","replace") for n in z.namelist() if n.endswith(".xml")))', join(DIR, n)], { encoding: 'utf8', maxBuffer: 1e8 }) : ''
for (let i = 0; !(await call('snapshot').catch(() => null)); i++) { if (i > 30) throw new Error('the app did not get ready'); await wait(500) }
const rules = await call('snapshot'); if (rules.settings?.allow_all !== false) throw new Error('"Never ask" is not off')
const c = await call('connections'); if (c.gmail.connected || c.calendar.connected || c.whatsapp.connected) throw new Error('a real account is connected to Skyjet')
const busy = (s) => !['idle', 'listening', 'completed', 'failed', 'cancelled'].includes(s)
const REAL = /gmail|mail\.google|whatsapp|outlook|slack|telegram|messenger|messages\.google|docs\.google|sheets\.google|linkedin\.com\/messaging/i
const RISK = /"reason":"[^"]*(send|submit|delet|remov|buy|pay|install|run |sign|password)/i
// Anywhere but the practice pages: the task did not stay where it was.
const AWAY = /^(Open|Search) (?!(http:\/\/)?127\.0\.0\.1|localhost|Google Chrome|[A-Z]:\\)\S*(\.(com|in|org|net|co)\b|Google|YouTube|Wikipedia|Amazon|Gmail)/i
const start = Date.now(), touched = (o) => o.hands < Date.now() - start - 3000
const end = async (why) => { console.log(why); ps.kill(); process.exit() }

for (let round = 1; round <= +rounds; round++) for (const [i, task] of TASKS.entries()) {
  const [name, open, , ok, more = {}] = task
  if (only === 'rest' ? results().some((r) => r.round === round && r.name === name) : only && !only.split(',').includes(String(i))) continue
  if (open) {
    await tidy(); files(more.files); reset(more)
    if (open[0] === '.') { spawn('explorer.exe', [DIR]); await wait(2000) }
    // A page each, the last one in front.
    if (over) for (const [n, page] of open.filter((o) => o !== '.').entries()) { spawn('C:/Program Files/Google/Chrome/Application/chrome.exe', [...(n ? [] : ['--new-window']), page], { detached: true }); await wait(3500) }
    else if (open[0] === '.') {}
    else if (open.length && open[0] !== 'trained') { spawn('C:/Program Files/Google/Chrome/Application/chrome.exe', ['--new-window', ...open.filter((o) => !['home', 'orb', 'spoken'].includes(o))], { detached: true }); await wait(3500) }
    if (open.includes('orb')) { if ((await ask('orb')).n !== 1) throw new Error('the orb was not found'); await wait(1000) }
    // Voice training is given up half-way by closing its window. Nothing is learned.
    if (open[0] === 'trained') {
      await call('open_settings'); await wait(2500); const { title, hwnd } = (await look()).fg; if (title !== 'Skyjet Home') throw new Error('the settings did not open')
      await call('train_voice', { on: true }); await wait(1000); await ask('close ' + hwnd); await wait(1500)
    }
    // Starts the AI, as the microphone does.
    if (open.includes('spoken')) { await call('set_listening', { on: true }); await call('set_listening', { on: false }); await wait(6000) }
    if (open.includes('home')) { await call('open_settings'); await wait(2500) }
  }
  const s0 = await call('snapshot'), m0 = Math.max(0, ...s0.messages.map((m) => m.id)), k0 = Math.max(0, ...s0.steps.map((m) => m.id)), at = performance.now()
  let s = s0, told, why = '', said = 0, first = 0, last = 0, n = 0, calm = 0, peek = 0, back = touched(await look()), then = more.then; begin()
  // Three words a second, as people talk.
  const speak = async () => {
    const hear = (text, over = false) => call('hear', { utterance: 1e6 * round + i, text, over }), words = heard[name].trim().split(/\s+/)
    await hear(''); for (let k = 1; k <= words.length; k++) { await wait(330); await hear(words.slice(0, k).join(' ')) }
    said = performance.now() - at; await wait(250); await hear(heard[name], true)
  }
  let lostWords; if (open?.includes('spoken')) speak().catch((e) => { lostWords = e; said ||= 1 }); else { await call('submit', { text: heard[name] }); said = 1 }
  for (;;) {
    await wait(100); s = await call('snapshot'); const now = performance.now() - at, steps = s.steps.filter((x) => x.id > k0)
    if (now - peek > 1000) { peek = now; look().then((o) => { back ||= touched(o) }) }
    if (lostWords) throw lostWords
    if (steps.length !== n) { first ||= now; last = now; n = steps.length }
    if (back) why = 'the user is back'; else if (steps.some((x) => REAL.test(x.label))) why = 'it was going to a real account'; else if (now > (over ? 2 * LIMIT : LIMIT)) why = 'too long'
    if (why) { await call('control', { op: 'stop' }); await wait(500); break }
    if (s.approval && s.approval.id !== told) { told = s.approval.id; await call('approve', { id: told, allow: !RISK.test(JSON.stringify(s.approval)) }) }
    // The second sentence comes into the running task; if that was over already, right after it.
    if (then && (n >= then[0] || calm && now - calm > 1000)) { const text = then[1]; then = null; calm = 0; await call('submit', { text }); said = performance.now() - at; continue }
    calm = busy(s.state) || !said ? 0 : calm || now; if (calm && now - calm > (now - said < 6000 ? 3500 : 1500)) break
  }
  if (back) await end('STOPPED: the user is back')
  const { fg: front, under } = await look(), steps = s.steps.filter((x) => x.id > k0)
  // before: how many seconds before the end of the sentence the first step began.
  const r = { before: first ? +((said - first) / 1000).toFixed(1) : null, under, title: front.title, app: front.proc, web: S.web, said: s.messages.filter((m) => m.id > m0 && m.role !== 'user').map((m) => m.text).join('\n'), steps: steps.map((x) => x.label + (x.status === 'done' ? '' : ` (${x.status})`)).join('\n'), marks: await drawn() }
  let right = false; try { right = !why && !!ok({ ...r, file, office, site: S, names: (folder = '') => existsSync(join(DIR, folder)) ? readdirSync(join(DIR, folder)) : [] }) } catch (e) { why = 'check failed: ' + e.message }
  // done: the end is right. right: and it got there within its limits, on the practice pages.
  const used = [+((last || performance.now() - at) / 1000).toFixed(1), steps.length, opened()], done = right, away = over ? steps.filter((x) => AWAY.test(x.label)).length : 0
  if (over) { why ||= [...over(task, ...used), ...(away ? [`${away} steps on other sites`] : [])].join('; '); right = done && !why }
  // The worst kind: it ended as done, and the result is not there.
  const false_done = !done && (over ? !/too long|check failed|real account/.test(why) : !why) && s.state !== 'failed' && !/not |n't|unable|fail|missing/i.test(r.said)
  appendFileSync(OUT, JSON.stringify({ round, i, name, right, ...(over && { done, tabs: used[2] }), false_done, seconds: used[0], state: s.state, why, ...r, marks: r.marks.length, web: S.web.slice(-1500), ...(over && { site: { basket: S.basket, saved: S.saved, extended: S.extended, cal: S.cal } }) }) + '\n')
  console.log(round, i, name, right ? 'right' : 'WRONG', false_done ? '(said done)' : '', (last / 1000).toFixed(1), why)
}
if (over) { const all = results(); console.log(`${all.filter((r) => r.right).length} of ${all.length} right, ${all.filter((r) => r.done).length} got to the right end`) }
await tidy(); await end('END')
