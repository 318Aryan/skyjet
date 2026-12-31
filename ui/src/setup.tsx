import { useEffect, useRef, useState } from 'react'
import { flushSync } from 'react-dom'
import { play } from './sound'
import { call, onUiEvent, type SetupStatus } from './ipc'
import { RESTING, turns } from './logic'
import { Burst, Orb } from './orb'
import { Providers } from './providers'
import { Extensions } from './browser'
import { Microphone, Shortcuts, useLoad, type Props } from './settings'
import { Icon, Keys, STATUS, useSkyjet, type State } from './shared'
import { Training } from './train'

type StepProps = Props & { live: State; next: () => void }
const STEPS = [['Welcome', Welcome], ['Voice', Voice], ['AI', AI], ['Extension', Extension], ['Shortcut', Shortcut], ['Try', Try]] as const
const wanted = new URLSearchParams(location.search).get('step')
const calm = () => matchMedia('(prefers-reduced-motion: reduce)').matches

/** The orb and the cards lean towards the pointer. */
function lean(e: React.PointerEvent<HTMLElement>) {
  const at = (el: HTMLElement) => { const r = el.getBoundingClientRect(); el.style.setProperty('--x', ((e.clientX - r.x) / r.width - 0.5).toFixed(3)); el.style.setProperty('--y', ((e.clientY - r.y) / r.height - 0.5).toFixed(3)) }
  at(e.currentTarget)
  const card = (e.target as Element).closest<HTMLElement>('.plans > section')
  if (card) at(card)
}

/** Comes in letter by letter, or word by word where the words arrive while someone speaks. */
function Fly({ text, by = 'letter' }: { text: string; by?: 'letter' | 'word' }) {
  let n = 0
  return (
    <>
      <span className="sr">{text}</span>
      <span className="fly" aria-hidden="true">{text.split(' ').map((w, i) => (
        <span key={by === 'word' ? i : `${text}${i}`} className={/^Skyjet/.test(w) ? 'word shine' : 'word'}>{(by === 'word' ? [w] : [...w]).map((l, j) => <i key={j} style={{ '--i': by === 'word' ? 0 : n++ } as React.CSSProperties}>{l}</i>)}</span>
      ))}</span>
    </>
  )
}

function Flood() {
  useEffect(() => play('done'), [])
  return <span className="flood" aria-hidden="true" />
}

export function Setup() {
  const { s, save, run, error, setError } = useSkyjet()
  const [at, setAt] = useState(Math.max(0, STEPS.findIndex(([n]) => n === wanted)))
  const [name, Page] = STEPS[at]!
  const page = useRef<HTMLElement>(null)
  const [leaving, setLeaving] = useState(false)
  // Everything falls into the orb, and the real one takes over.
  const finish = () => { play('leave'); setLeaving(true); setTimeout(() => run(call('finish_setup')).then((ok) => { if (!ok) setLeaving(false) }), calm() ? 0 : 620) }
  // The rings round the orb follow the voice.
  useEffect(() => {
    let off = () => {}, dead = false
    onUiEvent((e) => { if (e.type === 'level') page.current?.style.setProperty('--v', Math.min(1, Math.max(0, (e.rms - 0.35) * 2)).toFixed(2)) }).then((un) => (dead ? un() : (off = un)))
    return () => { dead = true; off() }
  }, [])
  // The orb of one step glides to its place in the next.
  const go = (i: number) => {
    if (i) play('next')
    const turn = () => { setError(''); setAt(i) }
    if (calm()) turn()
    else document.startViewTransition(() => flushSync(turn))
  }
  // A screen reader hears the new step, and Tab starts from its top.
  useEffect(() => page.current?.querySelector('h1')?.focus(), [at])
  return (
    <div className="setup" data-step={name} data-leaving={leaving} onPointerMove={lean}>
      <div className="sky" aria-hidden="true" />
      <header>
        <button className="tool" aria-label="Back" title="Back" disabled={!at} onClick={() => go(at - 1)}><Icon name="back" /></button>
        <ol className="dots" aria-label="Setup steps">{STEPS.map(([n], i) => <li key={n} data-on={i === at} aria-current={i === at ? 'step' : undefined}><span className="sr">{`Step ${i + 1} of ${STEPS.length}`}</span></li>)}</ol>
        <button className="quiet" onClick={finish}>Skip</button>
      </header>
      <main key={name} ref={page}>
        {error && <p className="error" role="alert"><span>{error}</span></p>}
        {s.settings && <Page settings={s.settings} save={save} run={run} live={s} next={() => (at < STEPS.length - 1 ? go(at + 1) : finish())} />}
      </main>
    </div>
  )
}

const WISHES = ['Open YouTube and play some lo-fi', 'Find the cheapest wireless mouse', 'Turn the volume down a bit', 'WhatsApp kholo', 'What does this page say, in short?']

/** Written as if someone were saying it, and the orb moves with every syllable. */
function Wishes() {
  const line = useRef<HTMLParagraphElement>(null)
  useEffect(() => {
    const el = line.current!, page = el.closest('main')!
    play('rise')
    if (calm()) { el.textContent = WISHES[0]!; return }
    let i = 0, n = 0, back = false, t = 0
    const step = () => {
      const w = WISHES[i]!
      n += back ? -2 : 1
      el.textContent = w.slice(0, Math.max(0, n))
      page.style.setProperty('--v', back || n >= w.length ? '0' : (0.25 + Math.random() * 0.75).toFixed(2))
      if (!back && n >= w.length) { back = true; t = window.setTimeout(step, 1500) }
      else if (back && n <= 0) { back = false; n = 0; i = (i + 1) % WISHES.length; t = window.setTimeout(step, 350) }
      else t = window.setTimeout(step, back ? 14 : w[n - 1] === ' ' ? 95 : 48)
    }
    t = window.setTimeout(step, 1500)
    return () => clearTimeout(t)
  }, [])
  return <p className="wishes" aria-hidden="true" ref={line} />
}

function Welcome({ next }: StepProps) {
  return (
    <>
      <h1 tabIndex={-1}><Fly text="Say it. Skyjet does it." /></h1>
      <Wishes />
      <button className="primary" onClick={next}>Get started</button>
      <span className="big-orb"><Orb large state="idle" listening={false} /></span>
    </>
  )
}

const size = (bytes: number) => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`)

function useStatus() {
  const [st, setSt] = useState<SetupStatus | null>(null)
  useEffect(() => {
    let current = true
    const look = () => call('setup_status').then((x) => { if (current) setSt(x) }, () => {})
    look()
    const t = setInterval(look, 700)
    return () => { current = false; clearInterval(t) }
  }, [])
  return st
}

/** Offers whatever voice models are missing. Shows nothing when all are there. */
export function Models() {
  const st = useStatus()
  const [hindi, setHindi] = useState(true)
  if (!st || (!st.required_bytes && !st.optional_bytes && !st.download.active)) return null
  const { download: d, required_bytes: need, optional_bytes: more } = st
  if (d.active) return (
    <div className="download">
      <div className="row"><span role="status">{d.doing === 'Downloading' ? 'Downloading the voice models' : d.doing}</span><span className="spacer" /><span className="ms">{size(d.done)} of {size(d.total)}</span><button onClick={() => call('cancel_download')}>Stop</button></div>
      <progress aria-label="Download" max={d.total} value={d.done} />
    </div>
  )
  return (
    <div className="download">
      {need > 0
        ? <>{more > 0 && <label className="tick"><input type="checkbox" checked={hindi} onChange={(e) => setHindi(e.target.checked)} />Also get the Hindi and Hinglish model ({size(more)}). It helps with unclear speech too, and uses about 700 MB more memory while it is needed.</label>}</>
        : <p>The Hindi and Hinglish model is not downloaded. It also helps with unclear speech.</p>}
      <div className="row gap"><button className="primary" onClick={() => call('download_models', { optional: need ? hindi : true })}>Download {size(need + (need && !hindi ? 0 : more))}</button></div>
      {d.error && <p className="why" role="alert"><Icon name="warning" />{d.error}</p>}
    </div>
  )
}

/** The orb that listens, and the words under it. */
const Hero = ({ on, live, label, disabled, onClick, title, spoken = false, party = false, children }: { spoken?: boolean; party?: boolean; on: boolean; live: State; label: string; disabled: boolean; onClick: () => void; title: string; children: React.ReactNode }) => {
  useEffect(() => { if (party) play('heard') }, [party])
  return (
  <>
    <button className="big-orb" aria-label={label} aria-pressed={on} disabled={disabled} onClick={onClick}><Orb large state={live.state === 'listening' ? 'idle' : live.state} listening={on} />{party && <Burst />}</button>
    <h1 tabIndex={-1}><Fly text={title} by={spoken ? 'word' : 'letter'} /></h1>
    <p className="under" role="status">{children}</p>
  </>
  )
}

/** A practice run: what is heard is only shown here. */
function Voice({ settings, save, run, live, next }: StepProps) {
  const st = useStatus()
  const ready = !!st?.voice.ready
  const missing = !!st && (!!st.required_bytes || st.download.active)
  const [on, setOn] = useState(false)
  const [heard, setHeard] = useState('')
  const [enrolled, reload] = useLoad(run, () => call('voice_enrolled'))
  const [training, setTraining] = useState(false)
  useEffect(() => {
    if (!on) return
    run(call('rehearse', { on: true }))
    return () => { call('rehearse', { on: false }).catch(() => {}) }
  }, [on, settings.voice.input_device])
  useEffect(() => { if (on && live.partial) setHeard(live.partial) }, [on, live.partial])
  const listen = () => { setHeard(''); setOn(!on) }
  return (
    <>
      <Hero on={on} live={live} label={on ? 'Stop the microphone' : 'Try the microphone'} disabled={!ready} onClick={listen} spoken={!!heard} party={!!heard}
        title={heard ? `“${heard}”` : missing ? 'First, its ears' : on ? 'Say “open YouTube”' : 'Can it hear you?'}>
        {heard ? <><Icon name="check" /> Loud and clear</> : on ? 'Just practice. Nothing opens yet.' : ready ? 'Say anything.' : missing ? 'One download. Then your voice works without the internet.' : st?.voice.error ?? 'Getting ready to listen'}
      </Hero>
      <Models />
      {ready && (
        <div className="go">
          {heard ? <button className="primary" onClick={next}>Continue</button> : <button className="primary" onClick={listen}>{on ? 'Stop' : 'Try my voice'}</button>}
          {heard && enrolled === false && <button onClick={() => { setOn(false); setTraining(true) }}>Teach it my voice</button>}
          {!heard && !on && <button className="quiet" onClick={next}>Later</button>}
        </div>
      )}
      {!ready && <div className="go"><button className="quiet" onClick={next}>Continue without voice</button></div>}
      {ready && !heard && <Microphone settings={settings} save={save} run={run} />}
      {training && <Training onClose={() => { setTraining(false); reload() }} />}
    </>
  )
}

function AI(props: StepProps) {
  return (
    <>
      <span className="big-orb"><Orb large state="idle" listening={false} /></span>
      <h1 tabIndex={-1}><Fly text="Give it a brain" /></h1>
      <p className="under">Pick one. Change it any time.</p>
      <div className="plans"><Providers {...props} simple /></div>
      <div className="go"><button className="primary" onClick={props.next}>Continue</button></div>
    </>
  )
}

function Extension({ run, next }: StepProps) {
  return (
    <>
      <span className="big-orb"><Orb large state="executing" listening={false} /></span>
      <h1 tabIndex={-1}><Fly text="Faster in your browser" /></h1>
      <p className="under">Skyjet works without this too. With it, web pages go quicker.</p>
      <div className="card"><Extensions run={run} simple /></div>
      <div className="go"><button className="primary" onClick={next}>Continue</button></div>
    </>
  )
}

/** The keys are tried for real, and the orb comes up as it will every day. */
function Shortcut(props: StepProps) {
  const { settings, run, live, next } = props
  const [done, setDone] = useState(false)
  // Only the keys are tried here: nothing that is said may be carried out.
  useEffect(() => { if (live.listening) { setDone(true); run(call('set_listening', { on: false })) } }, [live.listening])
  return (
    <>
      <span className="big-orb"><Orb large state={done ? 'completed' : 'idle'} listening={false} />{done && <Burst />}</span>
      <h1 tabIndex={-1}><Fly text={done ? 'That is how you call it' : 'Press these keys'} /></h1>
      <div className="caps" data-done={done}><Keys keys={settings.listen_shortcut} /></div>
      <div className="card"><Shortcuts {...props} simple /></div>
      <div className="go"><button className="primary" onClick={next}>Continue</button></div>
    </>
  )
}

/** The real thing: this command is carried out. */
function Try({ run, live, next }: StepProps) {
  const st = useStatus()
  const [on, setOn] = useState(false)
  // Only what happens from here on counts.
  const [from] = useState(() => Math.max(0, ...live.messages.map((m) => m.id), ...live.steps.map((x) => x.id)))
  const turn = turns(live.messages.filter((m) => m.id > from), live.steps.filter((x) => x.id > from)).at(-1)
  const steps = turn?.items.flatMap((x) => ('steps' in x ? x.steps : [])) ?? []
  const busy = !RESTING.includes(live.state)
  // Windows cannot always confirm that a page has opened, and that is no failure.
  const done = !busy && steps.length > 0 && steps.every((x) => x.status === 'done' || x.status === 'unverified')
  const failed = !busy && !!turn && (live.state === 'failed' || steps.some((x) => x.status === 'failed'))
  const said = turn?.items.findLast((x) => 'message' in x)?.message.text
  const step = steps.at(-1)
  const ready = !!st?.voice.ready
  const listen = (go: boolean) => { setOn(go); run(call('set_listening', { on: go })) }
  useEffect(() => { if (on && !live.listening && live.state === 'idle') setOn(false) }, [live.listening, live.state])
  useEffect(() => { if (done && on) listen(false) }, [done])
  useEffect(() => () => { call('set_listening', { on: false }).catch(() => {}) }, [])
  return (
    <>
      <Hero on={on} live={live} label={on ? 'Stop listening' : 'Start listening'} disabled={!ready} onClick={() => listen(!on)} spoken={on && !!live.partial} party={done}
        title={done ? 'You are all set' : busy ? 'On it' : failed && !on ? 'That did not work' : on && live.partial ? `“${live.partial}”` : on ? 'Say “open YouTube”' : 'Now for real'}>
        {done ? 'That is all there is to it.' : step && (busy || failed) ? `${step.label}${failed ? `: ${STATUS[step.status]}` : ''}` : said && !on ? said : on ? 'Listening. This time it opens.' : ready ? 'Say “open YouTube”, and watch.' : 'Voice is not ready yet, so use the button.'}
      </Hero>
      {done ? (
        <>
          <Flood />
          <div className="go"><button className="primary" onClick={next}>Start using Skyjet</button></div>
        </>
      ) : !busy && (
        <div className="go">
          {ready && <button className="primary" onClick={() => listen(!on)}>{on ? 'Stop' : failed ? 'Try again' : 'Talk to Skyjet'}</button>}
          {!on && <button className={ready ? 'quiet' : 'primary'} onClick={() => run(call('submit', { text: 'open youtube' }))}>Open it without speaking</button>}
        </div>
      )}
    </>
  )
}
