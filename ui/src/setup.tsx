import { useEffect, useRef, useState } from 'react'
import { flushSync } from 'react-dom'
import { play } from './sound'
import { call, onUiEvent, type Permission, type SetupStatus, type Settings } from './ipc'
import { MAC } from './icons'
import { RESTING, turns } from './logic'
import { Burst, Orb } from './orb'
import { Providers } from './providers'
import { Extensions } from './browser'
import { Language, ListeningKey, Microphone, useLoad, type Props } from './settings'
import { Dialog, Icon, Keys, STATUS, useSkyjet, type State } from './shared'
import { Training } from './train'

type StepProps = Props & { live: State; next: () => void }
/** What to set up, between a welcome and a first try. */
const STEPS = [['Welcome', Welcome], ...(MAC ? [['Permissions', Permissions] as const] : []), ['Listening', Listening], ['AI', AI], ['Extension', Extension], ['Try', Try]] as const
const DOTS = STEPS.slice(1, -1)
/** macOS starts Skyjet again in the middle of this step. */
const again = { get: () => { try { return localStorage.getItem('step') } catch { return null } }, set: (on: boolean) => { try { if (on) localStorage.setItem('step', 'Permissions'); else localStorage.removeItem('step') } catch { /* Then setup begins at the welcome. */ } } }
const wanted = new URLSearchParams(location.search).get('step') ?? (MAC ? again.get() : null)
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
        <ol className="dots" aria-label="Setup steps">{DOTS.map(([n], i) => <li key={n} data-on={i + 1 === at} aria-current={i + 1 === at ? 'step' : undefined}>{i + 1 < at ? <Icon name="check" /> : <span>{i + 1}</span>}{n}</li>)}</ol>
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

const NEEDS: [Permission, string, string, string][] = [
  ['microphone', 'Microphone', 'To hear you. Without it you can still type.', 'Press Allow when macOS asks, or switch on Skyjet in the list.'],
  ['accessibility', 'Accessibility', 'To click, type and stop when you press the stop keys. Without it Skyjet can only talk.', 'Switch on Skyjet in the list. macOS may ask for your password.'],
  ['screen', 'Screen Recording', 'To see what is on the screen when a task needs it. Without it Skyjet still uses most apps, but takes no pictures.', 'Switch on Skyjet in the list, then press Quit & Reopen. You come back to this page.'],
]

/** Only on a Mac. */
function Permissions({ run, next }: StepProps) {
  const [st, reload] = useLoad(run, () => call('permissions'))
  const [asked, setAsked] = useState<Permission | null>(null)
  useEffect(() => {
    again.set(true)
    const t = setInterval(reload, 1000)
    return () => { clearInterval(t); again.set(false) }
  }, [])
  const first = NEEDS.find(([n]) => st && !st[n])?.[0]
  return (
    <>
      <h1 tabIndex={-1}><Fly text={st && !first ? 'Your Mac is ready' : 'Let Skyjet in'} /></h1>
      <p className="under">macOS asks you about each of these. You can change them any time in System Settings, Privacy & Security.</p>
      <div className="card"><section className="ext needs">
        {NEEDS.map(([n, name, why, how], i) => (
          <div key={n} className={i ? 'row at' : 'row'}>
            <div className="text"><strong>{name}</strong><span className="quiet-text">{why}</span>{asked === n && !st?.[n] && <span role="status">{how}</span>}</div>
            {st?.[n]
              ? <span className="ok" role="status"><Icon name="check" />Allowed</span>
              : st && <button className={n === first ? 'primary' : ''} aria-label={`Allow ${name}`} onClick={() => { setAsked(n); run(call('ask_permission', { which: n })) }}>Allow</button>}
          </div>
        ))}
      </section></div>
      <div className="go"><button className={first ? '' : 'primary'} onClick={next}>{first ? 'Continue without' : 'Continue'}</button></div>
    </>
  )
}

const size = (bytes: number) => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`)

export function useStatus() {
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
        ? <>{more > 0 && <label className="tick"><input type="checkbox" checked={hindi} onChange={(e) => setHindi(e.target.checked)} />Also get the second model ({size(more)}), for unclear speech in your language.</label>}</>
        : <p>The second model is not downloaded. It helps with unclear speech in your language.</p>}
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

/** Who turns the voice into words. Gemini needs a key first, so choosing it asks for one. */
function Ears({ settings, save, run }: Props) {
  const [st, reload] = useLoad(run, () => call('listening_status'))
  const [asking, setAsking] = useState(false)
  const cloud = settings.cloud_listening && !!st?.key
  const use = (on: boolean) => save({ cloud_listening: on } satisfies Partial<Settings>)
  const ways: [string, string, boolean, () => void][] = [
    ['On this PC', 'Free, and works without the internet.', !cloud, () => use(false)],
    ['Google Gemini', 'Better when you mix languages. Your voice goes to Google.', cloud, () => (st?.key ? use(true) : setAsking(true))],
  ]
  return (
    <div className="plans">
      {ways.map(([name, what, on, pick]) => (
        <section key={name} data-on={on} aria-label={name}>
          <h2>{name}</h2><p>{what}</p>
          <div className="row">{on ? <span className="ok"><Icon name="check" />In use</span> : <button aria-label={`Use ${name}`} onClick={pick}>Use this</button>}</div>
        </section>
      ))}
      {asking && (
        <Dialog title="Listen with Gemini" className="ai" onClose={() => setAsking(false)}>
          <p>Get a free key from Google, then paste it here.</p>
          <ListeningKey run={run} onSaved={async () => { use(true); await reload(); setAsking(false) }} />
        </Dialog>
      )}
    </div>
  )
}

/** A practice run: what is heard is only shown here. */
function Listening({ settings, save, run, live, next }: StepProps) {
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
        title={heard ? `“${heard}”` : on ? 'Say “open YouTube”' : 'How should it listen?'}>
        {heard ? <><Icon name="check" /> Loud and clear</> : on ? 'Just practice. Nothing opens yet.' : ready ? 'Pick one. Change it any time.' : missing ? 'It needs one download first.' : st?.voice.error ?? 'Getting ready to listen'}
      </Hero>
      {!on && !heard && <Ears settings={settings} save={save} run={run} />}
      <Models />
      {ready && (
        <div className="go">
          {heard ? <button className="primary" onClick={next}>Continue</button> : <button className="primary" onClick={listen}>{on ? 'Stop' : 'Try my voice'}</button>}
          {heard && enrolled === false && <button onClick={() => { setOn(false); setTraining(true) }}>Teach it my voice</button>}
          {!heard && !on && <button className="quiet" onClick={next}>Later</button>}
        </div>
      )}
      {!ready && <div className="go"><button className="quiet" onClick={next}>Continue without voice</button></div>}
      {ready && !heard && <div className="pair"><Language settings={settings} save={save} /><Microphone settings={settings} save={save} run={run} /></div>}
      {training && <Training language={settings.voice.language} onClose={() => { setTraining(false); reload() }} />}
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
      <div className="card"><Extensions run={run} simple /></div>
      <div className="go"><button className="primary" onClick={next}>Continue</button></div>
    </>
  )
}

/** The real thing: this command is carried out. */
function Try({ settings, run, live, next }: StepProps) {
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
  // The keys work here as they will every day.
  useEffect(() => { if (live.listening) setOn(true) }, [live.listening])
  useEffect(() => { if (on && !live.listening && live.state === 'idle') setOn(false) }, [live.listening, live.state])
  useEffect(() => { if (done && on) listen(false) }, [done])
  useEffect(() => () => { call('set_listening', { on: false }).catch(() => {}) }, [])
  return (
    <>
      <Hero on={on} live={live} label={on ? 'Stop listening' : 'Start listening'} disabled={!ready} onClick={() => listen(!on)} spoken={on && !!live.partial} party={done}
        title={done ? 'You are all set' : busy ? 'On it' : failed && !on ? 'That did not work' : on && live.partial ? `“${live.partial}”` : on ? 'Say “open YouTube”' : 'Now for real'}>
        {done ? 'That is all there is to it.' : step && (busy || failed) ? `${step.label}${failed ? `: ${STATUS[step.status]}` : ''}` : said && !on ? said : on ? 'Listening. This time it opens.' : ready ? 'Press these keys in any app, and say “open YouTube”.' : 'Voice is not ready yet, so use the button.'}
      </Hero>
      {done ? (
        <>
          <Flood />
          <div className="go"><button className="primary" onClick={next}>Start using Skyjet</button></div>
        </>
      ) : !busy && (
        <>
        {ready && !on && <div className="caps"><Keys keys={settings.listen_shortcut} /></div>}
        <div className="go">
          {ready && <button className="primary" onClick={() => listen(!on)}>{on ? 'Stop' : failed ? 'Try again' : 'Talk to Skyjet'}</button>}
          {!on && <button className={ready ? 'quiet' : 'primary'} onClick={() => run(call('submit', { text: 'open youtube' }))}>Open it without speaking</button>}
        </div>
        </>
      )}
    </>
  )
}
