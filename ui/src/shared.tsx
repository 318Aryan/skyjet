import { useEffect, useReducer, useRef, useState, type InputHTMLAttributes } from 'react'
import { call, onUiEvent, type Mode, type Settings, type StepStatus, type UiEvent } from './ipc'
import { LINES, MAC } from './icons'
import { initial, plain, reduce, type State } from './logic'
export type { State }

/** Skyjet's live state. `onEvent` also sees every event except the 30-per-second level. */
export function useSkyjet(onEvent?: (e: UiEvent) => void) {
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
  return { s, save, run, error, setError }
}

export type Run = ReturnType<typeof useSkyjet>['run']

/** Glyphs from Segoe Fluent Icons, which ships with Windows 11. */
const GLYPHS = {
  extension: '\uea86',
  mic: '\ue720', pause: '\ue769', play: '\ue768', down: '\ue70d', check: '\ue73e', history: '\ue81c', info: '\ue946', keyboard: '\ue765', lock: '\ue72e', memory: '\ue8f1', pulse: '\ue9d9', warning: '\ue7ba', settings: '\ue713', close: '\ue711', remove: '\ue74d', ai: '\ue99a', home: '\ue80f', usage: '\ue9d2', back: '\ue76b', next: '\ue76c', link: '\ue71b', compose: '\ue70f', send: '\ue74a',
}
export const Icon = ({ name }: { name: keyof typeof GLYPHS }) => MAC
  ? <span className="icon" aria-hidden="true"><svg viewBox="0 0 16 16" width="1em" height="1em" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round"><path d={LINES[name]} /></svg></span>
  : <span className="icon" aria-hidden="true">{GLYPHS[name]}</span>
export const Problem = ({ children }: { children: React.ReactNode }) => <p className="why" role="alert"><Icon name="warning" /><span>{children}</span></p>

export const STATUS: Record<StepStatus, string> = {
  running: 'Running', done: 'Done', unverified: 'Not confirmed', failed: 'Failed', denied: 'Denied', cancelled: 'Stopped',
}
export const Keys = ({ keys }: { keys: string }) => <span className="combo">{plain(keys).split('+').map((k) => <kbd key={k}>{k}</kbd>)}</span>

export const MODES: [Mode, string][] = [['ask', 'Ask'], ['guide', 'Guide'], ['execute', 'Execute']]

export function Choice<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value as T)}>{options.map(([v, text]) => <option key={v} value={v}>{text}</option>)}</select>
}

/** Text input that saves on Enter or when focus leaves, not on every key. */
export function Text({ value, onCommit, ...rest }: { value: string; onCommit: (v: string) => void } & Omit<InputHTMLAttributes<HTMLInputElement>, 'value'>) {
  const [draft, setDraft] = useState(value)
  useEffect(() => setDraft(value), [value])
  const commit = () => (draft.trim() ? draft.trim() !== value && onCommit(draft.trim()) : setDraft(value))
  return <input type="text" spellCheck={false} {...rest} value={draft} onChange={(e) => setDraft(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === 'Enter' && commit()} />
}

const MODELS = [['auto', 'Automatic'], ['claude-opus-5-6', 'Opus 5.6'], ['claude-sonnet-5-6', 'Sonnet 5.6'], ['claude-haiku-5-5', 'Haiku 5.5'], ['claude-fable-5-2', 'Fable 5.2']]

export function ModelPicker({ settings, save }: { settings: Settings; save: (p: Partial<Settings>) => void }) {
  const openai = settings.provider === 'chatgpt' || settings.provider === 'openai_api'
  const claude = settings.provider === 'claude_code' || settings.provider === 'api'
  const [found, setFound] = useState<string[][]>([])
  useEffect(() => { if (!claude) (openai ? call('openai_models') : call('other_models', { provider: settings.provider })).then(setFound, () => {}) }, [settings.provider])
  const value = claude ? settings.model : openai ? settings.openai_model : settings.other_model
  const onChange = (v: string) => save(claude ? { model: v } : { [openai ? 'openai_model' : 'other_model']: v === 'auto' ? '' : v })
  const models = claude ? MODELS : [['auto', 'Recommended'], ...found]
  const [editing, setEditing] = useState(false)
  const known = value || 'auto'
  const custom = editing || !models.some(([id]) => id === known)
  return (
    <span className="row">
      <select aria-label="Model" value={custom ? '' : known} onChange={(e) => { setEditing(!e.target.value); if (e.target.value) onChange(e.target.value) }}>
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
    <span className="row confirm" role="group" aria-label={ask} onKeyDown={(e) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close() } }}>
      <span>{ask}</span>
      <button type="button" autoFocus onClick={close}>Cancel</button>
      <button type="button" className="danger" onClick={() => { close(); onConfirm() }}>{action}</button>
    </span>
  )
}

/** A popup over the window. Whatever closes it (Esc, a click beside it, the cross), `onClose` comes once it has faded out. */
export function Dialog({ title, className = '', onClose, children }: { title: string; className?: string; onClose: () => void; children: React.ReactNode }) {
  const box = useRef<HTMLDialogElement>(null)
  useEffect(() => { if (!box.current!.open) box.current!.showModal() }, [])
  const close = () => box.current?.close()
  return (
    <dialog ref={box} className={`dialog ${className}`} aria-label={title} onClose={(e) => { if (e.target === box.current) setTimeout(onClose, 180) }} onPointerDown={(e) => { if (e.target === box.current) close() }}>
      <div className="dialog-in">
        <header><h2>{title}</h2><button type="button" className="tool" aria-label="Close" onClick={close}><Icon name="close" /></button></header>
        {children}
      </div>
    </dialog>
  )
}
