import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { call, onNative, type Approval, type Room, type TaskState } from './ipc'
import { RESTING, armed, cut, ending, lengthy, pace, plain, reading, seating, taken, turns } from './logic'
import { Orb } from './orb'
import { play, type Sound } from './sound'
import { Icon, useSkyjet, type Run } from './shared'

const LABEL: Record<TaskState, string> = {
  idle: 'Ready', listening: 'Listening', interpreting: 'Working', preparing: 'Yes, on it', executing: 'Working', paused: 'Paused',
  awaiting_approval: 'Needs your yes', recovering: 'Trying again', completed: 'Done', failed: 'Did not finish', cancelled: 'Stopped',
}
/** The window is this big all the time, with the orb in its middle; only what is drawn takes the mouse. Mirrors `shell.rs`. */
const WIDTH = 640, HEIGHT = 1200, LEAVE_MS = 2500
/** A press that moves this far drags the orb instead. */
const SLIP = 5
/** How long something stays to finish leaving. The style sheet's exits are shorter. */
const EXIT_MS = 240

/** An orb over a small pill that says what is going on. Pointing at it brings out its buttons, or turns it into a text bar with
 *  the orb at its front; answers appear below it, or above it low on the screen. Everything is one set of elements that change place, so any movement can turn round. */
export function Bar() {
  const { s, run, error, setError } = useSkyjet((e) => { if (e.type === 'aside') aside.current() })
  const { approval, clarify, settings } = s
  const aside = useRef(() => {})
  const [text, setText] = useState('')
  const [sent, setSent] = useState({ id: 0, text: '' })
  const [hovered, stay, leave] = useHover()
  const input = useRef<HTMLInputElement>(null)
  const busy = !RESTING.includes(s.state)
  const ended = useBriefly(s.state)
  const mute = useMute()
  const out = useOut()
  const gone = useSounds(s.listening, approval?.id, ended)
  const drag = useDrag(run)
  const typing = !!settings && (settings.typing || mute)
  const open = hovered || !!text
  const writing = typing && open

  const turn = turns(s.messages, s.steps).at(-1)
  const said = turn?.items.findLast((x) => 'message' in x)?.message
  const [shown, dismiss] = useReading(said && `${said.id} ${said.text.length}`, said?.text ?? '', hovered)
  aside.current = dismiss
  const good = ended === 'completed' ? ending(turn) : null
  // The AI names its task in a few words; a whole sentence of the user's does not fit.
  const goal = s.task && s.task.length <= 32 ? taken(s.task) : LABEL.executing
  const label = busy ? (LABEL[s.state] === LABEL.executing ? goal : LABEL[s.state]) : ended ? good?.text ?? LABEL[ended] : s.listening ? LABEL.listening : typing ? 'Click to type' : 'Click to talk'
  // Seen only: read aloud, every step would be too much.
  const step = busy && LABEL[s.state] === LABEL.executing ? turn?.items.flatMap((x) => ('steps' in x ? x.steps : [])).at(-1)?.label : null
  const count = busy && LABEL[s.state] === LABEL.executing ? s.progress : null
  const reply = said && shown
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
    if (value === text) setSent({ id: sent.id + 1, text: t })
    if (!(await run(call('submit', { text: t })))) setText((now) => now || t)
  }
  const control = (op: 'pause' | 'resume' | 'stop') => run(call('control', { op }))
  const listen = (on: boolean) => run(call('set_listening', { on }))
  const mic = <button type="button" className="tool" aria-label="Microphone" aria-pressed={s.listening} title={s.listening ? 'Stop listening' : 'Start listening'} onClick={() => listen(!s.listening)}><Icon name="mic" /></button>
  const paused = s.state === 'paused'
  const hint = busy ? step ?? label : s.listening ? 'Talk or type' : 'What should I do?'

  return (
    <main className="dock" data-gone={gone} data-ended={ended} onPointerEnter={stay} onPointerLeave={leave}>
      <form className="head" data-bar={writing} {...drag} onSubmit={(e) => { e.preventDefault(); submit(text) }}>
        <button type="button" className="ball" data-part aria-label={s.listening && !busy ? 'Stop listening' : 'Start listening'} onClick={() => listen(busy || !s.listening)}><Orb state={busy ? s.state : (ended ?? 'idle')} listening={s.listening} hollow={out} />{settings?.allow_all && <span className="unasked" title="Skyjet does everything without asking (Settings, Privacy)" />}</button>
        <button type="button" className="close hide" data-part data-on={open} tabIndex={open ? 0 : -1} aria-label="Hide Skyjet" title="Hide" onClick={() => run(call('hide_bar'))}><Icon name="close" /></button>
        <div className="pill glass" data-open={open} data-uneven={open && !writing && busy} data-part>
          <Slide on={open && !writing}>{mic}</Slide>
          <Words text={writing ? (text ? '' : hint) : step ?? label} count={writing && text ? null : count} hint={writing} busy={busy && !paused && s.state !== 'awaiting_approval'} icon={!writing && good && <Icon name={good.sure ? 'check' : 'info'} />} letters={writing ? text.length : null}>
            {writing && <input ref={input} type="text" value={text} aria-label="Tell Skyjet what to do" autoComplete="off" maxLength={8000} onChange={(e) => setText(e.target.value)} />}
            {!!sent.id && <span key={sent.id} className="sent" aria-hidden="true">{sent.text}</span>}
          </Words>
          {/* Only while there is something to stop: a second press would otherwise switch the microphone off. */}
          <Slide on={busy}>
            <button type="button" className="stop" aria-label={busy ? 'Stop' : 'Stop listening'} title={busy ? `Stop (${plain(settings?.stop_shortcut ?? '')}, or Esc twice)` : 'Stop listening'} onClick={() => (busy ? control('stop') : listen(false))}><i /></button>
          </Slide>
          <Slide on={writing}>{mic}</Slide>
          <Slide on={open && busy}>
            <button type="button" className="tool" aria-label={paused ? 'Resume' : 'Pause'} title={paused ? 'Resume' : 'Pause'} onClick={() => control(paused ? 'resume' : 'pause')}><Icon name={paused ? 'play' : 'pause'} /></button>
          </Slide>
          <Slide on={open && !busy && s.marks.some((m) => m.id)}>
            <button type="button" className="tool" aria-label="Clear the drawing" title="Clear the drawing (or press Esc twice)" onClick={() => control('stop')}><Icon name="remove" /></button>
          </Slide>
          <Slide on={open}>
            <button type="button" className="tool" aria-label="Home and settings" title="Home and settings" onClick={() => run(call('open_settings'))}><Icon name="settings" /></button>
          </Slide>
        </div>
      </form>
      <span className="sr" role="status">{label}</span>
      {/* Not in the status: there to be read, without being announced at every tick. */}
      {count && <span className="sr">{count}</span>}
      {/* Finished replies only: the visible capsule also changes with every streamed word. */}
      <div className="sr" aria-live="polite">
        {turn?.items.map((x) => 'message' in x && (!busy || x.message.role === 'notice') && <p key={x.id}>{x.message.text}</p>)}
        {clarify && !approval && <p>{[clarify.question, ...clarify.options].join(', ')}</p>}
        {s.marks.map((m, i) => m.label && <p key={`mark-${m.id ?? `at ${i}`}`}>{m.label}</p>)}
      </div>

      <Stack id={error}><Say text={error} role="alert" close={() => setError('')} /></Stack>
      {approval ? <Stack id={`approval ${approval.id}`}><ApprovalCard approval={approval} answer={answer} paused={paused} /></Stack>
        : clarify ? (
          <Stack id={clarify.question}>
            <div className="ask" role="group" aria-label={clarify.question}>
              <Say text={clarify.question} />
              {clarify.options.map((o, i) => <button key={i} className="option" data-part style={{ '--i': i } as CSSProperties} onClick={() => submit(o)}>{o}</button>)}
            </div>
          </Stack>
        ) : <Stack id={reply ? `${said.id}` : ''}>{reply && <Say text={said.text} writing={busy && said.role === 'assistant'} close={dismiss} />}</Stack>}
    </main>
  )
}

/** What was shown under earlier ids stays for a moment, marked `out`, so that it can leave while its successor arrives. */
function useKept<T>(id: string, value: T) {
  const [rows, setRows] = useState([{ id, value }])
  const latest = useRef(value)
  if (rows.at(-1)!.id !== id) {
    const past = [...rows.slice(0, -1), { id: rows.at(-1)!.id, value: latest.current }]
    setRows([...past.filter((r) => r.id !== id), { id, value }])
  } else latest.current = value
  useEffect(() => {
    if (rows.length < 2) return
    const t = setTimeout(() => setRows((now) => now.slice(-1)), EXIT_MS)
    return () => clearTimeout(t)
  }, [rows])
  return rows.map((r, i) => (i < rows.length - 1 ? { ...r, out: true } : { id, value, out: false }))
}

/** One thing said at a time, growing out of the pill and shrinking back towards it. An empty id shows nothing. */
function Stack({ id, children }: { id: string; children: ReactNode }) {
  return <div className="stack">{useKept(id, children).map((r) => r.id && <div key={r.id} className="card" data-out={r.out} inert={r.out}>{r.value}</div>)}</div>
}

/** A button that slides in and out of the pill. */
const Slide = ({ on, children }: { on: boolean; children: ReactNode }) => <span className="slide" data-on={on} inert={!on}>{children}</span>

/** The words in the pill or the hint in the text bar. Old ones blur away as new ones come, while the field takes the new width. */
function Words({ text, count, hint, busy, icon, letters, children }: { text: string; count: string | null; hint: boolean; busy: boolean; icon: ReactNode; letters: number | null; children: ReactNode }) {
  const field = useRef<HTMLSpanElement>(null)
  const rows = useKept(`${hint} ${text}`, { text, count, hint, busy, icon })
  useLayoutEffect(() => {
    const live = field.current!.querySelector<HTMLElement>('.label:not([data-out="true"])')!
    field.current!.style.setProperty('--fit', `${live.offsetWidth + 1}px`)
  }, [text, count, hint, !!icon])
  return (
    <span ref={field} className="words" style={{ width: letters === null ? undefined : `clamp(150px, ${letters + 1}ch, 300px)` }} data-typed={!!letters}>
      {rows.map(({ id, out, value }) => <span key={id} className="label" aria-hidden="true" data-out={out} data-hint={value.hint} data-busy={value.busy && !value.hint}>{value.icon}{value.count ? <><span>{value.text}</span><b>{value.count}</b></> : value.text}</span>)}
      {children}
    </span>
  )
}

/** What Skyjet says: white on black, readable over anything. It opens from a dot, and the words are written into it. */
function Say({ text, role, writing, close }: { text: string; role?: string; writing?: boolean; close?: () => void }) {
  const box = useRef<HTMLDivElement>(null), words = useRef<HTMLParagraphElement>(null), next = useRef<HTMLSpanElement>(null)
  const n = useWritten(text)
  const done = n >= text.length
  // The rest of the text is there but unseen: it decides the width and the line breaks, so that no word moves once it is written.
  // The box is as high as the pen will need in a moment, so that a new line never waits for room.
  useLayoutEffect(() => {
    const p = words.current!, soon = next.current!
    box.current!.style.width = `${p.offsetWidth}px`
    box.current!.style.height = `${done ? p.offsetHeight : Math.min(p.offsetHeight, soon.offsetTop + soon.offsetHeight + 8)}px`
  }, [n, text])
  return (
    <div ref={box} className="say" data-part role={role}>
      {close && <button className="close" aria-label="Close" title="Close" onClick={close}><Icon name="close" /></button>}
      <div className="sheet"><p ref={words} tabIndex={text.length > 600 ? 0 : undefined}>{text.slice(0, n)}<i className="nib" data-on={writing || !done} data-wait={done} /><span ref={next}>{text.slice(n, n + 16)}</span><span>{text.slice(n + 16)}</span></p></div>
    </div>
  )
}

/** What was last written to its end: when it comes back from behind a question it is simply there. */
let told = ''
/** How many letters of the text are written by now. */
function useWritten(text: string) {
  const [n, setN] = useState(text === told ? text.length : 0)
  const pen = useRef({ at: n, rate: 50 }).current
  useEffect(() => {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) pen.at = text.length
    let last = performance.now(), frame = 0
    const step = (now: number) => {
      const dt = Math.min(50, Math.max(0, now - last))
      last = now
      pen.rate = pace(pen.rate, Math.max(0, text.length - pen.at), dt)
      pen.at = Math.min(text.length, pen.at + pen.rate * dt / 1000)
      setN(cut(text, Math.floor(pen.at)))
      if (pen.at < text.length) frame = requestAnimationFrame(step)
      else told = text
    }
    step(last)
    return () => cancelAnimationFrame(frame)
  }, [text])
  return n
}

/** Open while the pointer is there and for a moment after it left. The native side says when, because the window lets the mouse through. */
function useHover() {
  const [on, setOn] = useState(false)
  const timer = useRef(0)
  const stay = () => { clearTimeout(timer.current); setOn(true) }
  const leave = () => { clearTimeout(timer.current); timer.current = window.setTimeout(() => setOn(false), LEAVE_MS) }
  useEffect(() => onNative('hover', (over) => (over ? stay() : leave())), [])
  return [on, stay, leave] as const
}

/** While the AI's pointer is out of the orb. */
function useOut() {
  const [out, setOut] = useState(false)
  useEffect(() => onNative('trip', (t) => setOut(t.out)), [])
  return out
}

/** Whatever is grabbed, the orb and its buttons too, moves the bar once the mouse has moved a little. A press that stays is a click. */
function useDrag(run: Run) {
  const moved = useRef(false)
  return {
    onPointerDown: (e: React.PointerEvent) => {
      moved.current = false
      // In the text field it marks words. A finger does not move the mouse that the orb would follow.
      if (e.button || e.pointerType === 'touch' || e.target instanceof HTMLInputElement) return
      const { screenX: x, screenY: y } = e, stop = new AbortController()
      addEventListener('pointermove', (m) => {
        if (!m.buttons) return stop.abort()
        if (Math.hypot(m.screenX - x, m.screenY - y) < SLIP) return
        stop.abort()
        moved.current = true
        run(call('drag_bar'), true)
      }, { signal: stop.signal })
      addEventListener('pointerup', () => stop.abort(), { signal: stop.signal })
    },
    // Letting go over the button would press it. Keys, which have no `detail`, always do.
    onClickCapture: (e: React.MouseEvent) => { if (moved.current && e.detail) { e.preventDefault(); e.stopPropagation() } },
  }
}

/** Fits everything around the orb into the screen it is on. True if that changed anything. */
function seat(r: Room) {
  const { up, left, right, room } = seating(r, devicePixelRatio), root = document.documentElement
  const was = root.style.cssText + root.dataset.up
  root.dataset.up = String(up)
  for (const [name, v] of [['--left', left], ['--right', right], ['--room', room]] as const) root.style.setProperty(name, `${v}px`)
  return root.style.cssText + root.dataset.up !== was
}

/** Tells the native window which parts are drawn: at once when something changes, ten times a second while it moves, and when it has arrived. */
function useParts(run: Run) {
  const last = useRef(''), due = useRef(0)
  const soon = () => { due.current ||= window.setTimeout(() => { due.current = 0; report() }, 100) }
  const report = () => {
    if (due.current) return
    const k = devicePixelRatio
    const parts = [...document.querySelectorAll('[data-part]:not([data-out="true"] *)')].map((e) => {
      const r = e.getBoundingClientRect()
      return { x: Math.floor((r.x - 6) * k), y: Math.floor(Math.max(0, r.y - 6) * k), w: Math.ceil((r.width + 12) * k), h: Math.ceil((r.height + 12) * k) }
    })
    // devicePixelRatio also carries the Windows text-size setting, which the native scale does not.
    const a = { width: Math.ceil(WIDTH * k), height: Math.ceil(HEIGHT * k), parts }
    if (JSON.stringify(a) !== last.current) { last.current = JSON.stringify(a); run(call('set_bar_parts', a).then((r) => { if (seat(r)) soon() }), true) }
    const moving = document.getAnimations().some((x) => x.playState === 'running' && x.effect?.getComputedTiming().endTime !== Infinity)
    if (moving) soon()
  }
  useLayoutEffect(() => {
    report()
    const watch = new ResizeObserver(report)
    document.querySelectorAll('[data-part]').forEach((e) => watch.observe(e))
    return () => watch.disconnect()
  })
  useEffect(() => {
    const off = onNative('room', (r) => { if (seat(r)) soon() })
    // The scale of the screen changed.
    addEventListener('resize', soon)
    return () => { off(); removeEventListener('resize', soon) }
  }, [])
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

/** How the last task ended, for a moment, so Skyjet can say so and then go quiet. The runtime itself moves on sooner. */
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

/** The orb is heard only while it is there: the first start has sounds of its own. Says whether it has left. */
function useSounds(listening: boolean, asking: number | undefined, ended: TaskState | null) {
  const [gone, setGone] = useState<boolean>()
  const there = useRef(false), first = useRef(true)
  useEffect(() => onNative('chime', (c) => {
    play(c)
    if (c === 'appear' || c === 'vanish') { there.current = c === 'appear'; setGone(c === 'vanish') }
  }), [])
  const say = (c: Sound) => { if (there.current) play(c) }
  useEffect(() => { if (first.current) first.current = false; else say(listening ? 'listen' : 'hush') }, [listening])
  useEffect(() => { if (asking) say('ask') }, [asking])
  useEffect(() => { if (ended === 'completed') say('good'); if (ended === 'failed') say('bad') }, [ended])
  return gone
}

function ApprovalCard({ approval, answer, paused }: { approval: Approval; answer: (allow: boolean) => void; paused: boolean }) {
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
      {approval.task && !approval.seconds && <div className="soon">Waits while you type, click or talk</div>}
      {approval.seconds && <div className="soon" data-paused={paused} style={{ '--s': `${approval.seconds}s` } as CSSProperties}>{approval.task ? 'Starts' : 'Goes ahead'} in {approval.seconds} seconds unless you say {approval.task ? '"not now"' : 'no'}<i /></div>}
      <div className="row">
        <button onClick={() => click(false)}>{approval.task ? 'Not now' : 'Deny'}</button>
        <button className="primary" onClick={() => click(true)}>{approval.task ? 'Start now' : 'Allow'}</button>
      </div>
    </div>
  )
}
