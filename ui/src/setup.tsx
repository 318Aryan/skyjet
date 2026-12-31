import { useEffect, useRef, useState } from 'react'
import { flushSync } from 'react-dom'
import { call, type SetupStatus } from './ipc'
import { RESTING, turns } from './logic'
import { Orb } from './orb'
import { Providers } from './providers'
import { Microphone, useLoad, type Props } from './settings'
import { Icon, Keys, STATUS, useSkyjet, type State } from './shared'
import { Training } from './train'

type StepProps = Props & { live: State; next: () => void }
const STEPS = [['Welcome', Welcome], ['Voice', Voice], ['AI', AI], ['Try', Try]] as const
const wanted = new URLSearchParams(location.search).get('step')

export function Setup() {
  const { s, save, run, error, setError } = useSkyjet()
  const [at, setAt] = useState(Math.max(0, STEPS.findIndex(([n]) => n === wanted)))
  const [name, Page] = STEPS[at]!
  const page = useRef<HTMLElement>(null)
  const finish = () => run(call('finish_setup'))
  // The orb of one step glides to its place in the next.
  const go = (i: number) => {
    const turn = () => { setError(''); setAt(i) }
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) turn()
    else document.startViewTransition(() => flushSync(turn))
  }
  // A screen reader hears the new step, and Tab starts from its top.
  useEffect(() => page.current?.querySelector('h1')?.focus(), [at])
  return (
    <div className="setup" data-step={name}>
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

function Welcome({ next }: StepProps) {
  return (
    <>
      <h1 tabIndex={-1}>Say it. Skyjet does it.</h1>
      <div className="wishes" aria-hidden="true">{WISHES.map((w, i) => <p key={w} style={{ animationDelay: `${i * 3}s` }}>“{w}”</p>)}</div>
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
const Hero = ({ on, live, label, disabled, onClick, title, children }: { on: boolean; live: State; label: string; disabled: boolean; onClick: () => void; title: string; children: React.ReactNode }) => (
  <>
    <button className="big-orb" aria-label={label} aria-pressed={on} disabled={disabled} onClick={onClick}><Orb large state={live.state === 'listening' ? 'idle' : live.state} listening={on} /></button>
    <h1 tabIndex={-1}>{title}</h1>
    <p className="under" role="status">{children}</p>
  </>
)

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
      <Hero on={on} live={live} label={on ? 'Stop the microphone' : 'Try the microphone'} disabled={!ready} onClick={listen}
        title={heard ? `“${heard}”` : missing ? 'First, its ears' : on ? 'Say “open YouTube”' : 'Can it hear you?'}>
        {heard ? <><Icon name="check" /> Loud and clear</> : on ? 'Just practice. Nothing opens yet.' : ready ? (settings.cloud_listening ? 'No recording is kept. Google Gemini helps to listen, so your voice goes to Google.' : 'Your voice becomes text on this PC, and no recording is kept.') : missing ? 'One download. Then your voice works without the internet.' : st?.voice.error ?? 'Getting ready to listen'}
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
  const { allow_all, countdown } = props.settings
  return (
    <>
      <span className="big-orb"><Orb large state="idle" listening={false} /></span>
      <h1 tabIndex={-1}>Give it a brain</h1>
      <p className="under">For bigger jobs. Pick one; you can change it any time.</p>
      <div className="plans"><Providers {...props} simple /></div>
      <div className="go"><button className="primary" onClick={props.next}>Continue</button></div>
      <p className="hint">For a task, the AI gets your words, the text in your windows and sometimes a picture of the screen. It can make mistakes.{!allow_all && !countdown && ' Skyjet asks you before it sends, buys or deletes.'}</p>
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
  useEffect(() => { if (on && !live.listening && live.state === 'idle') setOn(false) }, [live.listening, live.state])
  useEffect(() => { if (done && on) listen(false) }, [done])
  useEffect(() => () => { call('set_listening', { on: false }).catch(() => {}) }, [])
  return (
    <>
      <Hero on={on} live={live} label={on ? 'Stop listening' : 'Start listening'} disabled={!ready} onClick={() => listen(!on)}
        title={done ? 'You are all set' : busy ? 'On it' : failed && !on ? 'That did not work' : on && live.partial ? `“${live.partial}”` : on ? 'Say “open YouTube”' : 'Now for real'}>
        {done ? 'That is all there is to it.' : step && (busy || failed) ? `${step.label}${failed ? `: ${STATUS[step.status]}` : ''}` : said && !on ? said : on ? 'Listening. This time it opens.' : ready ? 'Say “open YouTube”, and watch.' : 'Voice is not ready yet, so use the button.'}
      </Hero>
      {done ? (
        <>
          <dl className="keys-recap">
            <div><dt>Talk, from any app</dt><dd><Keys keys={settings.listen_shortcut} /></dd></div>
            <div><dt>Stop everything</dt><dd><Keys keys={settings.stop_shortcut} /></dd></div>
          </dl>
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
