// Development only: stands in for the Rust side in a plain browser; `emit(event)` in its console plays any event. `?s=running|approval|clarify|done|guide|draw|shapes&theme=dark`, `&long` for a long text to approve, `&fail` for errors, `&room=left,right,top,bottom` for the orb near an edge
import type { Commands, Connected, Connecting, Provider, ProviderStatus, Settings, Snapshot, Step, UiEvent } from './ipc'

const q = new URLSearchParams(location.search)
const scene = q.get('s')
let models = q.get('models') ?? 'done'
const on = new Set<(e: UiEvent) => void>()
const emit = (e: UiEvent) => on.forEach((f) => f(e))
Object.assign(globalThis, { emit, parts: 0 })

const settings: Settings = {
  theme: q.get('theme') ?? 'system', mode: 'execute', model: q.get('model') ?? 'claude-opus-5-6', openai_model: '', other_model: '', provider: (q.get('provider') ?? 'claude_code') as Provider, paid_extra: false,
  shortcut: 'Ctrl+Alt+Space', stop_shortcut: 'Ctrl+Alt+Backspace', listen_shortcut: 'Ctrl+Alt+S', listen_mode: q.get('listen') ?? 'toggle', screen_capture: true, camera: false, second_look: true, allow_all: q.has('unasked'), countdown: false, typing: q.has('typing'), instructions: '', pace: 'fast', cloud_listening: q.has('cloud'), cloud_limit: 0.5,
  voice: { model_dir: '', input_device: null, sensitivity: 0.5, secondary_enabled: true, verify_speaker: false, snap: false, language: q.get('speaks') ?? 'hi' },
  blocked_apps: ['1password', 'bitwarden', 'keepass'], private_apps: ['1password', 'bitwarden', 'keepass', 'protonpass'], onboarded: true,
}
const steps: Step[] = [
  { id: 2, label: 'Open Notepad', status: 'done', detail: null, ms: 412 },
  { id: 12, label: 'Open Downloads', status: 'done', detail: null, ms: 84 },
  { id: 13, label: 'Search for invoice files', status: 'done', detail: '14 files', ms: 212 },
  { id: 15, label: 'Create folder Invoices 2026', status: 'unverified', detail: 'The folder did not appear in time', ms: 1530 },
  { id: 16, label: 'Move acme-1042.pdf', status: scene === 'done' ? 'done' : 'running', detail: null, ms: scene === 'done' ? 61 : null },
]
const goal = 'Sort the invoices'
const task = 'Move this year’s invoices from Downloads into one folder'
const live = scene === 'running' || scene === 'approval'
const snapshot: Snapshot = {
  recording: scene === 'recording' ? 12 : 0,
  state: scene === 'running' ? 'executing' : scene === 'approval' ? 'awaiting_approval' : scene === 'done' ? 'completed' : scene === 'listening' ? 'listening' : 'idle',
  task: live || scene === 'done' ? goal : null, progress: scene === 'running' ? '3 of 14' : null, listening: scene === 'listening', settings,
  messages: live || scene === 'done' ? [
    { id: 1, role: 'user', text: 'Open Notepad' },
    { id: 11, role: 'user', text: task },
    { id: 14, role: 'assistant', text: 'I found 14 invoices dated 2026. I am putting them in Downloads\\Invoices 2026.' },
    ...(scene === 'done' ? [{ id: 17, role: 'assistant' as const, text: 'All 14 invoices are now in Downloads\\Invoices 2026. Windows was slow to show the new folder, so check that it is there.' }] : []),
  ] : [],
  steps: live || scene === 'done' ? steps : [],
  approval: scene !== 'approval' && scene !== 'send' ? null : scene === 'send' ? { id: 9, reason: 'Click "Send" in Inbox', detail: 'In Inbox (chrome)', at: { x: 80, y: 300, w: 120, h: 44 }, seconds: q.has('count') ? 6 : null } : q.has('long') ? { id: 9, reason: 'This sends an email to priya@flipi.example', detail: `Subject: Invoices for 2026\n\nHi Priya,\n\n${'The invoices for this year are now in one folder, sorted by month. Please check the totals before Friday, because the accountant closes the books that evening.\n\n'.repeat(18)}Thanks,\nSam`, at: null, seconds: null } : { id: 9, reason: 'This replaces 2 files that already exist', detail: 'Move acme-1042.pdf and acme-1043.pdf to\nC:\\Users\\Sam\\Downloads\\Invoices 2026', at: null, seconds: null },
}
let memory = [
  { kind: 'alias', id: 1, key: 'the deck', value: 'C:\\Work\\Q3 review.pptx' }, { kind: 'alias', id: 2, key: 'music', value: 'Spotify' },
  { kind: 'workflow', id: 3, key: 'Morning setup', value: '[]' },
  { kind: 'mistake', id: 4, key: 'open the calendar', value: '{"did":["Open Calculator"],"wanted":"open Google Calendar"}' },
]
let browser = q.has('linked'), gemini = q.has('cloud')
let enrolled = false, nextId = 100
const soon = (h: number) => Math.round(Date.now() / 1000 + h * 3600)
const status = (p: Partial<ProviderStatus>): ProviderStatus => ({ installed: true, connected: false, account: null, plan: null, problem: null, usage: null, cost: null, last_limit: null, ...p })
const providers: Record<Provider, ProviderStatus> = {
  gemini: status({}), grok: status({}), local: status({ installed: q.has('ollama'), connected: q.has('ollama') }),
  claude_code: q.has('noclaude') ? status({ installed: false }) : q.has('out') ? status({}) : status({ connected: true, account: 'sam@flipi.example', plan: 'pro', usage: { windows: [{ label: '5 hours', used_percent: 34, resets_at: soon(3) }, { label: 'Week', used_percent: 12, resets_at: soon(90) }], exhausted: false, paid: false } }),
  chatgpt: q.has('full') ? status({ connected: true, account: 'sam@flipi.example', plan: 'plus', usage: { windows: [{ label: 'Week', used_percent: 100, resets_at: soon(50) }], exhausted: true, paid: true }, last_limit: [soon(-1), 'You have reached your usage limit.'] }) : status({ installed: !q.has('noclaude') }),
  api: status(q.has('key') ? { connected: true, cost: 0.42 } : {}), openai_api: status({}),
}
let signing: Connecting | null = null
const off = { connected: false, account: '', problem: null }
const links: Connected = { client: q.has('linked'), signing: null, gmail: q.has('linked') ? { ...off, connected: true, account: 'sam@flipi.example' } : off, calendar: off, whatsapp: off }
const m = (name: string, p50_ms: number, p95_ms: number, p99_ms: number) => ({ name, count: 412, p50_ms, p95_ms, p99_ms, max_ms: p99_ms * 1.4 })
const wait = (t: number) => new Promise((r) => setTimeout(r, t))
const state = (s: Snapshot['state'], t: string | null) => emit({ type: 'state', state: s, task: t, listening: false })

let allowed = { microphone: true, accessibility: false, screen: false }
const api: { [K in keyof Commands]: (a: any) => ReturnType<Commands[K]> | Promise<ReturnType<Commands[K]>> } = {
  snapshot: () => snapshot,
  submit: async ({ text }) => {
    if (q.has('fail')) throw 'Skyjet could not reach its engine. Try again in a moment.'
    const id = nextId++
    emit({ type: 'message', id, role: 'user', text, delta: false })
    state('executing', text)
    const step = { type: 'step', id, label: text, detail: null } as const
    emit({ ...step, status: 'running', ms: null })
    await wait(300)
    emit({ ...step, status: 'done', ms: 300 })
    state('completed', text)
  },
  set_listening: ({ on }) => emit({ type: 'state', state: on ? 'listening' : 'idle', task: null, listening: on }),
  control: ({ op }) => state(op === 'stop' ? 'cancelled' : op === 'pause' ? 'paused' : 'executing', task),
  approve: ({ id, allow }) => { document.title = `approve:${allow}`; emit({ type: 'approval_closed', id }); state(allow ? 'executing' : 'cancelled', task) },
  new_conversation: () => { snapshot.messages = []; snapshot.steps = [] },
  check_shortcut: ({ keys }) => { if (keys === 'Ctrl+S') throw `${keys} is used inside many apps and would stop working there. Add Alt or Shift.` },
  shortcut_status: () => ({ open: true, listen: !q.has('taken'), stop: true }),
  permissions: () => allowed, ask_permission: ({ which }) => { setTimeout(() => { allowed = { ...allowed, [which]: true } }, 1500) },
  open_page: () => {}, finish_setup: () => { document.title = 'finished' }, rehearse: ({ on: go }) => { if (go) setTimeout(() => emit({ type: 'partial', text: 'open calculator' }), 300) },
  setup_status: () => ({ required_bytes: models === 'none' ? 515315391 : 0, optional_bytes: models === 'none' ? 33782443 : 0, second: true, download: { active: models === 'busy', done: 310e6, total: 549097834, doing: 'Downloading', error: null }, voice: { ready: models === 'done', model: null, error: null } }),
  download_models: () => { models = 'busy'; setTimeout(() => { models = 'done' }, 2500) }, cancel_download: () => { models = 'none' },
  set_bar_parts: (a) => { Object.assign(globalThis, { parts: (globalThis as any).parts + 1, drawn: a.parts }); const [left, right, top, bottom] = (q.get('room') ?? '960,960,35,1005').split(',').map(Number) as [number, number, number, number]; return { left, right, top, bottom } },
  drag_bar: () => { document.title = 'drag' }, landed: ({ trip }) => { Object.assign(globalThis, { landed: performance.now() }); dispatchEvent(new CustomEvent('trip', { detail: { trip, out: false, at: null } })) },
  hide_bar: () => { document.title = 'hidden' }, open_settings: () => {},
  save_settings: ({ settings }) => emit({ type: 'settings', settings }),
  memory_list: ({ kind }) => memory.filter((x) => x.kind === kind),
  memory_put: ({ kind, key, value }) => { const id = nextId++; memory.push({ kind, id, key, value }); return id },
  memory_delete: ({ id }) => { memory = memory.filter((x) => x.id !== id) },
  memory_wipe: () => { memory = [] },
  run_workflow: () => {}, save_workflow: () => {},
  actions_log: () => steps.map((s, i) => ({ at: Date.UTC(2026, 11, 27, 9, 30, i * 4), label: s.label, status: s.status, origin: i ? 'claude' : 'voice' })),
  clear_log: () => {},
  diagnostics: () => ({
    metrics: [m('dispatch', 12, 38, 71), m('first_partial', 188, 274, 341), m('intent', 0.6, 2.1, 4.8), m('interruption', 96, 160, 204), m('shortcut', 21, 44, 63), m('stop', 3, 9, 14)],
    cpu_percent: 0.4, memory_mb: 212, voice: { ready: true, model: 'Parakeet TDT 0.6B v3', error: null },
    claude: { found: true, version: '3.0.4', error: null }, codex: '0.180.0',
    monitors: [{ index: 0, rect: { x: 0, y: 0, w: 2560, h: 1440 }, scale: 1.5, primary: true }, { index: 1, rect: { x: -1920, y: 120, w: 1920, h: 1080 }, scale: 1, primary: false }],
  }),
  claude_allowance: async () => { await wait(300); return [{ label: '5 hours', used_percent: 34, resets_at: soon(3) }, { label: 'Week', used_percent: 21, resets_at: null, resets: 'Jan 2, 2027, 2:30pm' }] },
  browser_status: () => ({ allowed: browser, connected: q.has('linked') ? [q.get('linked') || 'chrome'] : [], folder: 'C:\\Users\\sam\\AppData\\Local\\app.skyfall.desktop\\browser-extension' }),
  browser_allow: ({ on }) => { browser = on }, browser_show: () => {},
  input_devices: () => [{ id: 'a', name: 'Headset (Jabra Evolve2)' }, { id: 'b', name: 'Microphone Array' }],
  train_voice: ({ on: go }) => { if (go) setTimeout(() => emit({ type: 'partial', text: 'open you tube and play some music' }), 600) }, keep_voice_line: () => {}, finish_voice: async () => { await wait(500); enrolled = true }, delete_voice: () => { enrolled = false }, voice_enrolled: () => enrolled,
  listening_status: () => ({ key: gemini, used: 0.03, problem: null }),
  provider_status: async ({ provider }) => { await wait(120); return providers[provider as Provider] },
  connect: ({ provider }) => { signing = { provider, stage: 'sign_in', error: null }; setTimeout(() => { if (signing) { providers[provider as Provider] = status({ connected: true, account: 'sam@flipi.example', plan: 'plus' }); signing = { provider, stage: 'done', error: null }; settings.provider = provider; emit({ type: 'settings', settings: { ...settings } }) } }, 2500) },
  connecting: () => signing, cancel_connect: () => { signing = null },
  disconnect: ({ provider }) => { providers[provider as Provider] = status({}) },
  set_api_key: ({ provider }) => { if (provider === 'listening') { gemini = true; return } providers[provider as Provider] = status({ connected: true }); emit({ type: 'settings', settings: { ...settings, provider } }) },
  view: async () => { await wait(+(q.get('slow') ?? 60)); if (!q.has('bg')) throw 'no picture'; return (await fetch(q.get('bg')!)).arrayBuffer() },
  connections: () => structuredClone(links),
  connect_google: ({ service }) => { links.client = true; links.signing = { service, stage: 'sign_in', error: null }; setTimeout(() => { if (links.signing) { links[service as 'gmail'] = { ...off, connected: true, account: 'sam@flipi.example' }; links.signing = { service, stage: 'done', error: null } } }, 2500) },
  cancel_connection: () => { links.signing = null },
  connect_whatsapp: () => { if (q.has('fail')) throw 'Meta no longer accepts the access token.'; links.whatsapp = { ...off, connected: true, account: '+1 555 0100 (Flipi)' } },
  disconnect_service: ({ service }) => { if (service === 'whatsapp') links.whatsapp = off; else { links.gmail = links.calendar = off; links.client = false } },
  other_models: ({ provider }) => (provider === 'local' ? [['qwen3:8b', 'qwen3:8b']] : [['gemini-3.8-flash', 'gemini-3.8-flash']]),
  openai_models: () => [['gpt-6.3-astra', 'GPT-6.3-Astra'], ['gpt-6-luna', 'GPT-6-Luna']],
}

export const call = async (cmd: keyof Commands, args: unknown): Promise<any> => api[cmd](args)

export function listen(fn: (e: UiEvent) => void) {
  on.add(fn)
  return () => { on.delete(fn) }
}

if (scene === 'listening') {
  setTimeout(() => emit({ type: 'partial', text: 'open the quarterly report and move it to the' }), 200)
  // Syllables in phrases with pauses between them, over a quiet room. `&voice=silent|quiet|loud`
  const peak = { silent: 0.2, quiet: 0.52, loud: 0.92 }[q.get('voice') ?? 'loud'] ?? 0.2
  let t = 0
  setInterval(() => { t += 0.033; const talk = Math.sin(t * 1.3) > -0.4 ? Math.abs(Math.sin(t * 13) * Math.sin(t * 5.3 + 1)) ** 0.6 : 0; emit({ type: 'level', rms: 0.2 + Math.random() * 0.04 + (peak - 0.2) * talk }) }, 33)
}
if (scene === 'clarify') setTimeout(() => emit({ type: 'clarify', question: 'Which report?', options: ['Q3 report.docx', 'Q3 report final.docx', 'Quarterly report 2025.pdf'] }), 100)
if (scene === 'pointer') setTimeout(() => { state('executing', task); const go = (x: number, y: number, press = true) => emit({ type: 'pointer', x, y, to: null, press }); go(200, 120); setTimeout(() => go(640, 300), 700); setTimeout(() => go(420, 420), 1400) }, 100)
if (scene === 'draw') setTimeout(() => {
  state('executing', task)
  const path = (points: [number, number][], label: string | null = null, color: string | null = null, width: string | null = null) => {
    const [x, y] = [Math.min(...points.map((p) => p[0])), Math.min(...points.map((p) => p[1]))]
    return { rect: { x, y, w: Math.max(...points.map((p) => p[0])) - x + 1, h: Math.max(...points.map((p) => p[1])) - y + 1 }, shape: 'path', label, color, path: points, width }
  }
  emit({ type: 'overlay', marks: [
    path([[60, 420], [150, 330], [260, 350], [340, 240], [460, 200], [560, 90]], 'Station'),
    path([[60, 520], [200, 520], [200, 460], [420, 460], [420, 560]], 'Day 2', 'blue', 'thick'),
    path([[700, 80], [780, 60], [860, 80], [890, 130], [860, 180], [780, 200], [700, 180], [670, 130], [700, 80]], 'Old town', 'green'),
    path([[640, 300], [780, 300], [780, 360], [640, 360], [640, 300]], null, 'white', 'thin'), path([[710, 330]], '<b>Shop</b>', 'white'),
    path([[780, 330], [900, 330]], null, 'black', 'thin'), path([[885, 320], [900, 330], [885, 340]], null, 'black', 'thin'),
    path([[640, 430], [760, 510]], null, 'red', 'thick'), path([[760, 430], [640, 510]], null, 'red', 'thick'),
    path([[840, 470], [870, 500], [930, 420]], null, 'yellow'), path([[988, 30]], '10 out of 10', 'orange'), path([[900, 560], [990, 595]], 'Ends in the corner', 'yellow'),
  ] })
}, 100)
// Shapes and text, as after "sketch a Swiss railway clock" and a few changes. In a window of 1280 by 720.
if (scene === 'shapes') setTimeout(() => {
  document.body.style.background = q.get('bg') ?? 'linear-gradient(90deg, #fff 50%, #15171c 50%)'
  state('executing', task)
  let id = 0
  const add = (shape: string, path: [number, number][], more: object = {}) => {
    const [x, y] = [Math.min(...path.map((p) => p[0])), Math.min(...path.map((p) => p[1]))]
    return { id: ++id, shape, path, label: null, rect: { x, y, w: Math.max(...path.map((p) => p[0])) - x + 1, h: Math.max(...path.map((p) => p[1])) - y + 1 }, ...more }
  }
  const at = (a: number, r: number): [number, number] => [Math.round(230 + r * Math.sin(a)), Math.round(230 - r * Math.cos(a))]
  emit({ type: 'overlay', marks: [
    add('ellipse', [[60, 60], [400, 400]], { color: 'white', fill: true }),
    ...Array.from({ length: 12 }, (_, n) => add('line', [at((n * Math.PI) / 6, 160), at((n * Math.PI) / 6, 130)], { color: 'black', width: 'thick' })),
    add('line', [at(3.6, 30), at(5.3, 95)], { color: 'black', width: 'thick' }), add('line', [at(4, 30), at(0.9, 140)], { color: 'black', width: 'thick' }),
    add('line', [at(5.7, 40), at(2.6, 100)], { color: 'red' }), add('ellipse', [at(2.6, 100), at(2.6, 100)].map(([x, y], n) => [x + (n ? 12 : -12), y + (n ? 12 : -12)] as [number, number]), { color: 'red', fill: true }),
    add('text', [[230, 455]], { label: 'Swiss railway clock', size: 36, color: 'red' }),
    add('arrow', [[560, 160], [420, 200]], { label: 'Thicker marks', color: 'blue' }), add('arrow', [[560, 300], [560, 340]], { width: 'thick' }), add('arrow', [[640, 600], [700, 560], [800, 560], [900, 610]], { width: 'huge', color: 'purple' }),
    add('rect', [[700, 80], [900, 170]], { label: 'Before' }), add('rect', [[960, 80], [1160, 170]], { label: 'After', color: 'green', fill: true }), add('arrow', [[900, 125], [960, 125]], { color: 'gray', width: 'thin' }),
    add('polygon', [[760, 330], [840, 230], [920, 330]], { color: 'yellow', fill: true, label: '!' }), add('polygon', [[1000, 330], [1080, 230], [1160, 330]], { color: 'pink' }),
    add('text', [[1270, 420]], { label: 'At the edge', size: 48 }), add('text', [[640, 690]], { label: 'White on\nanything', size: 48, color: 'white' }), add('ellipse', [[1000, 4], [1100, 50]], { color: 'orange', label: 'At the top' }),
    { ...add('note', [[0, 0]]), path: [], label: 'Score: 0\n[x] Draw a face', rect: { x: 0, y: 0, w: innerWidth, h: innerHeight } },
  ] })
}, 100)
// `&bg=<url>`: a picture of an app to point into. `&marks=<json>`: what to point at.
if (scene === 'look') setTimeout(() => {
  document.body.style.background = `url(${q.get('bg')}) 0 0 / 100% 100%`
  state('executing', task)
  emit({ type: 'overlay', marks: JSON.parse(q.get('marks')!) })
}, 100)
if (scene === 'guide') setTimeout(() => {
  state('executing', task)
  emit({ type: 'overlay', marks: [
    { rect: { x: 80, y: 200, w: 260, h: 90 }, shape: 'box', label: 'Open this menu' },
    { rect: { x: 1010, y: 300, w: 120, h: 40 }, shape: 'box', label: 'Then choose a printer from the list' },
    { rect: { x: 560, y: 380, w: 120, h: 40 }, shape: 'arrow', label: 'Click Print' },
    { rect: { x: 600, y: 4, w: 30, h: 30 }, shape: 'arrow', label: null },
    ...(q.has('notes') ? ['1. Open the File menu\n2. Choose Print\n3. Pick the printer near the window', 'The second page prints on the back.'].map((label) => ({ rect: { x: 0, y: 0, w: innerWidth, h: innerHeight }, shape: 'note', label })) : []),
  ] })
}, 100)
