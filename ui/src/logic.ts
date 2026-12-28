import type { Approval, Clarify, Mark, Message, Point, Rect, Settings, Snapshot, Step, TaskState, UiEvent } from './ipc'

export type State = {
  state: TaskState
  task: string | null
  listening: boolean
  settings: Settings | null
  messages: Message[]
  steps: Step[]
  approval: Approval | null
  clarify: Clarify | null
  partial: string
  marks: Mark[]
}
export const initial: State = {
  state: 'idle', task: null, listening: false, settings: null,
  messages: [], steps: [], approval: null, clarify: null, partial: '', marks: [],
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
      return { ...s, approval: { id: e.id, reason: e.reason, detail: e.detail } }
    case 'approval_closed':
      return s.approval?.id === e.id ? { ...s, approval: null } : s
    case 'clarify':
      return { ...s, clarify: { question: e.question, options: e.options } }
    case 'overlay':
      return { ...s, marks: e.marks }
    case 'settings':
      return { ...s, settings: e.settings }
    case 'level':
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

/** What the bar says when a task has ended well. Only a confirmed result earns the tick. */
export function ending(turn?: Turn) {
  const steps = turn?.items.flatMap((x) => ('steps' in x ? x.steps : [])) ?? []
  const sure = !steps.some((s) => s.status === 'unverified')
  return { sure, text: (steps.length === 1 ? steps[0]!.label : 'Done') + (sure ? '' : ', not confirmed') }
}

/** Shortcut keys as Windows users know them. */
export const plain = (keys: string) => keys.replace('Super', 'Win')

/** One line for the folded activity row. */
export function summary(steps: Step[]): string {
  const count = (...of: Step['status'][]) => steps.filter((s) => of.includes(s.status)).length
  const parts = [`${steps.length} ${steps.length === 1 ? 'step' : 'steps'}`]
  if (count('failed')) parts.push(`${count('failed')} failed`)
  if (count('denied')) parts.push(`${count('denied')} denied`)
  if (count('unverified')) parts.push(`${count('unverified')} not confirmed`)
  return parts.join(', ')
}
