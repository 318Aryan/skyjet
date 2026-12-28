import { memo, useEffect, useMemo, useRef, useState } from 'react'
import { call, type Approval, type Settings, type Step, type TaskState } from './ipc'
import { Horizon } from './horizon'
import { armed, ending, lengthy, ms, plain, summary, turns, type Turn } from './logic'
import { Icon, Keys, ModelPicker, ModePicker, STATUS, useSkyfall, type Run } from './shared'

const LABEL: Record<TaskState, string> = {
  idle: 'Ready', listening: 'Listening', interpreting: 'Understanding', preparing: 'Preparing', executing: 'Working', paused: 'Paused',
  awaiting_approval: 'Needs your approval', recovering: 'Trying another way', completed: 'Done', failed: 'Did not finish', cancelled: 'Stopped',
}
const RESTING: TaskState[] = ['idle', 'listening', 'completed', 'failed', 'cancelled']
const EXAMPLES = ['Open Calculator', 'What is on my screen?', 'Turn the volume down']
const WIDTH = 632, BAR = 56, MARGIN = 16, MOVE_MS = 260

export function Bar() {
  const [open, setOpen] = useState(false)
  const { s, save, run, reload, error, setError } = useSkyfall((e) => {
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
      // Escape in an open menu only closes that menu.
      if (e.key !== 'Escape' || e.defaultPrevented || document.querySelector('select:open')) return
      if (approval) answer(false)
      else if (open) { setOpen(false); input.current?.focus() }
      else run(call('hide_bar'))
    }
    addEventListener('keydown', key)
    return () => removeEventListener('keydown', key)
  }, [approval, open])

  async function submit(value: string) {
    const t = value.trim()
    if (!t) return
    setText('')
    input.current?.focus()
    if (!(await run(call('submit', { text: t })))) setText((now) => now || t)
  }
  const control = (op: 'pause' | 'resume' | 'stop') => {
    // The Stop button is about to go, and would take the focus with it.
    if (op === 'stop') input.current?.focus()
    run(call('control', { op }))
  }

  const talk = useMemo(() => turns(s.messages, s.steps), [s.messages, s.steps])
  const step = s.steps.at(-1)
  const status = LABEL[s.state]
  const good = ended === 'completed' ? ending(talk.at(-1)) : null
  const doing = busy ? (s.state === 'executing' && step?.status === 'running' ? step.label : status) : ended ? good?.text ?? LABEL[ended] : ''
  // The short phases before acting would only be noise to a screen reader.
  const aloud = s.state === 'interpreting' || s.state === 'preparing' ? LABEL.executing : busy ? status : doing || (s.listening ? LABEL.listening : '')
  const micOff = settings?.voice_enabled === false

  return (
    <main className="shell" style={{ height: tall, '--screen': `${screen.availHeight}px` } as React.CSSProperties} data-open={open}>
      <header className="bar" data-tauri-drag-region>
        <span className="grip" data-tauri-drag-region aria-hidden="true" />
        <button className="round mic" aria-pressed={s.listening} disabled={micOff} aria-label="Microphone"
          title={micOff ? 'Voice is off in Settings' : s.listening ? 'Stop listening' : 'Start listening'}
          onClick={() => run(call('set_listening', { on: !s.listening }))}><Icon name="mic" /></button>
        <form className="command" onSubmit={(e) => { e.preventDefault(); submit(text) }}>
          <input ref={input} type="text" value={text} aria-label="Tell Skyfall what to do" autoComplete="off" maxLength={8000}
            placeholder={(s.partial && !open) || doing ? '' : clarify ? 'Type or say your answer' : s.listening ? 'Listening' : 'Tell Skyfall what to do'} onChange={(e) => setText(e.target.value)} />
          <div className="live" hidden={!!text}>
            {s.partial && !open ? <Words text={s.partial} /> : doing && <span key={doing} className="doing" data-state={busy ? s.state : ended}>{!busy && good && <Icon name={good.sure ? 'check' : 'info'} />}{doing}</span>}
          </div>
        </form>
        <span className="sr" role="status">{aloud}</span>
        {/* Finished replies only: the visible log also changes with every streamed word. */}
        <div className="sr" aria-live="polite">
          {talk.at(-1)?.items.map((x) => 'message' in x && (!busy || x.message.role === 'notice') && <p key={x.id}>{x.message.text}</p>)}
          {clarify && !approval && <p>{[clarify.question, ...clarify.options].join(', ')}</p>}
          {s.marks.map((m, i) => m.label && <p key={`mark-${i}`}>{m.label}</p>)}
        </div>
        {busy && (s.state === 'paused'
          ? <button className="tool" aria-label="Resume" title="Resume" onClick={() => control('resume')}><Icon name="play" /></button>
          : <button className="tool" aria-label="Pause" title="Pause" onClick={() => control('pause')}><Icon name="pause" /></button>)}
        {busy && <button className="round stop" aria-label="Stop" title={`Stop (${plain(settings?.stop_shortcut ?? '')})`} onClick={() => control('stop')}><i /></button>}
        <button className="tool more" aria-expanded={open} aria-controls="sheet" aria-label="Details" title={open ? 'Close details' : 'Open details'} onClick={() => setOpen(!open)}><Icon name="down" /></button>
        <Horizon state={busy ? s.state : (ended ?? s.state)} listening={s.listening} theme={settings?.theme} />
      </header>

      <div id="sheet" ref={sheet} className="sheet" inert={!open}>
        {error && <p className="error" role="alert"><span>{error}</span><button className="quiet" aria-label="Dismiss" onClick={() => setError('')}><Icon name="close" /></button></p>}
        {approval && <ApprovalCard key={approval.id} approval={approval} answer={answer} />}
        <Scroll className="talk" label="Conversation" dep={[s.messages, s.steps, s.partial, clarify, open]}>
          {!talk.length && !s.partial && !clarify && !approval && <Start settings={settings} submit={submit} />}
          {talk.map((t, i) => <Request key={t.id} turn={t} live={busy && i === talk.length - 1 ? status : ''} save={s.state === 'completed' && i === talk.length - 1 ? (name) => run(call('save_workflow', { name })) : undefined} />)}
          {s.partial && <article className="turn"><h2 className="forming"><Words text={s.partial} /></h2></article>}
          {clarify && !approval && (
            <div className="clarify" role="group" aria-label={clarify.question}>
              <p>{clarify.question}</p>
              {clarify.options.map((o, i) => <button key={i} onClick={() => submit(o)}>{o}</button>)}
            </div>
          )}
        </Scroll>
        <footer className="foot">
          {settings && <ModePicker value={settings.mode} onChange={(mode) => save({ mode })} />}
          {settings && <ModelPicker settings={settings} save={save} />}
          <span className="spacer" />
          {talk.length > 0 && <button className="tool" aria-label="New conversation" title="New conversation" disabled={busy} onClick={async () => { input.current?.focus(); if (await run(call('new_conversation'))) reload() }}><Icon name="fresh" /></button>}
          <button className="tool" aria-label="Settings" title="Settings" onClick={() => run(call('open_settings'))}><Icon name="settings" /></button>
          <button className="tool" aria-label="Hide, keep running" title="Hide, keep running" onClick={() => run(call('hide_bar'))}><Icon name="hide" /></button>
          <button className="tool" aria-label="Quit Skyfall" title="Quit Skyfall" onClick={() => run(call('quit'))}><Icon name="power" /></button>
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
    const fit = () => { was.current = tall; run(call('set_bar_size', { width: Math.ceil(WIDTH * devicePixelRatio), height: Math.ceil((tall + 2 * MARGIN) * devicePixelRatio) }), true) }
    if (tall >= was.current) return fit()
    const t = setTimeout(fit, MOVE_MS + 20)
    return () => clearTimeout(t)
  }, [tall])
  return tall
}

/** How the last task ended, for a moment, so the bar can say so and then go quiet. The runtime itself moves on sooner. */
function useBriefly(state: TaskState) {
  const [end, setEnd] = useState<TaskState | null>(null)
  useEffect(() => {
    if (!RESTING.includes(state)) setEnd(null)
    else if (state === 'completed' || state === 'failed' || state === 'cancelled') setEnd(state)
  }, [state])
  useEffect(() => {
    if (!end) return
    const t = setTimeout(() => setEnd(null), 2600)
    return () => clearTimeout(t)
  }, [end])
  return end
}

/** Words keep their place as the transcript is revised, so only new ones fade in. */
const Words = ({ text }: { text: string }) => <span className="words">{text.split(/\s+/).map((w, i) => <span key={i}>{w} </span>)}</span>

function Start({ settings, submit }: { settings: Settings | null; submit: (t: string) => void }) {
  const [recent, setRecent] = useState<string[]>([])
  useEffect(() => { call('recent_tasks').then(setRecent, () => {}) }, [])
  return (
    <div className="start">
      <h2>What should I do?</h2>
      <ul>{(recent.length ? recent : EXAMPLES).map((x) => <li key={x}><button onClick={() => submit(x)}><Icon name={recent.length ? 'history' : 'play'} />{x}</button></li>)}</ul>
      {settings?.voice_enabled && <p>{settings.listen_mode === 'hold' ? 'Hold' : 'Press'} <Keys keys={settings.listen_shortcut} /> to talk from any app.</p>}
    </div>
  )
}

/** One request with everything that followed from it. Kept as it is while new words arrive. */
const Request = memo(function Request({ turn, live, save }: { turn: Turn; live: string; save?: (name: string) => Promise<boolean> }) {
  const lastSteps = turn.items.findLast((x) => 'steps' in x)
  return (
    <article className="turn">
      {turn.ask && <h2><span className="sr">You: </span>{turn.ask}</h2>}
      {turn.items.map((x) => 'steps' in x
        ? <Steps key={x.id} steps={x.steps} live={!!live && x === lastSteps} save={x === lastSteps ? save : undefined} />
        : <p key={x.id} className={x.message.role}><span className="sr">{x.message.role === 'notice' ? 'Notice: ' : 'Skyfall: '}</span>{x.message.role === 'notice' && <Icon name="info" />}<span>{x.message.text}</span></p>)}
      {live && <p className="live-row"><span className="beat" aria-hidden="true" />{live}<Elapsed /></p>}
    </article>
  )
})

/** Seconds since this row appeared. Hidden from screen readers, which would read every tick. */
function Elapsed() {
  const [n, setN] = useState(0)
  useEffect(() => { const t = setInterval(() => setN((x) => x + 1), 1000); return () => clearInterval(t) }, [])
  return n > 1 && <span className="ms" aria-hidden="true">{n} s</span>
}

/** Open while it is happening, one line afterwards. */
function Steps({ steps, live, save }: { steps: Step[]; live: boolean; save?: (name: string) => Promise<boolean> }) {
  const [chosen, setChosen] = useState<boolean | null>(null)
  const open = chosen ?? live
  if (steps.length === 1 && !save) return <ol className="steps"><StepRow step={steps[0]!} /></ol>
  return (
    <section aria-label="Actions">
      <button className="fold" aria-expanded={open} onClick={() => setChosen(!open)}><Icon name="down" />{summary(steps)}</button>
      {open && <ol className="steps">{steps.map((x) => <StepRow key={x.id} step={x} />)}</ol>}
      {open && save && <SaveWorkflow save={save} />}
    </section>
  )
}

/** Keeps the newest entry in view unless the user has scrolled up. */
function Scroll({ className, label, dep, children }: { className: string; label: string; dep: unknown[]; children: React.ReactNode }) {
  const el = useRef<HTMLDivElement>(null)
  const pinned = useRef(true)
  useEffect(() => { if (pinned.current && el.current) el.current.scrollTop = el.current.scrollHeight }, dep)
  return (
    <div ref={el} className={className} role="log" aria-live="off" aria-label={label} tabIndex={0}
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
  const long = lengthy(approval.detail)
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
    <div ref={card} className="approval" role="alertdialog" aria-labelledby="why" aria-describedby={long ? undefined : 'what'} tabIndex={-1}>
      <h2 id="why">{approval.reason}</h2>
      <p id="what" {...(long && { className: 'long', role: 'region', 'aria-label': 'What you are approving', tabIndex: 0 })}>{approval.detail}</p>
      <div className="row">
        <button onClick={() => click(false)}>Deny <kbd>Esc</kbd></button>
        <button className="primary" onClick={() => click(true)}>Allow</button>
      </div>
    </div>
  )
}
