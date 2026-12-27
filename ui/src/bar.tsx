import { useEffect, useRef, useState } from 'react'
import { call, onUiEvent, type Approval, type Step, type TaskState } from './ipc'
import { armed, ms } from './logic'
import { Icon, ModelPicker, MODES, Segment, STATUS, useSkyfall } from './shared'

const LABEL: Record<TaskState, string> = {
  idle: 'Ready', listening: 'Listening', interpreting: 'Understanding', preparing: 'Preparing', executing: 'Working', paused: 'Paused',
  awaiting_approval: 'Needs your approval', recovering: 'Trying another way', completed: 'Done', failed: 'Did not finish', cancelled: 'Stopped',
}
const RESTING: TaskState[] = ['idle', 'listening', 'completed', 'failed', 'cancelled']

export function Bar() {
  const [open, setOpen] = useState(false)
  const { s, save, run, error, setError } = useSkyfall((e) => {
    if (e.type === 'approval' || e.type === 'clarify' || (e.type === 'message' && e.role !== 'user')) setOpen(true)
  })
  const [text, setText] = useState('')
  const input = useRef<HTMLInputElement>(null)
  const busy = !RESTING.includes(s.state)
  const { approval, clarify, settings } = s

  useEffect(() => { run(call('set_panel', { open })) }, [open])
  useEffect(() => { if (error) setOpen(true) }, [error])
  useEffect(() => {
    if (approval) return
    const focus = () => input.current?.focus()
    focus()
    addEventListener('focus', focus)
    return () => removeEventListener('focus', focus)
  }, [approval])

  const answer = (allow: boolean) => { if (approval) run(call('approve', { id: approval.id, allow })) }

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented) return
      if (approval) answer(false)
      else if (open) setOpen(false)
      else run(call('hide_bar'))
    }
    addEventListener('keydown', key)
    return () => removeEventListener('keydown', key)
  }, [approval, open])

  async function submit(value: string) {
    const t = value.trim()
    if (!t) return
    setText('')
    if (!(await run(call('submit', { text: t })))) setText((now) => now || t)
  }
  const control = (op: 'pause' | 'resume' | 'stop') => run(call('control', { op }))

  return (
    <main className="shell">
      <header className="bar" data-tauri-drag-region>
        <span className="grip" data-tauri-drag-region aria-hidden="true" />
        <form className="command" onSubmit={(e) => { e.preventDefault(); submit(text) }}>
          <input ref={input} type="text" value={text} aria-label="Tell Skyfall what to do" autoComplete="off" maxLength={8000}
            placeholder={s.partial ? '' : 'Tell Skyfall what to do'} onChange={(e) => setText(e.target.value)} />
          <div className="partial" role="status" hidden={!!text}><span>{s.partial}</span></div>
          <div className="now" data-state={s.state} title={s.task ?? undefined} data-tauri-drag-region>
            <strong role="status">{s.speaking ? 'Speaking' : LABEL[s.state]}</strong>
            {s.task && <span>{s.task}</span>}
          </div>
        </form>
        <Meter listening={s.listening} theme={settings?.theme} />
        <button className="tool mic" aria-pressed={s.listening} disabled={settings?.voice_enabled === false}
          aria-label="Microphone" title={settings?.voice_enabled === false ? 'Voice is off in Settings' : s.listening ? 'Stop listening' : 'Start listening'}
          onClick={() => run(call('set_listening', { on: !s.listening }))}><Icon name="mic" /></button>
        {busy && (s.state === 'paused'
          ? <button className="tool" aria-label="Resume" title="Resume" onClick={() => control('resume')}><Icon name="play" /></button>
          : <button className="tool" aria-label="Pause" title="Pause" onClick={() => control('pause')}><Icon name="pause" /></button>)}
        {(busy || s.speaking) && <button className="tool stop" aria-label="Stop" title={`Stop (${settings?.stop_shortcut ?? ''})`} onClick={() => control('stop')}><Icon name="stop" /></button>}
        <button className="tool" aria-expanded={open} aria-controls="panel" aria-label="Panel" title={open ? 'Close panel' : 'Open panel'} onClick={() => setOpen(!open)}><Icon name={open ? 'up' : 'down'} /></button>
      </header>

      {open && (
        <div id="panel" className="panel">
          <div className="controls">
            {settings && <Segment label="Mode" value={settings.mode} options={MODES} onChange={(mode) => save({ mode })} />}
            {settings && <ModelPicker value={settings.model} onChange={(model) => save({ model })} />}
            <span className="spacer" />
            <button className="tool" aria-label="Settings" title="Settings" onClick={() => run(call('open_settings'))}><Icon name="settings" /></button>
            <button className="tool" aria-label="Hide Skyfall" title="Hide Skyfall" onClick={() => run(call('hide_bar'))}><Icon name="close" /></button>
          </div>
          {error && <p className="error" role="alert"><span>{error}</span><button className="quiet" aria-label="Dismiss" onClick={() => setError('')}><Icon name="close" /></button></p>}
          {approval && <ApprovalCard key={approval.id} approval={approval} answer={answer} />}
          <div className="columns">
            <Scroll className="talk" label="Conversation" dep={[s.messages, clarify]} busy={busy}>
              {!s.messages.length && !clarify && <p className="empty">Say or type a task, such as “open Gmail and turn the volume down”.</p>}
              {s.messages.map((m) => <p key={m.id} className={m.role}><span className="sr">{m.role === 'user' ? 'You: ' : m.role === 'notice' ? 'Notice: ' : 'Skyfall: '}</span>{m.text}</p>)}
              {clarify && (
                <div className="clarify" role="group" aria-label={clarify.question}>
                  <p>{clarify.question}</p>
                  {clarify.options.map((o, i) => <button key={i} onClick={() => submit(o)}>{o}</button>)}
                </div>
              )}
            </Scroll>
            <section className="work" aria-label="Actions">
              <Scroll className="steps" label="Action timeline" dep={[s.steps]}>
                {s.steps.length ? <ol>{s.steps.map((x) => <StepRow key={x.id} step={x} />)}</ol> : <p className="empty">Each action appears here as it happens.</p>}
              </Scroll>
              {s.state === 'completed' && s.steps.length > 0 && <SaveWorkflow save={(name) => run(call('save_workflow', { name }))} />}
            </section>
          </div>
        </div>
      )}
    </main>
  )
}

/** Keeps the newest entry in view unless the user has scrolled up. */
function Scroll({ className, label, dep, busy, children }: { className: string; label: string; dep: unknown[]; busy?: boolean; children: React.ReactNode }) {
  const el = useRef<HTMLDivElement>(null)
  const pinned = useRef(true)
  useEffect(() => { if (pinned.current && el.current) el.current.scrollTop = el.current.scrollHeight }, dep)
  return (
    <div ref={el} className={className} role="log" aria-label={label} aria-busy={busy} tabIndex={0}
      onScroll={(e) => { const t = e.currentTarget; pinned.current = t.scrollHeight - t.scrollTop - t.clientHeight < 40 }}>{children}</div>
  )
}

const StepRow = ({ step }: { step: Step }) => (
  <li data-status={step.status}>
    <span className="dot" aria-hidden="true" />
    <span className="label">{step.label}</span>
    <span className="ms">{step.ms != null && ms(step.ms)}</span>
    <span className={step.status === 'done' ? 'sr' : 'status'}>{STATUS[step.status]}</span>
    {step.detail && <span className="detail">{step.detail}</span>}
  </li>
)

function SaveWorkflow({ save }: { save: (name: string) => Promise<boolean> }) {
  const [name, setName] = useState('')
  const [saved, setSaved] = useState('')
  if (saved) return <p className="save" role="status">Saved as {saved}</p>
  return (
    <form className="save" onSubmit={async (e) => { e.preventDefault(); const n = name.trim(); if (n && (await save(n))) setSaved(n) }}>
      <input type="text" aria-label="Workflow name" placeholder="Workflow name" value={name} onChange={(e) => setName(e.target.value)} />
      <button disabled={!name.trim()}>Save steps</button>
    </form>
  )
}

function ApprovalCard({ approval, answer }: { approval: Approval; answer: (allow: boolean) => void }) {
  const card = useRef<HTMLDivElement>(null)
  const shownAt = useRef(Infinity)
  useEffect(() => {
    const shown = () => { if (!document.hidden) shownAt.current = performance.now() }
    shown()
    card.current?.focus()
    // The delay restarts when a hidden bar comes back with the card on it.
    document.addEventListener('visibilitychange', shown)
    return () => document.removeEventListener('visibilitychange', shown)
  }, [])
  const click = (allow: boolean) => { if (armed(shownAt.current, performance.now())) answer(allow) }
  return (
    <div ref={card} className="approval" role="alertdialog" aria-labelledby="why" aria-describedby="what" tabIndex={-1}>
      <h2 id="why">{approval.reason}</h2>
      <p id="what">{approval.detail}</p>
      <div className="row">
        <button onClick={() => click(false)}>Deny <kbd>Esc</kbd></button>
        <button className="primary" onClick={() => click(true)}>Allow</button>
      </div>
    </div>
  )
}

const TICKS = 32

/** Microphone level as a strip of gauge ticks. Drawn once per level event, so it is still when not listening. */
function Meter({ listening, theme }: { listening: boolean; theme?: string }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const c = canvas.current!
    const g = c.getContext('2d')!
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches
    let levels: number[] = Array(TICKS).fill(0)
    const draw = () => {
      const { clientWidth: w, clientHeight: h } = c
      c.width = w * devicePixelRatio
      c.height = h * devicePixelRatio
      g.scale(devicePixelRatio, devicePixelRatio)
      g.fillStyle = getComputedStyle(c).color
      levels.forEach((v, i) => {
        const rest = i % 8 === 0 ? 8 : 4
        const t = Math.max(rest, v * h)
        g.fillRect(i * (w / TICKS), (h - t) / 2, 1.5, t)
      })
    }
    draw()
    const scheme = matchMedia('(prefers-color-scheme: dark)')
    scheme.addEventListener('change', draw)
    let off = () => {}
    let dead = false
    if (listening) onUiEvent((e) => {
      if (e.type !== 'level') return
      const v = Math.sqrt(Math.min(1, Math.max(0, e.rms)))
      // Reduced motion: a level bar that fills in place instead of a scrolling trace.
      levels = still ? levels.map((_, i) => (i / TICKS < v ? 0.6 : 0)) : [...levels.slice(1), v]
      draw()
    }).then((un) => (dead ? un() : (off = un)))
    return () => { dead = true; off(); scheme.removeEventListener('change', draw) }
  }, [listening, theme])
  return <canvas ref={canvas} className="meter" data-on={listening} aria-hidden="true" />
}
