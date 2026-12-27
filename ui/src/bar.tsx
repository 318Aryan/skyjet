import { useEffect, useRef, useState } from 'react'
import { call, type Approval, type Step, type TaskState } from './ipc'
import { Horizon } from './horizon'
import { armed, ms, summary } from './logic'
import { Icon, ModelPicker, MODES, Segment, STATUS, useSkyfall, type Run } from './shared'

const LABEL: Record<TaskState, string> = {
  idle: 'Ready', listening: 'Listening', interpreting: 'Understanding', preparing: 'Preparing', executing: 'Working', paused: 'Paused',
  awaiting_approval: 'Needs your approval', recovering: 'Trying another way', completed: 'Done', failed: 'Did not finish', cancelled: 'Stopped',
}
const RESTING: TaskState[] = ['idle', 'listening', 'completed', 'failed', 'cancelled']
const EXAMPLES = ['Open Calculator', 'What is on my screen?', 'Turn the volume down']
const WIDTH = 592, BAR = 56, MARGIN = 16, MOVE_MS = 260

export function Bar() {
  const [open, setOpen] = useState(false)
  const { s, save, run, error, setError } = useSkyfall((e) => {
    if (e.type === 'approval' || e.type === 'clarify' || (e.type === 'message' && e.role !== 'user')) setOpen(true)
  })
  const [text, setText] = useState('')
  const input = useRef<HTMLInputElement>(null)
  const sheet = useRef<HTMLDivElement>(null)
  const busy = !RESTING.includes(s.state)
  const { approval, clarify, settings } = s
  const tall = useSheet(sheet, open, run)
  const ended = useBriefly(s.state)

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

  const step = s.steps.at(-1)
  const status = s.speaking ? 'Speaking' : LABEL[s.state]
  const doing = busy ? (s.state === 'executing' && step?.status === 'running' ? step.label : status) : ended ? (s.state === 'completed' && step ? step.label : status) : ''
  const micOff = settings?.voice_enabled === false

  return (
    <main className="shell" style={{ height: tall }} data-open={open}>
      <header className="bar" data-tauri-drag-region>
        <span className="grip" data-tauri-drag-region aria-hidden="true" />
        <button className="round mic" aria-pressed={s.listening} disabled={micOff} aria-label="Microphone"
          title={micOff ? 'Voice is off in Settings' : s.listening ? 'Stop listening' : 'Start listening'}
          onClick={() => run(call('set_listening', { on: !s.listening }))}><Icon name="mic" /></button>
        <form className="command" onSubmit={(e) => { e.preventDefault(); submit(text) }}>
          <input ref={input} type="text" value={text} aria-label="Tell Skyfall what to do" autoComplete="off" maxLength={8000}
            placeholder={s.partial || doing ? '' : s.listening ? 'Listening' : 'Tell Skyfall what to do'} onChange={(e) => setText(e.target.value)} />
          <div className="live" hidden={!!text}>
            {s.partial ? <Words text={s.partial} /> : doing && <span key={doing} className="doing" data-state={s.state}>{!busy && s.state === 'completed' && <Icon name="check" />}{doing}</span>}
          </div>
        </form>
        <span className="sr" role="status">{status}</span>
        {busy && (s.state === 'paused'
          ? <button className="tool" aria-label="Resume" title="Resume" onClick={() => control('resume')}><Icon name="play" /></button>
          : <button className="tool" aria-label="Pause" title="Pause" onClick={() => control('pause')}><Icon name="pause" /></button>)}
        {(busy || s.speaking) && <button className="round stop" aria-label="Stop" title={`Stop (${settings?.stop_shortcut ?? ''})`} onClick={() => control('stop')}><i /></button>}
        <button className="tool more" aria-expanded={open} aria-controls="sheet" aria-label="Details" title={open ? 'Close details' : 'Open details'} onClick={() => setOpen(!open)}><Icon name="down" /></button>
        <Horizon state={s.state} listening={s.listening} theme={settings?.theme} />
      </header>

      <div id="sheet" ref={sheet} className="sheet" inert={!open}>
        {error && <p className="error" role="alert"><span>{error}</span><button className="quiet" aria-label="Dismiss" onClick={() => setError('')}><Icon name="close" /></button></p>}
        {approval && <ApprovalCard key={approval.id} approval={approval} answer={answer} />}
        <Scroll className="talk" label="Conversation" dep={[s.messages, clarify, open]} busy={busy}>
          {!s.messages.length && !clarify && !approval && (
            <div className="start">
              <p>Say it, or type it. For example:</p>
              {EXAMPLES.map((x) => <button key={x} onClick={() => submit(x)}>{x}</button>)}
            </div>
          )}
          {s.messages.map((m) => <p key={m.id} className={m.role}><span className="sr">{m.role === 'user' ? 'You: ' : m.role === 'notice' ? 'Notice: ' : 'Skyfall: '}</span>{m.text}</p>)}
          {clarify && (
            <div className="clarify" role="group" aria-label={clarify.question}>
              <p>{clarify.question}</p>
              {clarify.options.map((o, i) => <button key={i} onClick={() => submit(o)}>{o}</button>)}
            </div>
          )}
        </Scroll>
        {s.steps.length > 0 && <Activity steps={s.steps} save={s.state === 'completed' ? (name) => run(call('save_workflow', { name })) : undefined} />}
        <footer className="foot">
          {settings && <Segment label="Mode" value={settings.mode} options={MODES} onChange={(mode) => save({ mode })} />}
          {settings && <ModelPicker value={settings.model} onChange={(model) => save({ model })} />}
          <span className="spacer" />
          <button className="tool" aria-label="Settings" title="Settings" onClick={() => run(call('open_settings'))}><Icon name="settings" /></button>
          <button className="tool" aria-label="Hide Skyfall" title="Hide Skyfall" onClick={() => run(call('hide_bar'))}><Icon name="close" /></button>
        </footer>
      </div>
    </main>
  )
}

/** The shell's height, with the native window kept around it: grown before the movement, shrunk after it. */
function useSheet(sheet: React.RefObject<HTMLDivElement | null>, open: boolean, run: Run) {
  const [content, setContent] = useState(0)
  useEffect(() => {
    const watch = new ResizeObserver(() => setContent(sheet.current!.offsetHeight))
    watch.observe(sheet.current!)
    return () => watch.disconnect()
  }, [])
  const tall = BAR + (open ? content : 0)
  const was = useRef(0)
  useEffect(() => {
    // devicePixelRatio also carries the Windows text-size setting, which the native scale does not.
    const fit = () => { was.current = tall; run(call('set_bar_size', { width: Math.ceil(WIDTH * devicePixelRatio), height: Math.ceil((tall + 2 * MARGIN) * devicePixelRatio) })) }
    if (tall >= was.current) return fit()
    const t = setTimeout(fit, MOVE_MS + 20)
    return () => clearTimeout(t)
  }, [tall])
  return tall
}

/** True for a moment after a task ends, so the bar can say so and then go quiet. */
function useBriefly(state: TaskState) {
  const [on, setOn] = useState(false)
  useEffect(() => {
    const over = state === 'completed' || state === 'failed' || state === 'cancelled'
    setOn(over)
    if (!over) return
    const t = setTimeout(() => setOn(false), 2600)
    return () => clearTimeout(t)
  }, [state])
  return on
}

/** Words keep their place as the transcript is revised, so only new ones fade in. */
const Words = ({ text }: { text: string }) => <span className="words">{text.split(/\s+/).map((w, i) => <span key={i}>{w} </span>)}</span>

function Activity({ steps, save }: { steps: Step[]; save?: (name: string) => Promise<boolean> }) {
  const [open, setOpen] = useState(false)
  return (
    <section className="work" aria-label="Actions">
      <button className="fold" aria-expanded={open} aria-controls="steps" onClick={() => setOpen(!open)}><span>{summary(steps)}</span><Icon name="down" /></button>
      {open && <div id="steps">
        <Scroll className="steps" label="Action timeline" dep={[steps]}><ol>{steps.map((x) => <StepRow key={x.id} step={x} />)}</ol></Scroll>
        {save && <SaveWorkflow save={save} />}
      </div>}
    </section>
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
