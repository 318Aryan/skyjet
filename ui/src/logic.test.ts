import { expect, test } from 'vitest'
import type { Settings, UiEvent } from './ipc'
import { LANGUAGES, linesIn } from './lines'
import { doing, entering, fitting, outline, seating, closed, cut, pace, stroke, accelerator, armed, ending, initial, lengthy, reduce, reading, swell, target, toCss, ms, turns, visible, resets, sides, taken, frame, visits, resting, spring, type Body, days, said } from './logic'

const run = (...events: UiEvent[]) => events.reduce(reduce, initial)
const step = { type: 'step', id: 1, label: 'Open Gmail', detail: null } as const

test('messages stream by id and full text replaces', () => {
  const a = { type: 'message', id: 7, role: 'assistant' } as const
  const s = run({ ...a, text: 'Hel', delta: true }, { ...a, text: 'lo', delta: true })
  expect(s.messages).toEqual([{ id: 7, role: 'assistant', text: 'Hello' }])
  expect(reduce(s, { ...a, text: 'Hi', delta: false }).messages[0]!.text).toBe('Hi')
})

test('a step with the same id changes in place', () => {
  const s = run({ ...step, status: 'running', ms: null }, { ...step, id: 2, status: 'running', ms: null }, { ...step, status: 'unverified', ms: 40 })
  expect(s.steps.map((x) => [x.id, x.status])).toEqual([[1, 'unverified'], [2, 'running']])
})

test('only the matching approval closes', () => {
  const s = run({ type: 'approval', id: 2, reason: 'Deletes a file', detail: 'a.txt', at: null, seconds: null })
  expect(reduce(s, { type: 'approval_closed', id: 1 }).approval?.id).toBe(2)
  expect(reduce(s, { type: 'approval_closed', id: 2 }).approval).toBeNull()
})

test('a user message ends the transcript and the question', () => {
  const s = run({ type: 'partial', text: 'open' }, { type: 'clarify', question: 'Which?', options: ['A'] }, { type: 'message', id: 1, role: 'user', text: 'open A', delta: false })
  expect([s.partial, s.clarify]).toEqual(['', null])
})

test('transcript survives state changes only while listening; level changes nothing', () => {
  const s = run({ type: 'partial', text: 'open' }, { type: 'state', state: 'listening', task: null, listening: true })
  expect(s.partial).toBe('open')
  expect(reduce(s, { type: 'level', rms: 0.4 })).toBe(s)
  expect(reduce(s, { type: 'state', state: 'idle', task: null, listening: false }).partial).toBe('')
  expect(reduce(s, { type: 'settings', settings: { theme: 'dark' } as Settings }).settings?.theme).toBe('dark')
})

test('overlay coordinates: negative origin and mixed scale', () => {
  expect(toCss({ x: -1800, y: -90, w: 300, h: 150 }, { x: -2560, y: -240 }, 1.5)).toEqual({ x: 760 / 1.5, y: 100, w: 200, h: 100 })
  expect(toCss({ x: 1930, y: 20, w: 50, h: 50 }, { x: 1920, y: 0 }, 1)).toEqual({ x: 10, y: 20, w: 50, h: 50 })
  expect(visible(toCss({ x: -100, y: 0, w: 50, h: 50 }, { x: 0, y: 0 }, 1), 1920, 1080)).toBe(false)
  expect(visible(toCss({ x: -20, y: 0, w: 50, h: 50 }, { x: 0, y: 0 }, 1), 1920, 1080)).toBe(true)
})

test('drawn lines: gentle turns are smooth, corners stay, and ending at the start closes', () => {
  const p = (...xy: number[][]) => xy.map(([x, y]) => ({ x: x!, y: y! }))
  expect(stroke(p([5, 6]))).toBe('M5 6')
  expect(stroke(p([0, 0], [30, 0], [30, 30]))).toBe('M0 0C0 0 30 0 30 0C30 0 30 30 30 30')
  // The way in and the way out of a gentle turn lie on one line.
  expect(stroke(p([0, 0], [30, 0], [60, 10]))).toMatch(/^M0 0C0 0 20\.\d -1\.\d 30 0C40\.\d 1\.\d 60 10 60 10$/)
  expect(stroke(p([5, 5], [5, 5], [5, 5]))).not.toContain('NaN')
  expect([closed(p([0, 0], [9, 0], [9, 9], [0, 0])), closed(p([0, 0], [9, 0], [0, 0])), closed(p([0, 0]))]).toEqual([true, false, false])
})

test('shapes from few numbers, and text that fits', () => {
  const r = { x: 10, y: 20, w: 100, h: 40 }, p = [{ x: 10, y: 20 }, { x: 110, y: 60 }, { x: 10, y: 60 }]
  expect(outline('rect', p, r, 5)).toBe('M10 20h100v40h-100Z')
  expect(outline('ellipse', p, r, 5)).toBe('M60 20a50 20 0 0 1 0 40a50 20 0 0 1 0 -40')
  expect(outline('polygon', p, r, 5)).toBe('M10 20L110 60L10 60Z')
  expect(outline('arrow', [{ x: 0, y: 0 }, { x: 100, y: 0 }], { x: 0, y: 0, w: 100, h: 1 }, 5)).toBe('M0 0C0 0 100 0 100 0M79.5 -12.5L100 0L79.5 12.5')
  expect(outline('arrow', [{ x: 5, y: 5 }, { x: 5, y: 5 }], { x: 5, y: 5, w: 1, h: 1 }, 5)).not.toContain('NaN')
  expect([fitting('Hi', 40, 1000, 800), fitting('Hi', 4000, 1000, 800) < 700, fitting('extraordinary', 300, 1000, 800) < 120]).toEqual([40, true, true])
})

test('a scheduled task is no step to approve', () => {
  const e = { type: 'approval', id: 2, reason: 'Scheduled for 9:00 am', detail: 'open Gmail', at: null, seconds: 10, task: true } as const
  expect(run(e).approval?.task).toBe(true)
  expect(run(e, { ...e, seconds: null }).approval?.seconds).toBeNull()
})

test('approval ignores clicks for the first 400 ms', () => {
  expect([armed(1000, 1000), armed(1000, 1399), armed(1000, 1400)]).toEqual([false, false, true])
})

test('shortcut capture', () => {
  const k = { ctrlKey: false, altKey: false, shiftKey: false, metaKey: false }
  expect(accelerator({ ...k, ctrlKey: true, altKey: true, code: 'Space' })).toBe('Ctrl+Alt+Space')
  expect(accelerator({ ...k, metaKey: true, shiftKey: true, code: 'KeyK' })).toBe('Shift+Super+K')
  expect(accelerator({ ...k, code: 'F9' })).toBe('F9')
  expect(accelerator({ ...k, shiftKey: true, code: 'KeyA' })).toBeNull()
  expect(accelerator({ ...k, ctrlKey: true, code: 'ControlLeft' })).toBeNull()
})

test('metric targets', () => {
  expect(['shortcut_to_bar', 'first_partial', 'intent', 'dispatch', 'stop', 'other'].map(target)).toEqual([50, 300, 100, 100, 100, null])
})

test('each request keeps its own steps and replies in order', () => {
  const m = (id: number, role: 'user' | 'assistant' | 'notice') => ({ id, role, text: `${id}` })
  const st = (id: number) => ({ id, label: '', status: 'done' as const, detail: null, ms: 1 })
  const t = turns([m(1, 'notice'), m(2, 'user'), m(5, 'assistant'), m(7, 'user')], [st(3), st(4), st(6), st(8)])
  expect(t.map((x) => [x.ask, x.items.map((i) => ('steps' in i ? i.steps.map((y) => y.id) : i.message.id))])).toEqual([[null, [1]], ['2', [[3, 4], 5, [6]]], ['7', [[8]]]])
})

test('the view moves in on small things only, never past the edge, and neighbours share a stop', () => {
  const r = (x: number, y: number, w: number, h: number) => ({ x, y, w, h })
  expect(frame(r(900, 500, 100, 40), 1920, 1080)).toEqual({ k: 1.28, x: 960 - 1.28 * 950, y: 540 - 1.28 * 520 })
  for (const c of [r(0, 0, 40, 40), r(1880, 1040, 40, 40), r(-20, 500, 60, 30)]) {
    const v = frame(c, 1920, 1080)
    expect(v.x <= 0 && v.y <= 0 && v.x + v.k * 1920 >= 1920 - 1e-6 && v.y + v.k * 1080 >= 1080 - 1e-6).toBe(true)
  }
  expect(frame(r(100, 100, 1000, 500), 1920, 1080).k).toBeCloseTo(1.152)
  expect(frame(r(0, 0, 1500, 900), 1920, 1080)).toEqual({ k: 1, x: 0, y: 0 })
  const [a, b, far] = [r(100, 100, 80, 30), r(200, 100, 80, 30), r(1700, 900, 80, 30)]
  expect(visits([a, b, far], 1920, 1080)).toEqual([[a, b], [far]])
  expect(visits([a, far, a, far, a], 1920, 1080)).toHaveLength(1)
  const m = (rect: typeof a) => ({ rect, shape: 'box', label: 'Click here' })
  expect([sides([m(a), m(b), m(far)]), sides([m(r(0, 10, 50, 20))])]).toEqual([[true, false, true], [false]])
})

test('the pointer arrives softly, never swings over, keeps its speed and survives a late frame', () => {
  const run = (b: Body, to: { x: number; y: number }, ms: number) => { let n = 0, far = 0; while (!spring(b, to, ms) && n < 999) { n++; far = Math.max(far, b.x) } return { time: n * ms, far } }
  const near = run(resting({ x: 0, y: 0 }), { x: 100, y: 0 }, 16), wide = run(resting({ x: 0, y: 0 }), { x: 1800, y: 900 }, 16)
  expect([near.time < 500, wide.time < 700, near.far <= 100, wide.far <= 1800]).toEqual([true, true, true, true])
  expect(run(resting({ x: 0, y: 0 }), { x: 1800, y: 0 }, 400).far).toBeLessThanOrEqual(1800)
  const b = resting({ x: 0, y: 0 })
  for (let i = 0; i < 5; i++) spring(b, { x: 1000, y: 0 }, 16)
  const speed = b.vx
  spring(b, { x: 1000, y: 600 }, 16)
  expect(b.vx / speed).toBeGreaterThan(0.7)
})

test('the pointer reaches its first target in about 300 ms and is back in the orb in about 400', () => {
  const left = (w: number, time: number) => { const b = resting({ x: 0, y: 0 }); for (let t = 0; t < time; t += 16) spring(b, { x: 1500, y: 0 }, 16, w); return 1500 - b.x }
  expect(left(34, 300)).toBeLessThan(8)
  expect(left(26, 400)).toBeLessThan(8)
  expect([entering(1500), entering(70), entering(0)]).toEqual([1, 0.5, 0])
})

test('cards open to where there is more room', () => {
  expect(seating({ left: 960, right: 960, top: 35, bottom: 1005 }, 1.5)).toEqual({ up: false, left: 320, right: 320, room: 600 })
  expect(seating({ left: 47, right: 1873, top: 900, bottom: 140 }, 1.5)).toEqual({ up: true, left: 47 / 1.5, right: 320, room: 600 })
  expect(seating({ left: 700, right: 700, top: 384, bottom: 300 }, 1).room).toBe(384)
})

test('a message stays long enough to read, but not for ever', () => expect(['Done', 'x'.repeat(200), 'x'.repeat(5000)].map(reading)).toEqual([3220, 14_000, 30_000]))

test('the voice line rises faster than it falls and settles', () => {
  expect(swell(0, 1, 33)).toBeGreaterThan(0.5)
  expect(swell(1, 0, 33)).toBeGreaterThan(0.8)
  let v = 1
  for (let i = 0; i < 60; i++) v = swell(v, 0, 33)
  expect(v).toBeLessThan(0.004)
})

test('a very short time is not shown as nothing', () => expect([0.003, 0, 12.4, 1446].map(ms)).toEqual(['under 1 ms', '0 ms', '12 ms', '1.4 s']))

test('a passed reset is not shown as upcoming', () => {
  expect(resets(100, 101_000)).toBe('has reset')
  expect(resets(7300, 100_000)).toMatch(/^resets /)
})

test('the tick is only for confirmed results, and one step is named', () => {
  const s = (id: number, status: 'done' | 'unverified') => ({ id, label: 'Open Gmail', status, detail: null, ms: null })
  const end = (...steps: ReturnType<typeof s>[]) => ending(turns([], steps)[0])
  expect(end(s(1, 'done'))).toEqual({ sure: true, text: 'Open Gmail' })
  expect(end(s(1, 'done'), s(2, 'done'))).toEqual({ sure: true, text: 'Done' })
  expect(end(s(1, 'unverified'))).toEqual({ sure: false, text: 'Open Gmail, not confirmed' })
  expect(ending(undefined)).toEqual({ sure: true, text: 'Done' })
})

test('the history is grouped by day', () => {
  const at = (d: number, h: number) => ({ at: new Date(2026, 11, d, h).getTime(), label: `${d}`, status: 'done' as const, origin: 'user' })
  const g = days([at(29, 9), at(29, 0), at(28, 23), at(20, 1)], new Date(2026, 11, 29, 21))
  expect(g.map(([n, l]) => [n, l.length])).toEqual([['Today', 2], ['Yesterday', 1], [expect.stringContaining('20'), 1]])
})

test('a long text to approve gets its own scrolling view', () => {
  expect([lengthy('Move a.pdf to\nC:\\Invoices'), lengthy('a\n\nb\n\nc'), lengthy('x'.repeat(241))]).toEqual([false, true, true])
})

test('text is written at a steady speed, and a long wait is caught up with', () => {
  const time = (length: number) => { let n = 0, rate = 50, t = 0; while (n < length) { rate = pace(rate, length - n, 16); n += rate * 0.016; t += 16 } return t }
  expect(time(20)).toBeGreaterThan(250)
  expect(time(20)).toBeLessThan(450)
  expect(time(2000)).toBeLessThan(4000)
})
test('a request is answered the moment it is taken on', () => {
  expect(['Open YouTube', 'Close Chrome', 'Type hello', 'Volume up', 'Opening hours'].map(taken)).toEqual(['Yes, opening YouTube', 'Yes, closing Chrome', 'Yes, typing hello', 'Volume up', 'Opening hours'])
})
test('joined scripts are never cut inside a word', () => {
  expect(cut('hello', 2)).toBe(2)
  expect(cut('\u0928\u092e\u0938\u094d\u0924\u0947 ji', 2)).toBe(6)
  expect(cut('ok \u{1f468}\u200d\u{1f469}', 4)).toBe(8)
})

test('a line of the voice training counts once most of it was heard', () => {
  const line = 'Open YouTube and play some music'
  expect([said(line, 'open you tube and play some music.'), said(line, 'Um, open YouTube and play music')]).toEqual([true, true])
  expect([doing('Open Camera'), doing('Working on it'), doing('What is on my screen?')]).toEqual(['Opening Camera', 'Working on it', 'What is on my screen?'])
  for (const [l] of LANGUAGES) expect(linesIn(l).every((x) => said(x, x.toUpperCase()) && !said(x, linesIn('en').find((y) => y !== x)!))).toBe(true)
  expect([said(line, ''), said(line, 'open YouTube'), said(line, 'Search for a good restaurant near me')]).toEqual([false, false, false])
})
