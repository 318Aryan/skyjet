import type { Approval, Clarify, LogEntry, Mark, Message, Point, Rect, Room, Settings, Snapshot, Step, TaskState, UiEvent } from './ipc'

/** The states in which no task is under way. */
export const RESTING: TaskState[] = ['idle', 'listening', 'completed', 'failed', 'cancelled']

export type State = {
  state: TaskState
  task: string | null
  progress: string | null
  listening: boolean
  settings: Settings | null
  messages: Message[]
  steps: Step[]
  approval: Approval | null
  clarify: Clarify | null
  partial: string
  marks: Mark[]
  /** The screen is being recorded for this many more seconds. */
  recording: number
}
export const initial: State = {
  state: 'idle', task: null, progress: null, listening: false, settings: null,
  messages: [], steps: [], approval: null, clarify: null, partial: '', marks: [], recording: 0,
}

const KEEP = 200

function upsert<T extends { id: number }>(list: T[], item: T): T[] {
  const i = list.findIndex((x) => x.id === item.id)
  return i < 0 ? [...list, item].slice(-KEEP) : list.with(i, item)
}

/** `at` is Unix seconds. */
export function resets(at: number, now = Date.now()) {
  const h = (at * 1000 - now) / 3.6e6
  const d = new Date(at * 1000)
  return h <= 0 ? 'has reset' : `resets ${d.toLocaleString([], h < 20 ? { timeStyle: 'short' } : { weekday: 'short', hour: 'numeric', minute: '2-digit' })}`
}

export function reduce(s: State, e: UiEvent | { type: 'snapshot'; snapshot: Snapshot }): State {
  switch (e.type) {
    case 'snapshot':
      return { ...s, ...e.snapshot }
    case 'state': {
      const { type: _, ...rest } = e
      return { ...s, ...rest, partial: e.listening ? s.partial : '', clarify: e.state === 'cancelled' ? null : s.clarify }
    }
    case 'progress':
      return { ...s, progress: e.text }
    case 'partial':
      return { ...s, partial: e.text }
    case 'message': {
      const { type: _, delta, ...m } = e
      if (delta) m.text = (s.messages.find((x) => x.id === m.id)?.text ?? '') + m.text
      return { ...s, messages: upsert(s.messages, m), ...(m.role === 'user' && { partial: '', clarify: null }) }
    }
    case 'step': {
      const { type: _, ...step } = e
      return { ...s, steps: upsert(s.steps, step) }
    }
    case 'approval':
      return { ...s, approval: { id: e.id, reason: e.reason, detail: e.detail, at: e.at, seconds: e.seconds, task: e.task } }
    case 'approval_closed':
      return s.approval?.id === e.id ? { ...s, approval: null } : s
    case 'clarify':
      return { ...s, clarify: { question: e.question, options: e.options } }
    case 'overlay':
      return { ...s, marks: e.marks }
    case 'settings':
      return { ...s, settings: e.settings }
    case 'recording':
      return { ...s, recording: e.seconds }
    case 'level':
    case 'pointer':
    case 'settle':
    case 'aside':
      return s
  }
}

/** Too much to read out in one go or show without scrolling. */
export const lengthy = (text: string) => text.length > 240 || text.split('\n').length > 4

/** A card that appears under the pointer must not take a click meant for what was there before. */
export const APPROVAL_DELAY_MS = 400
export const armed = (shownAt: number, now: number) => now - shownAt >= APPROVAL_DELAY_MS

/** Physical virtual-desktop pixels to CSS pixels of a window at `origin`. */
export const toCss = (r: Rect, origin: Point, scale: number): Rect => ({
  x: (r.x - origin.x) / scale, y: (r.y - origin.y) / scale, w: r.w / scale, h: r.h / scale,
})
export const closed = (p: Point[]) => p.length > 3 && p[0]!.x === p.at(-1)!.x && p[0]!.y === p.at(-1)!.y
/** An SVG path through all points as a hand would draw it: gentle turns are rounded, sharp ones stay corners. */
export function stroke(p: Point[]): string {
  const loop = closed(p)
  const way = (a: Point, b: Point) => { const d = Math.hypot(b.x - a.x, b.y - a.y) || 1; return { x: (b.x - a.x) / d, y: (b.y - a.y) / d } }
  const turn = p.map((b, i) => {
    const a = p[i - 1] ?? (loop ? p.at(-2) : undefined), c = p[i + 1] ?? (loop ? p[1] : undefined)
    if (!a || !c) return { x: 0, y: 0 }
    const u = way(a, b), v = way(b, c)
    return u.x * v.x + u.y * v.y < 0.17 ? { x: 0, y: 0 } : way(a, c)
  })
  const n = (v: number) => +v.toFixed(1)
  return p.map((b, i) => {
    if (!i) return `M${n(b.x)} ${n(b.y)}`
    const a = p[i - 1]!, s = turn[i - 1]!, e = turn[i]!, d = Math.hypot(b.x - a.x, b.y - a.y) / 3
    return `C${n(a.x + s.x * d)} ${n(a.y + s.y * d)} ${n(b.x - e.x * d)} ${n(b.y - e.y * d)} ${n(b.x)} ${n(b.y)}`
  }).join('')
}
/** The line of a drawing, whose space on the screen is `r`. */
export function outline(shape: string, p: Point[], r: Rect, w: number): string {
  const n = (v: number) => +v.toFixed(1), end = p.at(-1)!
  if (shape === 'rect') return `M${n(r.x)} ${n(r.y)}h${n(r.w)}v${n(r.h)}h${n(-r.w)}Z`
  if (shape === 'ellipse') { const a = `${n(r.w / 2)} ${n(r.h / 2)} 0 0 1`; return `M${n(r.x + r.w / 2)} ${n(r.y)}a${a} 0 ${n(r.h)}a${a} 0 ${n(-r.h)}` }
  if (shape === 'polygon') return `M${p.map((q) => `${n(q.x)} ${n(q.y)}`).join('L')}Z`
  if (shape !== 'arrow') return stroke(p)
  // The head is in proportion to the line, but not longer than half a short arrow.
  const from = p.findLast((q) => q.x !== end.x || q.y !== end.y) ?? end, way = Math.atan2(end.y - from.y, end.x - from.x)
  const long = Math.min(12 + w * 2.4, Math.hypot(r.w, r.h) / 2)
  const side = (turn: number) => `${n(end.x - long * Math.cos(way + turn))} ${n(end.y - long * Math.sin(way + turn))}`
  return `${stroke(p)}M${side(0.55)}L${n(end.x)} ${n(end.y)}L${side(-0.55)}`
}
/** The size at which text is not cut off: its longest word fits across, and its lines below each other. */
export const fitting = (text: string, size: number, w: number, h: number) =>
  Math.min(size, (w * 0.94) / (Math.max(...text.split(/\s+/).map((x) => x.length)) * 0.68), (h * 0.9) / (text.split('\n').length * 1.2))
/** Where the pointer is, how fast it moves in pixels a second, and the place it is drawn to, which runs ahead to the target. */
export type Body = Point & { vx: number; vy: number; ax: number; ay: number }
export const resting = (p: Point): Body => ({ x: p.x, y: p.y, vx: 0, vy: 0, ax: p.x, ay: p.y })
/** One frame of a spring that sets off gently and arrives without swinging over. It keeps its speed when the target changes. `w`: the larger, the sooner. True once it is there. */
export function spring(b: Body, to: Point, ms: number, w = 24): boolean {
  // Exact for any frame length, so a late frame never makes it jump past.
  const t = Math.min(ms, 50) / 1000, e = Math.exp(-w * t)
  for (const [p, v, a] of [['x', 'vx', 'ax'], ['y', 'vy', 'ay']] as const) {
    b[a] = to[p] + (b[a] - to[p]) * e
    const d = b[p] - b[a], c = b[v] + w * d
    b[p] = b[a] + (d + c * t) * e
    b[v] = (b[v] - w * c * t) * e
  }
  if (Math.hypot(b.x - to.x, b.y - to.y) > 0.4 || Math.hypot(b.vx, b.vy) > 12) return false
  Object.assign(b, resting(to))
  return true
}
/** How large the pointer should be on its way into the orb, `far` pixels from it. */
export const entering = (far: number) => Math.min(1, far / 140)
/** It leans a little into fast sideways moves, in degrees. */
export const lean = (b: Body) => Math.max(-10, Math.min(10, b.vx / 220))
/** Scale and shift of a view that has moved in. */
export type View = { k: number; x: number; y: number }
export const union = (r: Rect[]): Rect => {
  const x = Math.min(...r.map((a) => a.x)), y = Math.min(...r.map((a) => a.y))
  return { x, y, w: Math.max(...r.map((a) => a.x + a.w)) - x, h: Math.max(...r.map((a) => a.y + a.h)) - y }
}
/** Brings `r` towards the middle and nearer, the less the larger it is. Never shows anything from beyond the screen. */
export function frame(r: Rect, w: number, h: number): View {
  const k = Math.min(1.28, (w * 0.6) / r.w, (h * 0.6) / r.h)
  if (k < 1.12) return { k: 1, x: 0, y: 0 }
  const shift = (mid: number, size: number) => Math.min(0, Math.max(size * (1 - k), size / 2 - k * mid))
  return { k, x: shift(r.x + r.w / 2, w), y: shift(r.y + r.h / 2, h) }
}
/** What the view goes to, in order. Neighbours share a stop, and more than four stops would take too long. */
export function visits(rects: Rect[], w: number, h: number): Rect[][] {
  const stops: Rect[][] = []
  for (const r of rects) {
    const near = stops.at(-1)
    const both = near && union([...near, r])
    if (both && both.w < w * 0.42 && both.h < h * 0.42) near.push(r)
    else stops.push([r])
  }
  return stops.length > 4 ? [rects] : stops
}
/** What the bar's page may use around the orb, in its own pixels: cards open to where there is more room. */
export const seating = (r: Room, k: number) => {
  const up = r.top > r.bottom
  return { up, left: Math.min(320, r.left / k), right: Math.min(320, r.right / k), room: Math.min(600, (up ? r.top : r.bottom) / k) }
}
/** Which labels go above their control: all that have room there, except where the one before is in the way. */
export function sides(marks: Mark[]): boolean[] {
  const out: boolean[] = []
  marks.forEach(({ rect: r, label }, i) => {
    const before = marks[i - 1], reach = (Math.max(label?.length ?? 0, before?.label?.length ?? 0) + 4) * 8.5
    const crowded = !!before?.label && Math.abs(before.rect.y - r.y) < 34 && Math.abs(before.rect.x + before.rect.w - r.x - r.w) < reach
    out.push(crowded ? !out[i - 1] : r.y > 80)
  })
  return out
}
/** Where the pointer rests: on the control, but not on its words. */
export const tip = (r: Rect): Point => ({ x: r.x + r.w - Math.min(r.w * 0.25, 18), y: r.y + r.h - Math.min(r.h * 0.35, 14) })
export const visible = (r: Rect, w: number, h: number) => r.x < w && r.y < h && r.x + r.w > 0 && r.y + r.h > 0

type Keys = Pick<KeyboardEvent, 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey' | 'code'>

/** Tauri accelerator for a key press, or null while it is not yet a usable global shortcut. */
export function accelerator(e: Keys): string | null {
  if (!e.code || /^(Control|Alt|Shift|Meta|OS)/.test(e.code)) return null
  if (!e.ctrlKey && !e.altKey && !e.metaKey && !/^F\d+$/.test(e.code)) return null
  return [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super', e.code.replace(/^(Key|Digit)/, '')]
    .filter(Boolean).join('+')
}

export const ms = (n: number) => (n > 0 && n < 1 ? 'under 1 ms' : n < 1000 ? `${Math.round(n)} ms` : `${(n / 1000).toFixed(1)} s`)

const TARGETS: [RegExp, number][] = [[/partial/, 300], [/shortcut|hotkey/, 50], [/intent/, 100], [/dispatch/, 100], [/stop/, 100]]
export const target = (metric: string) => TARGETS.find(([re]) => re.test(metric))?.[1] ?? null

/** Follows the voice: up within a couple of frames, down slowly enough to look like one movement. */
export const swell = (now: number, heard: number, dt: number) => now + (Math.min(1, heard) - now) * (1 - Math.exp(-dt / (heard > now ? 35 : 180)))

export type Item = { id: number } & ({ message: Message } | { steps: Step[] })
export type Turn = { id: number; ask: string | null; items: Item[] }

/** The conversation as requests, each with its steps and replies in the order they happened. Ids share one counter. */
export function turns(messages: Message[], steps: Step[]): Turn[] {
  const out: Turn[] = []
  for (const x of [...messages, ...steps].sort((a, b) => a.id - b.id)) {
    if ('role' in x && x.role === 'user') { out.push({ id: x.id, ask: x.text, items: [] }); continue }
    if (!out.length) out.push({ id: x.id, ask: null, items: [] })
    const items = out.at(-1)!.items
    const last = items.at(-1)
    if ('role' in x) items.push({ id: x.id, message: x })
    else if (last && 'steps' in last) last.steps.push(x)
    else items.push({ id: x.id, steps: [x] })
  }
  return out
}

/** The answer to a request the moment it is taken on: "Open YouTube" becomes "Yes, opening YouTube". Other names of tasks stay. */
export const taken = (task: string) => task.replace(/^(open|clos|search|play|paus|typ|switch|scroll|minimiz|maximiz|show|writ|creat|mak|find|send|delet|sav|turn|start|go|draw|add|read|check|look|mov)e?(?= )/i, (_, verb: string) => `Yes, ${verb.toLowerCase()}ing`)
/** A step as it is being done: "Open Camera" becomes "Opening Camera". */
export const doing = (label: string) => taken(label).replace(/^Yes, (.)/, (_, c: string) => c.toUpperCase())

/** What the bar says when a task has ended well. Only a confirmed result earns the tick. */
export function ending(turn?: Turn) {
  const steps = turn?.items.flatMap((x) => ('steps' in x ? x.steps : [])) ?? []
  const sure = !steps.some((s) => s.status === 'unverified')
  return { sure, text: (steps.length === 1 ? steps[0]!.label : 'Done') + (sure ? '' : ', not confirmed') }
}

/** The history by day, in the order it comes. */
export function days(log: LogEntry[], now = new Date()): [string, LogEntry[]][] {
  const name = (at: number) => {
    const d = new Date(at), ago = Math.round((new Date(now).setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / 864e5)
    return ago === 0 ? 'Today' : ago === 1 ? 'Yesterday' : d.toLocaleDateString([], { weekday: 'long', day: 'numeric', month: 'long' })
  }
  const out: [string, LogEntry[]][] = []
  for (const l of log) { const n = name(l.at), last = out.at(-1); last?.[0] === n ? last[1].push(l) : out.push([n, [l]]) }
  return out
}

/** Shortcut keys as Windows users know them. */
export const plain = (keys: string) => keys.replace('Super', 'Win')

/** How long a message stays: time to notice it, plus an unhurried reading speed. */
export const reading = (text: string) => Math.min(30_000, 3000 + text.length * 55)

/** Letters a second for text that is `left` letters behind what has arrived: steady, faster when much waits, never in jerks. */
export const pace = (rate: number, left: number, dt: number) => rate + (50 + left * 1.5 - rate) * (1 - Math.exp(-dt / 300))
/** Where text may be cut after about `n` letters. Scripts that join their letters, and emoji, are shown a word at a time.
 *  shortcut: Chinese and Japanese have no spaces and appear a sentence at a time; use Intl.Segmenter if that is ever a language of Skyjet. */
export function cut(text: string, n: number) {
  while (n < text.length && text.charCodeAt(n) > 0x2ff) n++
  return n
}

/** Whether a line was read aloud: most of its words were heard, in any order. A word heard as two still counts. */
export function said(line: string, heard: string) {
  const plain = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}\s]/gu, '')
  const words = plain(line).split(/\s+/), all = ` ${plain(heard).replace(/\s+/g, ' ')} `, run = all.replaceAll(' ', '')
  return words.filter((w) => all.includes(` ${w} `) || (w.length > 4 && run.includes(w))).length >= words.length * 0.75
}
