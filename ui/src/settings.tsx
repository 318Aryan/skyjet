import { useEffect, useState } from 'react'
import { call, type Diagnostics as Diag, type LogEntry, type MemoryItem, type Settings, type Which } from './ipc'
import { accelerator, ms, plain, target } from './logic'
import { Providers } from './providers'
import { Models } from './setup'
import { Choice, Confirm, Icon, Keys, MODES, STATUS, Text, useSkyfall, type Run } from './shared'

export type Props = { settings: Settings; save: (p: Partial<Settings>) => void; run: Run }

const TABS = [['General', General, 'settings'], ['AI providers', Providers, 'ai'], ['Shortcuts', Shortcuts, 'keyboard'], ['Voice', Voice, 'mic'], ['Privacy', Privacy, 'lock'], ['Memory', Memory, 'memory'], ['Diagnostics', Diagnostics, 'pulse']] as const
const wanted = new URLSearchParams(location.search).get('tab')

export function SettingsWindow() {
  const { s, save, run, error, setError } = useSkyfall()
  const [tab, setTab] = useState(Math.max(0, TABS.findIndex(([n]) => n === wanted)))
  const [name, Page] = TABS[tab]!

  function keys(e: React.KeyboardEvent<HTMLElement>) {
    const next = { ArrowDown: tab + 1, ArrowUp: tab - 1, Home: 0, End: TABS.length - 1 }[e.key]
    if (next === undefined) return
    e.preventDefault()
    const i = (next + TABS.length) % TABS.length
    setTab(i)
    ;(e.currentTarget.children[i] as HTMLElement).focus()
  }
  return (
    <div className="settings">
      <div className="tabs" role="tablist" aria-orientation="vertical" aria-label="Settings" onKeyDown={keys}>
        {TABS.map(([n, , icon], i) => (
          <button key={n} id={`tab-${i}`} role="tab" aria-selected={i === tab} aria-controls="page" tabIndex={i === tab ? 0 : -1} onClick={() => setTab(i)}><Icon name={icon} />{n}</button>
        ))}
      </div>
      <main id="page" className="page" role="tabpanel" aria-labelledby={`tab-${tab}`} key={name}>
        <h1>{name}</h1>
        {error && <p className="error" role="alert"><span>{error}</span><button className="quiet" aria-label="Dismiss" onClick={() => setError('')}><Icon name="close" /></button></p>}
        {s.settings && <Page settings={s.settings} save={save} run={run} />}
      </main>
    </div>
  )
}

/** Loads on mount; `reload` after a change. */
export function useLoad<T>(run: Run, load: () => Promise<T>, key?: string) {
  const [data, setData] = useState<T | null>(null)
  const reload = () => run(load().then(setData), true)
  useEffect(() => {
    let current = true
    setData(null)
    run(load().then((d) => { if (current) setData(d) }), true)
    return () => { current = false }
  }, [key])
  return [data, reload] as const
}

/** What not everybody needs to read. */
export const More = ({ title = 'Learn more', children }: { title?: string; children: React.ReactNode }) => <details className="more"><summary>{title}</summary><p>{children}</p></details>

export const Field = ({ label, hint, more, children }: { label: string; hint?: React.ReactNode; more?: string; children: React.ReactNode }) => (
  <div className="item"><div className="field"><div><span>{label}</span>{hint && <small>{hint}</small>}</div><div className="row">{children}</div></div>{more && <More>{more}</More>}</div>
)

export const Switch = ({ label, hint, more, checked, disabled, onChange }: { label: string; hint?: string; more?: string; checked: boolean; disabled?: boolean; onChange: (v: boolean) => void }) => (
  <div className="item">
    <label className="field"><span className="text"><span>{label}</span>{hint && <small>{hint}</small>}</span><input type="checkbox" role="switch" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} /></label>
    {more && <More>{more}</More>}
  </div>
)

function Slider({ label, value, min, max, low, high, onCommit }: { label: string; value: number; min: number; max: number; low: string; high: string; onCommit: (v: number) => void }) {
  const [draft, setDraft] = useState(value)
  useEffect(() => setDraft(value), [value])
  const commit = () => { if (draft !== value) onCommit(draft) }
  return (
    <Field label={label}>
      <small>{low}</small>
      <input type="range" aria-label={`${label}, from ${low} to ${high}`} min={min} max={max} step={0.05} value={draft} onChange={(e) => setDraft(Number(e.target.value))} onPointerUp={commit} onKeyUp={commit} onBlur={commit} />
      <small>{high}</small>
    </Field>
  )
}

export function Shortcut({ label, hint, which, value, active, onChange }: { label: string; hint: string; which: Which; value: string; active?: boolean; onChange: (v: string) => void }) {
  const [on, setOn] = useState(false)
  const [why, setWhy] = useState('')
  async function key(e: React.KeyboardEvent) {
    if (!on || e.key === 'Tab') return
    e.preventDefault()
    if (e.key === 'Escape') return setOn(false)
    const next = accelerator(e.nativeEvent)
    if (!next) return
    setOn(false)
    setWhy('')
    try { await call('check_shortcut', { which, keys: next }) } catch (x) { return setWhy(plain(String(x))) }
    if (next !== value) onChange(next)
  }
  const problem = why || (active === false ? 'Not active, because another app is using it. Choose different keys.' : '')
  return (
    <div className="item field">
      <div><span>{label}</span><small>{hint}</small></div>
      <button className="keys" aria-label={`${label}: ${plain(value)}. Change`} aria-pressed={on} aria-describedby={problem ? `why-${which}` : undefined} onClick={() => { setWhy(''); setOn(true) }} onKeyDown={key} onKeyUp={(e) => on && e.preventDefault()} onBlur={() => setOn(false)}>
        {on ? 'Press the new keys' : <Keys keys={value} />}
      </button>
      {problem && <p className="why" id={`why-${which}`} role="alert"><Icon name="warning" />{problem}</p>}
    </div>
  )
}

function Shortcuts({ settings, save, run }: Props) {
  const { shortcut, listen_shortcut, stop_shortcut, listen_mode } = settings
  const [active] = useLoad(run, () => call('shortcut_status'), [shortcut, listen_shortcut, stop_shortcut].join())
  const hold = listen_mode === 'hold'
  return (
    <>
      <p className="lead">These work in every app. Select one to change it.</p>
      <section>
        <Shortcut which="listen" label="Talk to Skyfall" hint={hold ? 'Hold while you speak.' : 'Press to start listening, press again to stop.'} value={listen_shortcut} active={active?.listen} onChange={(v) => save({ listen_shortcut: v })} />
        <Field label="How it works"><Choice label="How it works" value={listen_mode} options={[['toggle', 'Press on, press off'], ['hold', 'Hold to talk']]} onChange={(v) => save({ listen_mode: v })} /></Field>
        <Shortcut which="open" label="Show or hide Skyfall" hint="Shows the orb, or hides it." value={shortcut} active={active?.open} onChange={(v) => save({ shortcut: v })} />
        <Shortcut which="stop" label="Emergency stop" hint="Stops everything at once, even if Skyfall is stuck." value={stop_shortcut} active={active?.stop} onChange={(v) => save({ stop_shortcut: v })} />
      </section>
    </>
  )
}

function General({ settings, save, run }: Props) {
  return (
    <>
      <section>
        <Field label="Appearance"><Choice label="Appearance" value={settings.theme} options={[['system', 'System'], ['light', 'Light'], ['dark', 'Dark']]} onChange={(theme) => save({ theme })} /></Field>
        <Field label="Mode" hint={{ ask: 'Only answers you.', guide: 'Points at the screen, you do the clicking.', execute: 'Does it for you.', workflow: 'Repeats steps you saved.' }[settings.mode]}><Choice label="Mode" value={settings.mode} options={MODES} onChange={(mode) => save({ mode })} /></Field>
        <Field label="Speed" hint={settings.pace === 'careful' ? 'Points at each button for a moment first, so you can stop it.' : undefined}><Choice label="Speed" value={settings.pace} options={[['fast', 'Fast'], ['careful', 'Careful']]} onChange={(pace) => save({ pace })} /></Field>
        <Field label="Open apps" hint={settings.open_apps === 'start' ? 'Types the name into the Start menu, so you can watch.' : 'Opens them at once.'}><Choice label="Open apps" value={settings.open_apps} options={[['start', 'Through Start'], ['direct', 'Directly']]} onChange={(open_apps) => save({ open_apps })} /></Field>
        <Switch label="Text box" hint="Type to Skyfall as well as talk." checked={settings.typing} onChange={(typing) => save({ typing })} />
        <Switch label="Show what I say" hint="Your words appear below the orb while you speak." checked={settings.captions} onChange={(captions) => save({ captions })} />
        <Field label="New conversation" hint="Forgets what you talked about so far."><button onClick={() => run(call('new_conversation'))}>Start new</button></Field>
        <Field label="Setup" hint="Go through voice, AI and shortcuts again."><button onClick={() => run(call('open_setup'))}>Open</button></Field>
      </section>
      <Instructions value={settings.instructions} onCommit={(instructions) => save({ instructions })} />
    </>
  )
}

/** Saved when the field is left, because every change starts the AI anew. */
function Instructions({ value, onCommit }: { value: string; onCommit: (v: string) => void }) {
  const [draft, setDraft] = useState(value)
  useEffect(() => setDraft(value), [value])
  return (
    <section>
      <h2 id="own">Custom instructions</h2>
      <p className="hint" id="own-hint">Your AI gets these with every task.</p>
      <textarea aria-labelledby="own" aria-describedby="own-hint" rows={4} maxLength={2000} placeholder="Write emails in a casual tone" value={draft} onChange={(e) => setDraft(e.target.value)} onBlur={() => { if (draft.trim() !== value) onCommit(draft.trim()) }} />
    </section>
  )
}

export function Microphone({ settings: { voice: v }, save, run }: Props) {
  const [devices] = useLoad(run, () => call('input_devices'))
  return (
    <Field label="Microphone">
      <select aria-label="Microphone" value={v.input_device ?? ''} onChange={(e) => save({ voice: { ...v, input_device: e.target.value || null } })}>
        <option value="">Windows default</option>
        {v.input_device && !devices?.some((d) => d.id === v.input_device) && <option value={v.input_device}>{devices ? 'Disconnected microphone' : 'Loading'}</option>}
        {devices?.map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
      </select>
    </Field>
  )
}

function Voice({ settings, save, run }: Props) {
  const v = settings.voice
  const voice = (p: Partial<Settings['voice']>) => save({ voice: { ...v, ...p } })
  const [enrolled, reload] = useLoad(run, () => call('voice_enrolled'))
  const [agreed, setAgreed] = useState(false)
  const [recording, setRecording] = useState(false)
  async function enroll() {
    setRecording(true)
    await run(call('enroll_voice'))
    setRecording(false)
    setAgreed(false)
    reload()
  }
  return (
    <>
      <section>
        <Switch label="Voice commands" checked={settings.voice_enabled} onChange={(voice_enabled) => save({ voice_enabled })} />
        <Switch label="Listen when Skyfall opens" checked={settings.listen_when_shown} disabled={!settings.voice_enabled} onChange={(listen_when_shown) => save({ listen_when_shown })} />
        <Switch label="Start with two claps or snaps" hint="Keeps the microphone on in the background." more="Windows shows the microphone as in use. Skyfall only checks how loud and sharp each sound is, on this PC, and saves nothing. A video or a noise can set it off." checked={v.snap} disabled={!settings.voice_enabled} onChange={(snap) => voice({ snap })} />
        <Models />
        <Microphone settings={settings} save={save} run={run} />
        <Slider label="Interruption sensitivity" min={0} max={1} low="Harder" high="Easier" value={v.sensitivity} onCommit={(sensitivity) => voice({ sensitivity })} />
        <Switch label="Second recognition pass" hint="Checks unclear speech with a larger model." more="Uses about 700 MB more memory until five minutes after it was last needed." checked={v.secondary_enabled} onChange={(secondary_enabled) => voice({ secondary_enabled })} />
      </section>
      <CloudListening settings={settings} save={save} run={run} />
      <section>
        <h2>Voice profile</h2>
        {enrolled ? (
          <Field label="Voice profile saved" hint="Stored on this PC."><Confirm label="Delete profile" ask="Delete your voice profile?" action="Delete" onConfirm={async () => {
            if (await run(call('delete_voice'))) { if (v.verify_speaker) voice({ verify_speaker: false }); reload() }
          }} /></Field>
        ) : (
          <div className="consent">
            <p>Skyfall can learn to recognise your voice so that other people cannot give it commands. It records you speaking for a few seconds and makes a voice profile, which is biometric data about you. The profile stays on this PC, is used only to check who is speaking, and you can delete it here at any time. Everything else works without it.</p>
            <label className="tick"><input type="checkbox" checked={agreed} disabled={recording} onChange={(e) => setAgreed(e.target.checked)} /> I agree to Skyfall making and storing a profile of my voice</label>
            <button className="primary" disabled={!agreed || recording || enrolled === null} onClick={enroll}>Record my voice</button>
            <span role="status">{recording && 'Recording. Speak normally until this finishes.'}</span>
          </div>
        )}
        <Switch label="Only accept my voice" hint="Ignores other voices, except for “stop”." more="With this on you can also approve steps by voice. It is strict, and may sometimes not know you either." checked={v.verify_speaker && !!enrolled} disabled={!enrolled} onChange={(verify_speaker) => voice({ verify_speaker })} />
      </section>
    </>
  )
}

/** Off by default: the only part of Skyfall that sends a voice away. */
function CloudListening({ settings, save, run }: Props) {
  const [st, reload] = useLoad(run, () => call('listening_status'))
  const [key, setKey] = useState('')
  const [busy, setBusy] = useState(false)
  async function submit(e: React.FormEvent) {
    e.preventDefault()
    setBusy(true)
    if (await run(call('set_api_key', { provider: 'listening', key: key.trim() }))) { setKey(''); await reload() }
    setBusy(false)
  }
  const on = settings.cloud_listening && !!st?.key
  return (
    <section>
      <h2>Listening with Google Gemini</h2>
      <p className="hint">Best for Hindi and Hinglish. While this is on, <strong>your voice is sent to Google</strong> whenever Skyfall hears speech, with your own key.</p>
      <More title="Cost and privacy">With a free key it costs nothing, but Google may use what it hears to improve its products. With a paid key it does not, and it costs about 0.4 cents per spoken command, and up to a few dollars for an hour of people talking non-stop nearby. That is Google’s own information from December 2026. Gemini does quick things at once; bigger tasks still go to your chosen AI.</More>
      {!st ? <p className="hint">Checking</p> : !st.key ? (
        <form className="row gap" onSubmit={submit}>
          <input type="password" aria-label="Google Gemini API key" placeholder="Paste a Gemini API key" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} />
          <button className="primary" disabled={!key.trim() || busy}>{busy ? 'Checking' : 'Save key'}</button>
          <button type="button" className="link" onClick={() => run(call('open_page', { page: 'gemini_keys' }))}>Get a key</button>
        </form>
      ) : (
        <>
          <Switch label="Listen with Gemini" hint="This PC listens along, so “stop” never waits." checked={on} disabled={!settings.voice_enabled} onChange={(cloud_listening) => save({ cloud_listening })} />
          <Field label="Most it may cost per day" hint={`About $${st.used.toFixed(2)} today at paid prices. After the limit, speech stays on this PC.`}>
            <select aria-label="Most it may cost per day" value={settings.cloud_limit} onChange={(e) => save({ cloud_limit: Number(e.target.value) })}>
              {[0.25, 0.5, 1, 2, 0].map((x) => <option key={x} value={x}>{x ? `$${x.toFixed(2)}` : 'No limit'}</option>)}
            </select>
          </Field>
          {st.problem && <p className="why" role="alert"><Icon name="warning" />{st.problem}</p>}
          <p className="ok"><Icon name="check" />Key saved in Windows Credential Manager, used only for listening</p>
          <Confirm label="Remove key" ask="Remove the saved key?" action="Remove" onConfirm={() => { save({ cloud_listening: false }); run(call('disconnect', { provider: 'listening' })).then(reload) }} />
        </>
      )}
    </section>
  )
}

function Apps({ label, hint, apps, onChange }: { label: string; hint: string; apps: string[]; onChange: (a: string[]) => void }) {
  const [name, setName] = useState('')
  // The backend matches lower-case executable names without the extension.
  const clean = name.trim().toLowerCase().replace(/\.exe$/, '')
  return (
    <section>
      <h2>{label}</h2>
      <p className="hint">{hint}</p>
      <ul className="chips">{apps.map((a) => <li key={a}>{a}<button className="quiet" aria-label={`Remove ${a}`} onClick={() => onChange(apps.filter((x) => x !== a))}><Icon name="close" /></button></li>)}</ul>
      <form className="row" onSubmit={(e) => { e.preventDefault(); if (clean && !apps.includes(clean)) onChange([...apps, clean]); setName('') }}>
        <input type="text" aria-label={`Add to ${label.toLowerCase()}`} size={26} placeholder="App name, such as outlook" spellCheck={false} value={name} onChange={(e) => setName(e.target.value)} />
        <button disabled={!clean}>Add</button>
      </form>
    </section>
  )
}

function Privacy({ settings, save, run }: Props) {
  const [log, reload] = useLoad<LogEntry[]>(run, () => call('actions_log', { limit: 200 }))
  const [wiped, setWiped] = useState(false)
  return (
    <>
      <section>
        <Field label="Before risky steps" hint={settings.allow_all ? <span className="bad">Dangerous: Skyfall sends, buys, deletes and installs without asking.</span> : settings.countdown ? 'Goes ahead after 5 to 15 seconds unless you say no.' : 'Waits for your yes.'}
          more={settings.allow_all ? 'If Skyfall mishears you, or a web page tricks the AI, nothing stops the step first. It also deletes for good, runs programs and, if you let it use the camera, takes pictures without asking, and the second look is off. A red dot on the orb reminds you. Blocked apps and password fields stay off limits, and the stop shortcut still works.' : settings.countdown ? 'This is for messages, closing windows, moving files and the Recycle Bin. Buying, deleting for good, installing and anything unclear still wait for your yes. Say no, press Deny or stop to prevent a step.' : undefined}>
          <Choice label="Before risky steps" value={settings.allow_all ? 'never' : settings.countdown ? 'count' : 'ask'} options={[['ask', 'Ask me'], ['count', 'Count down'], ['never', 'Never ask']]} onChange={(v) => save({ allow_all: v === 'never', countdown: v === 'count' })} />
        </Field>
        <Switch label="Second look" hint="A small AI checks that a risky step fits what you said." more="Used before the AI opens an address you did not name, puts words that are not yours into a web page, copies files or records the screen. If the step does not fit, Skyfall asks you. Such steps wait about a second. It uses the same provider and counts towards the same plan or key." checked={settings.second_look} onChange={(second_look) => save({ second_look })} />
        <Switch label="Screen capture" hint="Lets the AI see the screen when a task needs it." more="When off, Skyfall works from window and control names only." checked={settings.screen_capture} onChange={(screen_capture) => save({ screen_capture })} />
        <Switch label="Camera" hint="Takes one picture when you ask about something you hold up." more="Skyfall counts down first, and asks you in every task. The picture goes to the AI provider you selected (Anthropic or OpenAI). Skyfall saves nothing." checked={settings.camera} onChange={(camera) => save({ camera })} />
      </section>
      <Apps label="Private apps" hint="Blacked out of every screenshot." apps={settings.private_apps} onChange={(private_apps) => save({ private_apps })} />
      <Apps label="Blocked apps" hint="Skyfall never acts in these." apps={settings.blocked_apps} onChange={(blocked_apps) => save({ blocked_apps })} />
      <section>
        <h2>Action log</h2>
        {log?.length ? (
          <>
            <div className="scroll" tabIndex={0} role="region" aria-label="Action log">
              <table>
                <thead><tr><th>Time</th><th>Action</th><th>Result</th><th>Asked by</th></tr></thead>
                <tbody>{log.map((l, i) => <tr key={i}><td>{new Date(l.at).toLocaleString([], { dateStyle: 'short', timeStyle: 'medium' })}</td><td>{l.label}</td><td>{STATUS[l.status] ?? l.status}</td><td>{l.origin === 'claude' ? 'Claude' : l.origin === 'user' || l.origin === 'voice' ? 'You' : l.origin}</td></tr>)}</tbody>
              </table>
            </div>
            <Confirm label="Clear log" ask="Clear the whole action log?" action="Clear" onConfirm={() => run(call('clear_log')).then(reload)} />
          </>
        ) : <p className="hint">{log ? 'No actions yet.' : 'Loading'}</p>}
      </section>
      <section>
        <Field label="Wipe memory" hint="Deletes everything Skyfall remembers, your past requests and the action log.">
          {wiped ? <span role="status">Memory wiped</span> : <Confirm label="Wipe memory" ask="Delete all of it? This cannot be undone." action="Wipe" onConfirm={() => run(call('memory_wipe')).then(setWiped)} />}
        </Field>
      </section>
    </>
  )
}

const KINDS: [string, string, string, string][] = [
  ['alias', 'Aliases', 'When I say', 'I mean'],
  ['website', 'Websites', 'Name', 'Address'],
  ['vocabulary', 'Vocabulary', 'Word', 'Sounds like'],
  ['correction', 'Corrections', 'Heard', 'Should be'],
  ['preference', 'Preferences', 'Name', 'Value'],
  ['workflow', 'Workflows', 'Name', ''],
  ['rule', 'Rules', 'When I say', 'Do this'],
]

function Memory({ run }: Props) {
  const [kind, setKind] = useState('alias')
  const [items, reload] = useLoad<MemoryItem[]>(run, () => call('memory_list', { kind }), kind)
  const [key, setKey] = useState('')
  const [value, setValue] = useState('')
  const [, title, keyName, valueName] = KINDS.find(([k]) => k === kind)!
  const workflow = kind === 'workflow'

  async function edit(old: MemoryItem, next: Partial<MemoryItem>) {
    await run((async () => {
      const id = await call('memory_put', { kind, key: next.key ?? old.key, value: next.value ?? old.value })
      if (id !== old.id) await call('memory_delete', { id: old.id })
    })())
    reload()
  }
  return (
    <>
      <Field label="Show"><Choice label="Kind of memory" value={kind} options={KINDS.map(([k, n]) => [k, n])} onChange={(k) => { setKind(k); setKey(''); setValue('') }} /></Field>
      <section>
        {items?.length ? (
          <table className="memory" aria-label={title}>
            <thead><tr><th>{keyName}</th>{!workflow && <th>{valueName}</th>}<th><span className="sr">Actions</span></th></tr></thead>
            <tbody>{items.map((m) => (
              <tr key={m.id}>
                {workflow ? <td>{m.key}</td> : <>
                  <td><Text aria-label={`${keyName}, ${m.key}`} value={m.key} onCommit={(k) => edit(m, { key: k })} /></td>
                  <td><Text aria-label={`${valueName}, ${m.key}`} value={m.value} onCommit={(v) => edit(m, { value: v })} /></td>
                </>}
                <td><div className="row">
                  {workflow && <button onClick={() => run(call('run_workflow', { name: m.key }))}>Run</button>}
                  <Confirm label={`Delete ${m.key}`} ask="Delete?" action="Delete" onConfirm={() => run(call('memory_delete', { id: m.id })).then(reload)}><Icon name="remove" /></Confirm>
                </div></td>
              </tr>
            ))}</tbody>
          </table>
        ) : <p className="hint">{!items ? 'Loading' : workflow ? 'No workflows yet.' : 'Nothing saved yet. Add the first one below.'}</p>}
        {workflow && (
          <form className="row add" onSubmit={async (e) => { e.preventDefault(); if (await run(call('save_workflow', { name: key.trim() }))) { setKey(''); reload() } }}>
            <input type="text" aria-label="Name for the last task" placeholder="Name for the last task" value={key} onChange={(e) => setKey(e.target.value)} />
            <button disabled={!key.trim()}>Save its steps</button>
          </form>
        )}
        {!workflow && (
          <form className="row add" onSubmit={async (e) => { e.preventDefault(); if (await run(call('memory_put', { kind, key: key.trim(), value: value.trim() }))) { setKey(''); setValue(''); reload() } }}>
            <input type="text" aria-label={keyName} placeholder={keyName} value={key} onChange={(e) => setKey(e.target.value)} />
            <input type="text" aria-label={valueName} placeholder={valueName} value={value} onChange={(e) => setValue(e.target.value)} />
            <button disabled={!key.trim() || !value.trim()}>Add</button>
          </form>
        )}
      </section>
    </>
  )
}

function Diagnostics({ settings, run }: Props) {
  const [d, reload] = useLoad<Diag>(run, () => call('diagnostics'))
  const [active] = useLoad(run, () => call('shortcut_status'))
  if (!d) return <p className="hint">Loading</p>
  const rows: [string, boolean, string][] = [
    ['Voice', d.voice.ready, d.voice.ready ? `Ready${d.voice.model ? `, ${d.voice.model}` : ''}` : d.voice.error ?? 'Not running'],
    ['Claude Code', d.claude.found, d.claude.found ? `Found${d.claude.version ? `, ${d.claude.version}` : ''}` : `Not found. Local commands still work. ${d.claude.error ?? ''}`],
    ['Codex', !!d.codex, d.codex ? `Found, ${d.codex}` : 'Not found. Only needed for ChatGPT.'],
    ...([['Talk shortcut', 'listen', settings.listen_shortcut], ['Show shortcut', 'open', settings.shortcut], ['Emergency stop', 'stop', settings.stop_shortcut]] as const).filter(() => active).map(([name, id, keys]): [string, boolean, string] =>
      [name, active![id], active![id] ? `${plain(keys)} is active` : `${plain(keys)} is not active, because another app is using it. Choose a different one in Shortcuts.`]),
  ]
  return (
    <>
      <section>
        <dl>
          {rows.map(([name, ok, text]) => <div key={name}><dt>{name}</dt><dd className={ok ? '' : 'bad'}>{text}</dd></div>)}
          {d.voice.ready && d.voice.error && <div><dt>Voice warning</dt><dd className="bad">{d.voice.error}</dd></div>}
          {d.claude.found && d.claude.error && <div><dt>Claude Code warning</dt><dd className="bad">{d.claude.error}</dd></div>}
          <div><dt>Usage</dt><dd>{d.cpu_percent.toFixed(1)}% CPU, {Math.round(d.memory_mb)} MB memory</dd></div>
          {d.monitors.map((m) => <div key={m.index}><dt>Monitor {m.index}</dt><dd>{m.rect.w} × {m.rect.h} at {Math.round(m.scale * 100)}%, origin {m.rect.x}, {m.rect.y}{m.primary && ', primary'}</dd></div>)}
        </dl>
        <button onClick={reload}>Refresh</button>
      </section>
      <section>
        <h2>Response times</h2>
        {d.metrics.length ? (
          <table className="metrics">
            <thead><tr><th>Measure</th><th>P50</th><th>P95</th><th>P99</th><th>Target</th><th>Samples</th></tr></thead>
            <tbody>{d.metrics.map((m) => {
              const t = target(m.name)
              const over = (n: number) => t !== null && n >= t
              const cell = (n: number) => <td className={over(n) ? 'bad' : ''}>{ms(n)}{over(n) && <span className="sr"> over target</span>}</td>
              return <tr key={m.name}><th scope="row">{m.name.replace(/[_.]/g, ' ')}</th>{cell(m.p50_ms)}{cell(m.p95_ms)}{cell(m.p99_ms)}<td>{t ? `under ${t} ms` : 'none'}</td><td>{m.count}</td></tr>
            })}</tbody>
          </table>
        ) : <p className="hint">Nothing measured yet. Give Skyfall a command, then refresh.</p>}
      </section>
    </>
  )
}
