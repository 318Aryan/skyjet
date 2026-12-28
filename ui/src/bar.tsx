import { useEffect, useRef, useState } from 'react'
import { call, type Approval, type TaskState } from './ipc'
import { armed, ending, lengthy, plain, reading, turns } from './logic'
import { Orb } from './orb'
import { Icon, useSkyfall, type Run } from './shared'

const LABEL: Record<TaskState, string> = {
  idle: 'Ready', listening: 'Listening', interpreting: 'Understanding', preparing: 'Preparing', executing: 'Working', paused: 'Paused',
  awaiting_approval: 'Needs your approval', recovering: 'Trying another way', completed: 'Done', failed: 'Did not finish', cancelled: 'Stopped',
}
const RESTING: TaskState[] = ['idle', 'listening', 'completed', 'failed', 'cancelled']
const ORB = 56, WIDE = 460, MARGIN = 16, MOVE_MS = 260, LEAVE_MS = 2500

/** An orb that opens into a bar under the pointer. Anything Skyfall has to say appears in a card below it. */
export function Bar() {
  const { s, run, error, setError } = useSkyfall()
  const { approval, clarify, settings } = s
  const [text, setText] = useState('')
  const [hovered, stay, leave] = useHover()
  const input = useRef<HTMLInputElement>(null)
  const card = useRef<HTMLDivElement>(null)
  const busy = !RESTING.includes(s.state)
  const ended = useBriefly(s.state)
  const mute = useMute()
  const typing = !!settings && (settings.typing || !settings.voice_enabled || mute)
  const open = hovered || !!text

  const turn = turns(s.messages, s.steps).at(-1)
  const said = turn?.items.findLast((x) => 'message' in x)?.message
  const [shown, dismiss] = useReading(said && `${said.id} ${said.text.length}`, said?.text ?? '', hovered)
  const status = LABEL[s.state]
  const step = s.steps.at(-1)
  const good = ended === 'completed' ? ending(turn) : null
  const doing = busy ? (s.state === 'executing' && step?.status === 'running' ? step.label : status) : ended ? good?.text ?? LABEL[ended] : ''
  // The short phases before acting would only be noise to a screen reader.
  const aloud = s.state === 'interpreting' || s.state === 'preparing' ? LABEL.executing : busy ? status : doing || (s.listening ? LABEL.listening : '')
  const line = s.partial ? <Words text={s.partial} /> : doing ? <span key={doing} className="doing" data-state={busy ? s.state : ended}>{!busy && good && <Icon name={good.sure ? 'check' : 'info'} />}{doing}</span> : null

  const reply = said && shown
  const needs = !!(approval || clarify || error)
  const caption = !open && !needs && !reply && line
  const popup = needs || !!reply || !!caption
  const fit = useFit(card, open, popup, run)

  const answer = (allow: boolean) => { if (approval) run(call('approve', { id: approval.id, allow })) }
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      stay(); leave()
      if (e.key !== 'Escape' || e.defaultPrevented) return
      if (approval) answer(false)
      else if (error) setError('')
      else if (reply) dismiss()
      else run(call('hide_bar'))
    }
    // The shortcut brings the bar up with the keyboard.
    const focus = () => { stay(); leave(); if (!approval) input.current?.focus() }
    addEventListener('keydown', key)
    addEventListener('focus', focus)
    return () => { removeEventListener('keydown', key); removeEventListener('focus', focus) }
  })

  async function submit(value: string) {
    const t = value.trim()
    if (!t) return
    setText('')
    if (!(await run(call('submit', { text: t })))) setText((now) => now || t)
  }
  const control = (op: 'pause' | 'resume' | 'stop') => run(call('control', { op }))
  const micOff = settings?.voice_enabled === false

  return (
    <main className="dock" style={{ '--screen': `${screen.availHeight}px` } as React.CSSProperties} onPointerEnter={stay} onPointerMove={stay} onPointerLeave={leave}>
      <header className="bar" data-open={open} style={{ width: fit.width }} data-tauri-drag-region>
        <button className="mic" aria-pressed={s.listening} disabled={micOff} aria-label="Microphone"
          title={micOff ? 'Voice is off in Settings' : s.listening ? 'Stop listening' : 'Start listening'}
          onClick={() => run(call('set_listening', { on: !s.listening }))}><Orb state={busy ? s.state : (ended ?? s.state)} listening={s.listening} /><Icon name="mic" /></button>
        <div className="rest" inert={!open} data-tauri-drag-region>
          <form className="command" onSubmit={(e) => { e.preventDefault(); submit(text) }} data-tauri-drag-region>
            {typing && <input ref={input} type="text" value={text} aria-label="Tell Skyfall what to do" autoComplete="off" maxLength={8000} placeholder={line ? '' : clarify ? 'Type or say your answer' : 'Tell Skyfall what to do'} onChange={(e) => setText(e.target.value)} />}
            <div className="live" hidden={!!text}>{line ?? (!typing && <span className="doing">{s.listening ? 'Listening' : 'Click the orb to talk'}</span>)}</div>
          </form>
          {busy && (s.state === 'paused'
            ? <button className="tool" aria-label="Resume" title="Resume" onClick={() => control('resume')}><Icon name="play" /></button>
            : <button className="tool" aria-label="Pause" title="Pause" onClick={() => control('pause')}><Icon name="pause" /></button>)}
          {busy && <button className="round stop" aria-label="Stop" title={`Stop (${plain(settings?.stop_shortcut ?? '')})`} onClick={() => control('stop')}><i /></button>}
          <button className="tool" aria-label="Settings" title="Settings" onClick={() => run(call('open_settings'))}><Icon name="settings" /></button>
        </div>
      </header>
      <span className="sr" role="status">{aloud}</span>
      {/* Finished replies only: the visible card also changes with every streamed word. */}
      <div className="sr" aria-live="polite">
        {turn?.items.map((x) => 'message' in x && (!busy || x.message.role === 'notice') && <p key={x.id}>{x.message.text}</p>)}
        {clarify && !approval && <p>{[clarify.question, ...clarify.options].join(', ')}</p>}
        {s.marks.map((m, i) => m.label && <p key={`mark-${i}`}>{m.label}</p>)}
      </div>

      {popup && (
        <div ref={card} className={caption ? 'card caption' : 'card'}>
          {error && <p className="error" role="alert"><span>{error}</span><button className="quiet" aria-label="Dismiss" onClick={() => setError('')}><Icon name="close" /></button></p>}
          {approval && <ApprovalCard key={approval.id} approval={approval} answer={answer} />}
          {clarify && !approval && (
            <div className="clarify" role="group" aria-label={clarify.question}>
              <p>{clarify.question}</p>
              {clarify.options.map((o, i) => <button key={i} onClick={() => submit(o)}>{o}</button>)}
            </div>
          )}
          {!needs && reply && (
            <div className="reply" data-role={said.role} tabIndex={0} role="group" aria-label="Skyfall says">
              <p>{said.text}</p>
              <button className="quiet" aria-label="Close" title="Close" onClick={dismiss}><Icon name="close" /></button>
            </div>
          )}
          {caption}
        </div>
      )}
    </main>
  )
}

/** Open while the pointer is there and for a moment after it left. */
function useHover() {
  const [on, setOn] = useState(false)
  const timer = useRef(0)
  const stay = () => { clearTimeout(timer.current); setOn(true) }
  const leave = () => { clearTimeout(timer.current); timer.current = window.setTimeout(() => setOn(false), LEAVE_MS) }
  return [on, stay, leave] as const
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

/** The native window kept around the orb, bar and card: grown before the movement, shrunk after it. */
function useFit(card: React.RefObject<HTMLDivElement | null>, open: boolean, popup: boolean, run: Run) {
  const [height, setHeight] = useState(0)
  useEffect(() => {
    if (!popup || !card.current) return setHeight(0)
    const watch = new ResizeObserver(() => setHeight(card.current?.offsetHeight ?? 0))
    watch.observe(card.current)
    return () => watch.disconnect()
  }, [popup])
  const width = open ? WIDE : ORB
  const w = popup ? WIDE : width, h = ORB + (popup ? 10 + height : 0)
  const was = useRef([0, 0])
  useEffect(() => {
    const size = (w: number, h: number) => {
      was.current = [w, h]
      // devicePixelRatio also carries the Windows text-size setting, which the native scale does not.
      run(call('set_bar_size', { width: Math.ceil((w + 2 * MARGIN) * devicePixelRatio), height: Math.ceil((h + 2 * MARGIN) * devicePixelRatio) }), true)
    }
    const [ow, oh] = was.current as [number, number]
    if (w > ow || h > oh) size(Math.max(w, ow), Math.max(h, oh))
    if (w >= ow && h >= oh) return
    const t = setTimeout(() => size(w, h), MOVE_MS + 20)
    return () => clearTimeout(t)
  }, [w, h])
  return { width }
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

/** Words keep their place as the transcript is revised, so only new ones fade in. */
const Words = ({ text }: { text: string }) => <span className="words">{text.split(/\s+/).map((w, i) => <span key={i}>{w} </span>)}</span>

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
