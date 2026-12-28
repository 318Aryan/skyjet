import { useEffect, useId, useReducer, useRef, useState, type InputHTMLAttributes } from 'react'
import { call, onUiEvent, type Mode, type Settings, type StepStatus, type UiEvent } from './ipc'
import { initial, plain, reduce } from './logic'

/** Skyfall's live state. `onEvent` also sees every event except the 30-per-second level. */
export function useSkyfall(onEvent?: (e: UiEvent) => void) {
  const [s, dispatch] = useReducer(reduce, initial)
  const [error, setError] = useState('')
  const settings = useRef(s.settings)
  settings.current = s.settings
  const cb = useRef(onEvent)
  cb.current = onEvent

  /** `background` work that succeeds leaves the error of an earlier action on screen. */
  const run = (p: Promise<unknown>, background = false) => p.then(() => (background || setError(''), true), (e) => (setError(String(e)), false))

  useEffect(() => {
    let off = () => {}
    let dead = false
    // shortcut: a message delta sent while the snapshot loads may show twice; add a sequence number if that is ever seen.
    let queue: UiEvent[] | null = []
    const apply = (e: UiEvent) => { dispatch(e); cb.current?.(e) }
    run((async () => {
      const un = await onUiEvent((e) => { if (e.type !== 'level') queue ? queue.push(e) : apply(e) })
      if (dead) return un()
      off = un
      try {
        const snapshot = await call('snapshot')
        dispatch({ type: 'snapshot', snapshot })
        if (snapshot.approval) cb.current?.({ type: 'approval', ...snapshot.approval })
      } finally {
        queue.forEach(apply)
        queue = null
      }
    })())
    return () => { dead = true; off() }
  }, [])

  useEffect(() => { if (s.settings) document.documentElement.dataset.theme = s.settings.theme }, [s.settings?.theme])

  async function save(patch: Partial<Settings>) {
    const old = settings.current
    if (!old) return
    const next = { ...old, ...patch }
    settings.current = next
    dispatch({ type: 'settings', settings: next })
    if (!(await run(call('save_settings', { settings: next })))) dispatch({ type: 'settings', settings: old })
  }
  const reload = () => run(call('snapshot').then((snapshot) => dispatch({ type: 'snapshot', snapshot })))
  return { s, save, run, reload, error, setError }
}

export type Run = ReturnType<typeof useSkyfall>['run']

/** Glyphs from Segoe Fluent Icons, which ships with Windows 11. */
const GLYPHS = {
  mic: '\ue720', pause: '\ue769', play: '\ue768', stop: '\ue71a', down: '\ue70d', check: '\ue73e', history: '\ue81c', fresh: '\ue710', info: '\ue946', keyboard: '\ue765', lock: '\ue72e', memory: '\ue8f1', pulse: '\ue9d9', warning: '\ue7ba', settings: '\ue713', close: '\ue711', hide: '\ue921', power: '\ue7e8', remove: '\ue74d', ai: '\ue99a',
}
export const Icon = ({ name }: { name: keyof typeof GLYPHS }) => <span className="icon" aria-hidden="true">{GLYPHS[name]}</span>

export const STATUS: Record<StepStatus, string> = {
  running: 'Running', done: 'Done', unverified: 'Not confirmed', failed: 'Failed', denied: 'Denied', cancelled: 'Stopped',
}
export const Keys = ({ keys }: { keys: string }) => <span className="combo">{plain(keys).split('+').map((k) => <kbd key={k}>{k}</kbd>)}</span>

const MEANING: Record<Mode, string> = { ask: 'Answers, never acts', guide: 'Points at the screen, you click', execute: 'Does it for you', workflow: 'Repeats steps you saved' }
export function ModePicker({ value, onChange }: { value: Mode; onChange: (m: Mode) => void }) {
  return (
    <select aria-label="Mode" value={value} onChange={(e) => onChange(e.target.value as Mode)}>
      <button>{MODES.find(([m]) => m === value)?.[1]}</button>
      {MODES.map(([m, name]) => <option key={m} value={m}><span className="pick">{name}</span><small> {MEANING[m]}</small></option>)}
    </select>
  )
}
export const MODES: [Mode, string][] = [['ask', 'Ask'], ['guide', 'Guide'], ['execute', 'Execute'], ['workflow', 'Workflow']]

export function Segment<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: [T, string][]; onChange: (v: T) => void }) {
  const name = useId()
  return (
    <div className="segment" role="radiogroup" aria-label={label}>
      {options.map(([v, text]) => (
        <label key={v}><input type="radio" name={name} checked={v === value} onChange={() => onChange(v)} /><span>{text}</span></label>
      ))}
    </div>
  )
}

/** Text input that saves on Enter or when focus leaves, not on every key. */
export function Text({ value, onCommit, ...rest }: { value: string; onCommit: (v: string) => void } & Omit<InputHTMLAttributes<HTMLInputElement>, 'value'>) {
  const [draft, setDraft] = useState(value)
  useEffect(() => setDraft(value), [value])
  const commit = () => (draft.trim() ? draft.trim() !== value && onCommit(draft.trim()) : setDraft(value))
  return <input type="text" spellCheck={false} {...rest} value={draft} onChange={(e) => setDraft(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === 'Enter' && commit()} />
}

const MODELS = [['claude-opus-5-6', 'Opus 5.6'], ['claude-sonnet-5-6', 'Sonnet 5.6'], ['claude-haiku-5-5', 'Haiku 5.5'], ['claude-fable-5-2', 'Fable 5.2']]

export function ModelPicker({ settings, save }: { settings: Settings; save: (p: Partial<Settings>) => void }) {
  const openai = settings.provider === 'chatgpt' || settings.provider === 'openai_api'
  const [codex, setCodex] = useState<string[][]>([])
  useEffect(() => { if (openai) call('openai_models').then(setCodex, () => {}) }, [openai])
  const value = openai ? settings.openai_model : settings.model
  const onChange = (v: string) => save(openai ? { openai_model: v } : { model: v })
  const models = openai ? [['auto', 'Recommended'], ...codex] : MODELS
  const [editing, setEditing] = useState(false)
  const known = value || 'auto'
  const custom = editing || !models.some(([id]) => id === known)
  return (
    <span className="row">
      <select aria-label="Model" value={custom ? '' : known} onChange={(e) => { setEditing(!e.target.value); if (e.target.value) onChange(e.target.value === 'auto' ? '' : e.target.value) }}>
        {models.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
        <option value="">Custom</option>
      </select>
      {custom && <Text aria-label="Custom model name" size={18} value={value} autoFocus={editing} onCommit={(v) => { setEditing(false); onChange(v) }} />}
    </span>
  )
}

/** A destructive action that asks once, in place. */
export function Confirm({ label, ask, action, onConfirm, children }: { label: string; ask: string; action: string; onConfirm: () => void; children?: React.ReactNode }) {
  const [open, setOpen] = useState(false)
  const trigger = useRef<HTMLButtonElement>(null)
  const close = () => { setOpen(false); requestAnimationFrame(() => trigger.current?.focus()) }
  if (!open) return <button ref={trigger} type="button" className={children ? 'quiet' : ''} aria-label={label} title={children ? label : undefined} onClick={() => setOpen(true)}>{children ?? label}</button>
  return (
    <span className="row confirm" role="group" aria-label={ask} onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); close() } }}>
      <span>{ask}</span>
      <button type="button" autoFocus onClick={close}>Cancel</button>
      <button type="button" className="danger" onClick={() => { close(); onConfirm() }}>{action}</button>
    </span>
  )
}
