import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { call, onHover, type Approval, type TaskState } from './ipc'
import { armed, ending, lengthy, plain, reading, turns } from './logic'
import { Orb } from './orb'
import { Icon, useSkyfall, type Run } from './shared'

const LABEL: Record<TaskState, string> = {
  idle: 'Ready', listening: 'Listening', interpreting: 'Working', preparing: 'Working', executing: 'Working', paused: 'Paused',
  awaiting_approval: 'Needs your yes', recovering: 'Trying again', completed: 'Done', failed: 'Did not finish', cancelled: 'Stopped',
}
const RESTING: TaskState[] = ['idle', 'listening', 'completed', 'failed', 'cancelled']
/** The window is this big all the time; only what is drawn takes the mouse. Mirrors `shell.rs`. */
const WIDTH = 520, HEIGHT = 640, LEAVE_MS = 2500

/** An orb over a small pill that says what is going on. Pointing at it brings out its buttons; answers appear below. */
export function Bar() {
  const { s, run, error, setError } = useSkyfall()
  const { approval, clarify, settings } = s
  const [text, setText] = useState('')
  const [hovered, stay, leave] = useHover()
  const input = useRef<HTMLInputElement>(null)
  const busy = !RESTING.includes(s.state)
  const ended = useBriefly(s.state)
  const mute = useMute()
  const typing = !!settings && (settings.typing || !settings.voice_enabled || mute)
  const open = hovered || !!text
  const writing = typing && open

  const turn = turns(s.messages, s.steps).at(-1)
  const said = turn?.items.findLast((x) => 'message' in x)?.message
  const [shown, dismiss] = useReading(said && `${said.id} ${said.text.length}`, said?.text ?? '', hovered)
  const good = ended === 'completed' ? ending(turn) : null
  // The AI names its task in a few words; a whole sentence of the user's does not fit.
  const goal = s.task && s.task.length <= 32 ? s.task : LABEL.executing
  const label = busy ? (LABEL[s.state] === LABEL.executing ? goal : LABEL[s.state]) : ended ? good?.text ?? LABEL[ended] : s.listening ? LABEL.listening : typing ? 'Click to type' : 'Click to talk'
  const reply = said && shown
  const talking = settings?.captions && s.partial
  useParts(run)

  const answer = (allow: boolean) => { if (approval) run(call('approve', { id: approval.id, allow })) }
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      stay(); leave()
      if (e.key !== 'Escape' || e.defaultPrevented) return
      if (approval) answer(false)
      else if (error) setError('')
      else if (reply) dismiss()
      else if (text) setText('')
      else run(call('hide_bar'))
    }
    // The shortcut brings the bar up with the keyboard.
    const focus = () => { stay(); leave() }
    addEventListener('keydown', key)
    addEventListener('focus', focus)
    return () => { removeEventListener('keydown', key); removeEventListener('focus', focus) }
  })
  useEffect(() => { if (writing && !approval && document.hasFocus()) input.current?.focus() }, [writing, approval])

  async function submit(value: string) {
    const t = value.trim()
    if (!t) return
    setText('')
    if (!(await run(call('submit', { text: t })))) setText((now) => now || t)
  }
  const control = (op: 'pause' | 'resume' | 'stop') => run(call('control', { op }))
  const listen = (on: boolean) => run(call('set_listening', { on }))
  const micOff = settings?.voice_enabled === false
  const mic = <button className="tool" aria-label="Microphone" aria-pressed={s.listening} disabled={micOff} title={micOff ? 'Voice is off in Settings' : s.listening ? 'Stop listening' : 'Start listening'} onClick={() => listen(!s.listening)}><Icon name="mic" /></button>
  const stop = (busy || s.listening) && <button className="stop" aria-label={busy ? 'Stop' : 'Stop listening'} title={busy ? `Stop (${plain(settings?.stop_shortcut ?? '')}, or Esc twice)` : 'Stop listening'} onClick={() => (busy ? control('stop') : listen(false))}><i /></button>
  const more = <>
    {busy && (s.state === 'paused'
      ? <button className="tool" aria-label="Resume" title="Resume" onClick={() => control('resume')}><Icon name="play" /></button>
      : <button className="tool" aria-label="Pause" title="Pause" onClick={() => control('pause')}><Icon name="pause" /></button>)}
    <button className="tool" aria-label="Settings" title="Settings" onClick={() => run(call('open_settings'))}><Icon name="settings" /></button>
  </>

  return (
    <main className="dock" onPointerEnter={stay} onPointerLeave={leave}>
      {writing ? (
        <form className="textbar glass" data-part data-tauri-drag-region onSubmit={(e) => { e.preventDefault(); submit(text) }}>
          <input ref={input} type="text" value={text} aria-label="Tell Skyfall what to do" autoComplete="off" maxLength={8000} style={{ width: `clamp(120px, ${text.length + 1}ch, 300px)` }}
            placeholder={busy ? label : s.listening ? 'Talk or type' : 'What should I do?'} onChange={(e) => setText(e.target.value)} />
          {mic}{more}{stop}
        </form>
      ) : (
        <div className="head" data-open={open} data-part data-tauri-drag-region>
          <button className="ball" aria-label={s.listening ? 'Stop listening' : 'Start listening'} disabled={micOff} onClick={() => listen(!s.listening)}><Orb state={busy ? s.state : (ended ?? s.state)} listening={s.listening} /></button>
          <div className="pill glass" data-tauri-drag-region>
            <span className="extra" inert={!open}>{mic}</span>
            <span key={label} className="label" data-busy={busy && s.state !== 'paused' && s.state !== 'awaiting_approval'}>{good && <Icon name={good.sure ? 'check' : 'info'} />}{label}</span>
            {stop}
            <span className="extra" inert={!open}>{more}</span>
          </div>
        </div>
      )}
      <span className="sr" role="status">{label}</span>
      {/* Finished replies only: the visible capsule also changes with every streamed word. */}
      <div className="sr" aria-live="polite">
        {turn?.items.map((x) => 'message' in x && (!busy || x.message.role === 'notice') && <p key={x.id}>{x.message.text}</p>)}
        {clarify && !approval && <p>{[clarify.question, ...clarify.options].join(', ')}</p>}
        {s.marks.map((m, i) => m.label && <p key={`mark-${i}`}>{m.label}</p>)}
      </div>

      {error && <Say text={error} role="alert" close={() => setError('')} />}
      {approval ? <ApprovalCard key={approval.id} approval={approval} answer={answer} />
        : clarify ? (
          <div className="ask" role="group" aria-label={clarify.question}>
            <Say text={clarify.question} />
            {clarify.options.map((o, i) => <button key={i} className="say option" data-part onClick={() => submit(o)}>{o}</button>)}
          </div>
        ) : talking ? <Say text={s.partial} quiet /> : reply && <Say key={said.id} text={said.text} writing={busy && said.role === 'assistant'} close={dismiss} />}
    </main>
  )
}

/** What Skyfall says: white on black, readable over anything. */
function Say({ text, role, writing, quiet, close }: { text: string; role?: string; writing?: boolean; quiet?: boolean; close?: () => void }) {
  return (
    <div className="say" data-part role={role} data-long={text.length > 110} data-quiet={quiet}>
      {close && <button className="close" aria-label="Close" title="Close" onClick={close}><Icon name="close" /></button>}
      <p tabIndex={text.length > 600 ? 0 : undefined}>{text}{writing && <i className="nib" />}</p>
    </div>
  )
}

/** Open while the pointer is there and for a moment after it left. The native side says when, because the window lets the mouse through. */
function useHover() {
  const [on, setOn] = useState(false)
  const timer = useRef(0)
  const stay = () => { clearTimeout(timer.current); setOn(true) }
  const leave = () => { clearTimeout(timer.current); timer.current = window.setTimeout(() => setOn(false), LEAVE_MS) }
  useEffect(() => {
    let off = () => {}, dead = false
    onHover((over) => (over ? stay() : leave())).then((un) => (dead ? un() : (off = un)))
    return () => { dead = true; off() }
  }, [])
  return [on, stay, leave] as const
}

/** Tells the native window which parts are drawn, whenever they change or move. */
function useParts(run: Run) {
  const last = useRef('')
  const report = () => {
    const k = devicePixelRatio
    const parts = [...document.querySelectorAll('[data-part]')].map((e) => {
      const r = e.getBoundingClientRect()
      return { x: Math.floor((r.x - 6) * k), y: Math.floor(Math.max(0, r.y - 6) * k), w: Math.ceil((r.width + 12) * k), h: Math.ceil((r.height + 12) * k) }
    })
    // devicePixelRatio also carries the Windows text-size setting, which the native scale does not.
    const a = { width: Math.ceil(WIDTH * k), height: Math.ceil(HEIGHT * k), parts }
    if (JSON.stringify(a) !== last.current) { last.current = JSON.stringify(a); run(call('set_bar_parts', a), true) }
  }
  useLayoutEffect(() => {
    report()
    const watch = new ResizeObserver(report)
    document.querySelectorAll('[data-part]').forEach((e) => watch.observe(e))
    return () => watch.disconnect()
  })
}

/** Shows a message for as long as it takes to read, and while the pointer is on it. */
function useReading(key: string | undefined, text: string, hold: boolean) {
  const [gone, setGone] = useState<string>()
  useEffect(() => {
    if (!key || key === gone || hold) return
    const t = setTimeout(() => setGone(key), reading(text))
    return () => clearTimeout(t)
  }, [key, gone, hold])
  return [!!key && key !== gone, () => setGone(key)] as const
}

/** No speech model yet, or no microphone: then typing is the only way in. */
function useMute() {
  const [mute, setMute] = useState(false)
  useEffect(() => {
    const look = () => call('setup_status').then((x) => setMute(!!x.voice.error || x.required_bytes > 0), () => {})
    look()
    addEventListener('focus', look)
    return () => removeEventListener('focus', look)
  }, [])
  return mute
}

/** How the last task ended, for a moment, so Skyfall can say so and then go quiet. The runtime itself moves on sooner. */
function useBriefly(state: TaskState) {
  const [end, setEnd] = useState<TaskState | null>(null)
  useEffect(() => {
    if (!RESTING.includes(state)) setEnd(null)
    else if (state === 'completed' || state === 'failed' || state === 'cancelled') setEnd(state)
  }, [state])
  useEffect(() => {
    if (!end) return
    const t = setTimeout(() => setEnd(null), 1800)
    return () => clearTimeout(t)
  }, [end])
  return end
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
    <div ref={card} className="approval glass" data-part role="alertdialog" aria-labelledby="why" aria-describedby={long ? undefined : 'what'} tabIndex={-1}>
      <h2 id="why">{approval.reason}</h2>
      <p id="what" {...(long && { className: 'long', role: 'region', 'aria-label': 'What you are approving', tabIndex: 0 })}>{approval.detail}</p>
      <div className="row">
        <button onClick={() => click(false)}>Deny</button>
        <button className="primary" onClick={() => click(true)}>Allow</button>
      </div>
    </div>
  )
}
