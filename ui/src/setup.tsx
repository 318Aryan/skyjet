import { useEffect, useRef, useState } from 'react'
import { call, type SetupStatus } from './ipc'
import { turns } from './logic'
import { Orb } from './orb'
import { Providers } from './providers'
import { Microphone, Risky, type Props } from './settings'
import { Icon, Keys, STATUS, useSkyfall, type State } from './shared'

type StepProps = Props & { live: State }
const STEPS = [['Voice', Voice], ['AI', AI], ['Try', Try]] as const
const wanted = new URLSearchParams(location.search).get('step')

export function Setup() {
  const { s, save, run, error, setError } = useSkyfall()
  const [at, setAt] = useState(Math.max(0, STEPS.findIndex(([n]) => n === wanted)))
  const [name, Page] = STEPS[at]!
  const last = at === STEPS.length - 1
  const page = useRef<HTMLElement>(null)
  const go = (i: number) => { setError(''); setAt(i) }
  // A screen reader hears the new step, and Tab starts from its top.
  useEffect(() => page.current?.querySelector('h1')?.focus(), [at])
  return (
    <div className="setup">
      <ol className="dots" aria-label="Setup steps">{STEPS.map(([n], i) => <li key={n} data-on={i <= at} aria-current={i === at ? 'step' : undefined}><span className="sr">{`Step ${i + 1} of ${STEPS.length}`}</span></li>)}</ol>
      <main className="page" key={name} ref={page}>
        {error && <p className="error" role="alert"><span>{error}</span></p>}
        {s.settings && <Page settings={s.settings} save={save} run={run} live={s} />}
      </main>
      <footer className="steps-foot">
        {at > 0 ? <button onClick={() => go(at - 1)}>Back</button> : <button className="quiet" onClick={() => run(call('finish_setup'))}>Skip setup</button>}
        <span className="spacer" />
        <button className="primary" onClick={() => (last ? run(call('finish_setup')) : go(at + 1))}>{last ? 'Start using Skyfall' : 'Continue'}</button>
      </footer>
    </div>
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

const Hero = ({ on, live, label, disabled, onClick, title, children }: { on: boolean; live: State; label: string; disabled: boolean; onClick: () => void; title: string; children: React.ReactNode }) => (
  <section className="hero">
    <button className="big-orb" aria-label={label} aria-pressed={on} disabled={disabled} onClick={onClick}><Orb large state={live.state === 'listening' ? 'idle' : live.state} listening={on} /></button>
    <h1 tabIndex={-1}>{title}</h1>
    {children}
  </section>
)

/** A practice run: what is heard is only shown here. */
function Voice({ settings, save, run, live }: StepProps) {
  const st = useStatus()
  const ready = !!st?.voice.ready
  const [on, setOn] = useState(false)
  const [heard, setHeard] = useState('')
  useEffect(() => {
    if (!on) return
    run(call('rehearse', { on: true }))
    return () => { call('rehearse', { on: false }).catch(() => {}) }
  }, [on, settings.voice.input_device])
  useEffect(() => { if (on && live.partial) setHeard(live.partial) }, [on, live.partial])
  return (
    <>
      <Hero on={on} live={live} label={on ? 'Stop the microphone' : 'Try the microphone'} disabled={!ready} title={heard ? `“${heard}”` : st?.required_bytes || st?.download.active ? 'Let Skyfall hear you' : 'Say “open YouTube”'} onClick={() => { setHeard(''); setOn(!on) }}>
        <p className="quiet-text" role="status">{heard ? <><Icon name="check" /> Skyfall can hear you</> : on ? 'Listening. This is practice, so nothing opens yet.' : ready ? 'Click the orb, then speak. This is practice, so nothing opens yet.' : st?.required_bytes || st?.download.active ? 'This needs one download. Then your voice works without the internet.' : st?.voice.error ?? 'Getting ready to listen'}</p>
      </Hero>
      <section>
        <Models />
        {ready && <Microphone settings={settings} save={save} run={run} />}
        <p className="hint after">Your voice becomes text on this PC and is never saved. It leaves the PC only if you switch on listening with Google Gemini.</p>
      </section>
    </>
  )
}

function AI(props: StepProps) {
  return (
    <>
      <section className="hero"><h1 tabIndex={-1}>Connect an AI for bigger tasks</h1><p className="quiet-text">Opening apps and other quick commands work without one.</p></section>
      <Providers {...props} simple />
      <section>
        <Risky settings={props.settings} save={props.save} />
        <p className="hint after">For a task, the AI gets your words, the text in your windows and sometimes a picture of the screen. It can make mistakes, so watch it when something matters.</p>
      </section>
    </>
  )
}

/** The real thing: this command is carried out. */
function Try({ settings, run, live }: StepProps) {
  const st = useStatus()
  const [on, setOn] = useState(false)
  // Only what happens from here on counts.
  const [from] = useState(() => Math.max(0, ...live.messages.map((m) => m.id), ...live.steps.map((x) => x.id)))
  const turn = turns(live.messages.filter((m) => m.id > from), live.steps.filter((x) => x.id > from)).at(-1)
  const steps = turn?.items.flatMap((x) => ('steps' in x ? x.steps : [])) ?? []
  const busy = !['idle', 'listening', 'completed', 'failed', 'cancelled'].includes(live.state)
  // Windows cannot always confirm that a page has opened, and that is no failure.
  const done = !busy && steps.length > 0 && steps.every((x) => x.status === 'done' || x.status === 'unverified')
  const failed = !busy && !!turn && (live.state === 'failed' || steps.some((x) => x.status === 'failed'))
  const said = turn?.items.findLast((x) => 'message' in x)?.message.text
  const ready = !!st?.voice.ready && settings.voice_enabled
  const listen = (go: boolean) => { setOn(go); run(call('set_listening', { on: go })) }
  useEffect(() => { if (on && !live.listening && live.state === 'idle') setOn(false) }, [live.listening, live.state])
  useEffect(() => { if (done && on) listen(false) }, [done])
  useEffect(() => () => { call('set_listening', { on: false }).catch(() => {}) }, [])
  return (
    <>
      <Hero on={on} live={live} label={on ? 'Stop listening' : 'Start listening'} disabled={!ready} title={done ? 'That is all there is to it' : busy ? 'Working' : failed && !on ? 'That did not work' : on && live.partial ? `“${live.partial}”` : 'Now for real: “open YouTube”'} onClick={() => listen(!on)}>
        <p className="quiet-text" role="status">{done ? 'Say it, and Skyfall does it.' : on ? 'Listening' : ready ? failed ? 'Click the orb to try again, or go on and try later.' : 'Click the orb and say it. This time it opens.' : 'Voice is not ready yet, so use the button.'}</p>
      </Hero>
      {!done && !on && !busy && <p className="center"><button className={ready ? undefined : 'primary'} onClick={() => run(call('submit', { text: 'open youtube' }))}>Do it without speaking</button></p>}
      {turn && <ul className="actions">{steps.map((x) => <li key={x.id}>{x.status === 'done' && <Icon name="check" />}<span>{x.label}</span><span className={x.status === 'failed' ? 'bad' : 'quiet-text'}>{x.status === 'done' ? '' : STATUS[x.status]}</span></li>)}</ul>}
      {said && !done && <p className="center quiet-text" role="status">{said}</p>}
      <section className="keys-recap">
        <p>Talk from any app <Keys keys={settings.listen_shortcut} /></p>
        <p>Stop everything at once <Keys keys={settings.stop_shortcut} /></p>
        <p className="hint">Skyfall stays next to the clock. Right-click its icon for Home, Settings or to quit.</p>
      </section>
    </>
  )
}
