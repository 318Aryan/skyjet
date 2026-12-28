import { useEffect, useRef, useState } from 'react'
import { call, onUiEvent, type ClaudeStatus, type SetupStatus } from './ipc'
import { Field, Microphone, Shortcut, Switch, useLoad, type Props } from './settings'
import { Icon, Keys, Segment, useSkyfall } from './shared'

const STEPS = [['Welcome', Welcome], ['Claude', Claude], ['Voice', Voice], ['Shortcuts', Shortcuts], ['Ready', Ready]] as const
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

const TITLES = { Welcome: 'Tell your PC what to do', Claude: 'Connect Claude', Voice: 'Set up your voice', Shortcuts: 'Reach Skyfall from any app', Ready: 'You are ready' }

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
          <tr><th scope="row">Longer tasks<small>Several steps, or reading the screen</small></th><td>Claude, over the internet. It gets your words, window text and sometimes a screenshot</td><td>Claude Code, with an API key or a paid Claude plan</td></tr>
        </tbody>
      </table>
      <p className="hint">Skyfall asks you before it sends, buys, or permanently deletes anything. It can make mistakes, so watch it when something matters.</p>
    </>
  )
}

function Claude({ settings, save, run }: Props) {
  const [c, setC] = useState<ClaudeStatus | null>(null)
  const [hasKey, reload] = useLoad(run, () => call('has_api_key'))
  const [key, setKey] = useState('')
  const [checking, setChecking] = useState(false)
  const api = settings.provider === 'api'
  const waiting = !c?.version || (!api && !c.sign_in.signed_in)
  useEffect(() => {
    let current = true
    const look = () => call('claude_status').then((x) => { if (current) setC(x) }, () => {})
    look()
    // Installing and signing in happen in another window, so keep looking until they are done.
    const t = waiting ? setInterval(look, 4000) : undefined
    return () => { current = false; clearInterval(t) }
  }, [waiting])

  const plan = c?.sign_in.plan
  return (
    <>
      <p className="lead">Claude handles tasks with several steps. You can skip this: everyday commands work without it.</p>
      <section>
        <h2>1. Claude Code</h2>
        {!c ? <p className="hint">Looking for Claude Code</p> : c.version ? <p className="ok"><Icon name="check" />Installed, version {c.version.split(' ')[0]}</p> : (
          <>
            <p>Skyfall talks to Claude through Claude Code, a free program made by Anthropic. It is not installed yet.</p>
            <div className="row gap"><button className="primary" onClick={() => run(call('install_claude'))}>Install Claude Code</button><button className="link" onClick={() => run(call('open_page', { page: 'install' }))}>Install it yourself</button></div>
            <p className="hint" role="status">A window opens and shows the progress. This page updates when it is finished.</p>
          </>
        )}
      </section>
      <section>
        <h2>2. How you pay for Claude</h2>
        <div className="choices" role="radiogroup" aria-label="How you pay for Claude">
          <label><input type="radio" name="pay" checked={api} onChange={() => save({ provider: 'api' })} /><span><b>API key</b><small>Pay Anthropic for what you use. This is what Anthropic recommends for apps like Skyfall.</small></span></label>
          <label><input type="radio" name="pay" checked={!api} onChange={() => save({ provider: 'claude_code' })} /><span><b>My Claude Code sign-in</b><small>Uses the account you signed in to Claude Code with. The free Claude plan does not include Claude Code.</small></span></label>
        </div>
        {api ? hasKey ? <p className="ok"><Icon name="check" />Your key is saved in Windows Credential Manager. You can remove it in Settings.</p> : (
          <>
            <form className="row gap" onSubmit={async (e) => { e.preventDefault(); setChecking(true); if (await run(call('set_api_key', { key: key.trim() }))) { setKey(''); reload() } setChecking(false) }}>
              <input type="password" aria-label="API key" placeholder="sk-ant-…" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} />
              <button disabled={!key.trim() || checking}>{checking ? 'Checking' : 'Save key'}</button>
              <button type="button" className="link" onClick={() => run(call('open_page', { page: 'keys' }))}>Get a key</button>
            </form>
            <p className="hint">Max, Ultra and Team plans include monthly API credits you can use here. The key is checked with Anthropic and kept in Windows Credential Manager.</p>
          </>
        ) : (
          <>
            {c?.version && (c.sign_in.signed_in
              ? <p className="ok"><Icon name="check" />Signed in{plan ? ` with a ${plan[0]!.toUpperCase()}${plan.slice(1)} plan` : ''}</p>
              : <><div className="row gap"><button onClick={() => run(call('claude_sign_in'))}>Open Claude Code to sign in</button></div><p className="hint" role="status">Sign in inside Claude Code’s own window. Skyfall never sees your password, and this page updates when you are done.</p></>)}
            <p className="hint">Anthropic says this sign-in is for ordinary use of Claude Code and its own apps, and that other apps should use an API key. Read <button className="link" onClick={() => run(call('open_page', { page: 'terms' }))}>the terms</button> and decide if this fits you.</p>
          </>
        )}
      </section>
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
        <Switch label="Speak replies" checked={settings.speak_replies} onChange={(speak_replies) => save({ speak_replies })} />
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
  const [c] = useLoad(run, () => call('claude_status'))
  const [hasKey] = useLoad(run, () => call('has_api_key'))
  const claude = !!c?.version && (settings.provider === 'api' ? !!hasKey : !!c.sign_in.signed_in)
  const rows: [boolean, string, string][] = [
    [true, 'Everyday commands work', ''],
    [!!st && !st.required_bytes, 'Voice is set up', st?.download.active ? 'Voice is still downloading. You can start, and it switches on by itself.' : 'Voice is off until you download its models in the Voice step'],
    [claude, 'Claude is connected', 'Claude is not connected, so longer tasks will not work yet'],
  ]
  return (
    <>
      {st && c && hasKey !== null && <ul className="checks">{rows.map(([ok, yes, no]) => <li key={yes} className={ok ? 'ok' : 'todo'}><Icon name={ok ? 'check' : 'info'} />{ok ? yes : no}</li>)}</ul>}
      <section>
        <h2>Try one of these</h2>
        <ul className="tries"><li>“Open Calculator”</li><li>“Volume thirty”</li><li>“Open Notepad and type hello”</li>{claude && <li>“What is on my screen?”</li>}</ul>
      </section>
      <section className="keys-recap">
        <p>Talk <Keys keys={settings.listen_shortcut} /></p><p>Stop everything <Keys keys={settings.stop_shortcut} /></p>
        <p className="hint">Skyfall stays in the tray next to the clock. Right-click its icon to quit.</p>
      </section>
    </>
  )
}
