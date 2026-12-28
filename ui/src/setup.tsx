import { useEffect, useRef, useState } from 'react'
import { call, onUiEvent, type SetupStatus } from './ipc'
import { Providers } from './providers'
import { Field, Microphone, Shortcut, Switch, useLoad, type Props } from './settings'
import { Icon, Keys, Segment, useSkyfall } from './shared'

const STEPS = [['Welcome', Welcome], ['AI', Providers], ['Voice', Voice], ['Shortcuts', Shortcuts], ['Ready', Ready]] as const
const wanted = new URLSearchParams(location.search).get('step')

export function Setup() {
  const { s, save, run, error, setError } = useSkyfall()
  const [at, setAt] = useState(Math.max(0, STEPS.findIndex(([n]) => n === wanted)))
  const [name, Page] = STEPS[at]!
  const heading = useRef<HTMLHeadingElement>(null)
  const last = at === STEPS.length - 1
  const go = (i: number) => { setError(''); setAt(i) }
  // A screen reader hears the new step, and Tab starts from its top.
  useEffect(() => heading.current?.focus(), [at])
  return (
    <div className="settings setup">
      <nav className="tabs" aria-label="Setup steps">
        {STEPS.map(([n], i) => (
          <button key={n} aria-current={i === at ? 'step' : undefined} onClick={() => go(i)}>
            <span className="num">{i < at ? <Icon name="check" /> : i + 1}</span>{n}{i < at && <span className="sr"> (done)</span>}
          </button>
        ))}
      </nav>
      <div className="stage">
        <main className="page" key={name}>
          <h1 ref={heading} tabIndex={-1}>{TITLES[name]}</h1>
          {error && <p className="error" role="alert"><span>{error}</span></p>}
          {s.settings && <Page settings={s.settings} save={save} run={run} />}
        </main>
        <footer className="steps-foot">
          {!last && <button className="quiet" onClick={() => run(call('finish_setup'))}>Skip setup</button>}
          <span className="spacer" />
          {at > 0 && <button onClick={() => go(at - 1)}>Back</button>}
          <button className="primary" onClick={() => (last ? run(call('finish_setup')) : go(at + 1))}>{last ? 'Start using Skyfall' : 'Continue'}</button>
        </footer>
      </div>
    </div>
  )
}

const TITLES = { Welcome: 'Tell your PC what to do', AI: 'Connect an AI for bigger tasks', Voice: 'Set up your voice', Shortcuts: 'Reach Skyfall from any app', Ready: 'You are ready' }

function Welcome(_: Props) {
  return (
    <>
      <p className="lead">Say or type what you want, and Skyfall does it in your real apps. Setup takes a few minutes, and you can change everything later.</p>
      <table className="where">
        <thead><tr><th>What it does</th><th>Where it runs</th><th>What it needs</th></tr></thead>
        <tbody>
          <tr><th scope="row">Everyday commands<small>Open apps, volume, windows, files</small></th><td>On this PC</td><td>Nothing. Works offline and is free</td></tr>
          <tr><th scope="row">Understanding your voice</th><td>On this PC. Audio is never saved or sent</td><td>One free download</td></tr>
          <tr><th scope="row">Spoken replies</th><td>On this PC, with a Windows voice</td><td>Nothing</td></tr>
          <tr><th scope="row">Longer tasks<small>Several steps, or reading the screen</small></th><td>Claude or ChatGPT, over the internet. It gets your words, window text and sometimes a screenshot</td><td>A Claude or ChatGPT plan, or an API key</td></tr>
        </tbody>
      </table>
      <p className="hint">Skyfall asks you before it sends, buys, or permanently deletes anything. It can make mistakes, so watch it when something matters.</p>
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
        ? <><p>Skyfall needs its speech model once. After that, voice works without the internet.</p>{more > 0 && <label className="tick"><input type="checkbox" checked={hindi} onChange={(e) => setHindi(e.target.checked)} />Also get the Hindi and Hinglish model ({size(more)}). It helps with unclear speech too, and uses about 700 MB more memory.</label>}</>
        : <p>The Hindi and Hinglish model is not downloaded. It also helps with unclear speech.</p>}
      <div className="row gap"><button className="primary" onClick={() => call('download_models', { optional: need ? hindi : true })}>Download {size(need + (need && !hindi ? 0 : more))}</button></div>
      {d.error && <p className="why" role="alert"><Icon name="warning" />{d.error}</p>}
    </div>
  )
}

function Voice({ settings, save, run }: Props) {
  const st = useStatus()
  const ready = !!st?.voice.ready
  return (
    <>
      <p className="lead">Your voice is turned into text on this PC. You can also just type.</p>
      <section><Models />{ready && <p className="ok"><Icon name="check" />The voice models are ready</p>}{st && !ready && !st.required_bytes && !st.download.active && <p className={st.voice.error ? 'why' : 'hint'} role="status">{st.voice.error ?? 'Starting the voice models'}</p>}</section>
      <section>
        <Microphone settings={settings} save={save} run={run} />
        {ready && <Try run={run} device={settings.voice.input_device} />}
        <Switch label="Listen as soon as the bar opens" hint="Off, Skyfall listens only when you press the microphone button or the talk keys. While it listens, talk nearby can be taken as a request." checked={settings.listen_on_open} onChange={(listen_on_open) => save({ listen_on_open })} />
        <Switch label="Speak answers" hint="Finished tasks stay silent." checked={settings.speak_replies} onChange={(speak_replies) => save({ speak_replies })} />
      </section>
    </>
  )
}

/** Tries the microphone. What is heard is only shown here. */
function Try({ run, device }: { run: Props['run']; device: string | null }) {
  const [on, setOn] = useState(false)
  const [heard, setHeard] = useState('')
  const meter = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    if (!on) return
    let off = () => {}
    let dead = false
    setHeard('')
    run(call('rehearse', { on: true }))
    onUiEvent((e) => {
      if (e.type === 'level') meter.current?.style.setProperty('scale', `${Math.min(1, Math.max(0.02, (e.rms - 0.3) * 2))} 1`)
      if (e.type === 'partial' && e.text) setHeard(e.text)
    }).then((un) => (dead ? un() : (off = un)))
    return () => { dead = true; off(); call('rehearse', { on: false }).catch(() => {}) }
  }, [on, device])
  return (
    <div className="try">
      <button aria-pressed={on} className="round mic" aria-label={on ? 'Stop the microphone test' : 'Test the microphone'} onClick={() => setOn(!on)}><Icon name="mic" /></button>
      <div><p role="status">{!on ? 'Test your microphone' : heard || 'Say “open Calculator”'}</p><span className="meter" aria-hidden="true"><span ref={meter} /></span><small>Nothing you say here is carried out.</small></div>
    </div>
  )
}

function Shortcuts({ settings, save, run }: Props) {
  const { shortcut, listen_shortcut, stop_shortcut, listen_mode } = settings
  const [active] = useLoad(run, () => call('shortcut_status'), [shortcut, listen_shortcut, stop_shortcut].join())
  return (
    <>
      <p className="lead">Keep these, or select one and press the keys you prefer.</p>
      <section>
        <Shortcut which="listen" label="Talk to Skyfall" hint={listen_mode === 'hold' ? 'Hold while you speak.' : 'Press to start listening, press again to stop.'} value={listen_shortcut} active={active?.listen} onChange={(v) => save({ listen_shortcut: v })} />
        <Field label="How it works"><Segment label="How it works" value={listen_mode} options={[['toggle', 'Press on, press off'], ['hold', 'Hold to talk']]} onChange={(v) => save({ listen_mode: v })} /></Field>
        <Shortcut which="open" label="Show or hide the bar" hint="Ready for typing." value={shortcut} active={active?.open} onChange={(v) => save({ shortcut: v })} />
        <Shortcut which="stop" label="Emergency stop" hint="Stops everything at once, even if Skyfall is stuck. Remember this one." value={stop_shortcut} active={active?.stop} onChange={(v) => save({ stop_shortcut: v })} />
      </section>
    </>
  )
}

function Ready({ settings, run }: Props) {
  const [st] = useLoad(run, () => call('setup_status'))
  const [p] = useLoad(run, () => call('provider_status', { provider: settings.provider }))
  const ai = !!p?.connected && p.installed
  const rows: [boolean, string, string][] = [
    [true, 'Everyday commands work', ''],
    [!!st && !st.required_bytes, 'Voice is set up', st?.download.active ? 'Voice is still downloading. You can start, and it switches on by itself.' : 'Voice is off until you download its models in the Voice step'],
    [ai, 'AI is connected', 'No AI is connected, so longer tasks will not work yet'],
  ]
  return (
    <>
      {st && p && <ul className="checks">{rows.map(([ok, yes, no]) => <li key={yes} className={ok ? 'ok' : 'todo'}><Icon name={ok ? 'check' : 'info'} />{ok ? yes : no}</li>)}</ul>}
      <section>
        <h2>Try one of these</h2>
        <ul className="tries"><li>“Open Calculator”</li><li>“Volume thirty”</li><li>“Open Notepad and type hello”</li>{ai && <li>“What is on my screen?”</li>}</ul>
      </section>
      <section className="keys-recap">
        <p>Talk <Keys keys={settings.listen_shortcut} /></p><p>Stop everything <Keys keys={settings.stop_shortcut} /></p>
        <p className="hint">Skyfall stays in the tray next to the clock. Right-click its icon to quit.</p>
      </section>
    </>
  )
}
