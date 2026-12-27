import { useEffect, useState } from 'react'
import { call, type Diagnostics as Diag, type LogEntry, type MemoryItem, type Settings } from './ipc'
import { accelerator, ms, target } from './logic'
import { Confirm, Icon, ModelPicker, MODES, Segment, STATUS, Text, useSkyfall, type Run } from './shared'

type Props = { settings: Settings; save: (p: Partial<Settings>) => void; run: Run; setError: (e: string) => void }

const TABS = [['General', General], ['Voice', Voice], ['Privacy', Privacy], ['Memory', Memory], ['Diagnostics', Diagnostics]] as const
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
        {TABS.map(([n], i) => (
          <button key={n} id={`tab-${i}`} role="tab" aria-selected={i === tab} aria-controls="page" tabIndex={i === tab ? 0 : -1} onClick={() => setTab(i)}>{n}</button>
        ))}
      </div>
      <main id="page" className="page" role="tabpanel" aria-labelledby={`tab-${tab}`} key={name}>
        <h1>{name}</h1>
        {error && <p className="error" role="alert"><span>{error}</span><button className="quiet" aria-label="Dismiss" onClick={() => setError('')}><Icon name="close" /></button></p>}
        {s.settings && <Page settings={s.settings} save={save} run={run} setError={setError} />}
      </main>
    </div>
  )
}

/** Loads on mount; `reload` after a change. */
function useLoad<T>(run: Run, load: () => Promise<T>, key?: string) {
  const [data, setData] = useState<T | null>(null)
  const reload = () => run(load().then(setData))
  useEffect(() => {
    let current = true
    setData(null)
    run(load().then((d) => { if (current) setData(d) }))
    return () => { current = false }
  }, [key])
  return [data, reload] as const
}

const Field = ({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) => (
  <div className="field"><div><span>{label}</span>{hint && <small>{hint}</small>}</div><div className="row">{children}</div></div>
)

const Switch = ({ label, hint, checked, disabled, onChange }: { label: string; hint?: string; checked: boolean; disabled?: boolean; onChange: (v: boolean) => void }) => (
  <label className="field"><span className="text"><span>{label}</span>{hint && <small>{hint}</small>}</span><input type="checkbox" role="switch" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} /></label>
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

function Shortcut({ label, value, taken, onChange, setError }: { label: string; value: string; taken: string; onChange: (v: string) => void; setError: (e: string) => void }) {
  const [on, setOn] = useState(false)
  function key(e: React.KeyboardEvent) {
    if (!on || e.key === 'Tab') return
    e.preventDefault()
    if (e.key === 'Escape') return setOn(false)
    const next = accelerator(e.nativeEvent)
    if (!next) return
    setOn(false)
    if (next === taken) return setError(`${next} is already used by the other shortcut.`)
    onChange(next)
  }
  return (
    <Field label={label}>
      <button className="keys" aria-label={`${label}: ${value}. Change`} aria-pressed={on} onClick={() => setOn(true)} onKeyDown={key} onKeyUp={(e) => on && e.preventDefault()} onBlur={() => setOn(false)}>
        {on ? 'Press keys, Esc to cancel' : value.replace('Super', 'Win')}
      </button>
    </Field>
  )
}

function General({ settings, save, run, setError }: Props) {
  const [hasKey, reload] = useLoad(run, () => call('has_api_key'))
  const [key, setKey] = useState('')
  return (
    <>
      <section>
        <Field label="Theme"><Segment label="Theme" value={settings.theme} options={[['system', 'System'], ['light', 'Light'], ['dark', 'Dark']]} onChange={(theme) => save({ theme })} /></Field>
        <Field label="Mode" hint="Ask answers. Guide points at the screen. Execute acts. Workflow repeats saved steps."><Segment label="Mode" value={settings.mode} options={MODES} onChange={(mode) => save({ mode })} /></Field>
      </section>
      <section>
        <h2>Shortcuts</h2>
        <Shortcut label="Open Skyfall" value={settings.shortcut} taken={settings.stop_shortcut} onChange={(shortcut) => save({ shortcut })} setError={setError} />
        <Shortcut label="Stop everything" value={settings.stop_shortcut} taken={settings.shortcut} onChange={(stop_shortcut) => save({ stop_shortcut })} setError={setError} />
      </section>
      <section>
        <h2>Model</h2>
        <Field label="Model"><ModelPicker value={settings.model} onChange={(model) => save({ model })} /></Field>
        <Field label="Connect through"><Segment label="Connect through" value={settings.provider} options={[['claude_code', 'Claude Code'], ['api', 'API key']]} onChange={(provider) => save({ provider })} /></Field>
        {(settings.provider === 'api' || hasKey) && (
          <Field label="API key" hint="Kept in Windows Credential Manager.">
            {hasKey ? <><span>Saved</span><Confirm label="Remove key" ask="Remove the saved key?" action="Remove" onConfirm={() => run(call('clear_api_key')).then(reload)} /></> : (
              <form className="row" onSubmit={async (e) => { e.preventDefault(); if (await run(call('set_api_key', { key: key.trim() }))) { setKey(''); reload() } }}>
                <input type="password" aria-label="API key" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} />
                <button disabled={!key.trim()}>Save key</button>
              </form>
            )}
          </Field>
        )}
      </section>
    </>
  )
}

function Voice({ settings, save, run }: Props) {
  const v = settings.voice
  const voice = (p: Partial<Settings['voice']>) => save({ voice: { ...v, ...p } })
  const [devices] = useLoad(run, () => call('input_devices'))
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
        <Switch label="Listen when Skyfall opens" checked={settings.listen_on_open} disabled={!settings.voice_enabled} onChange={(listen_on_open) => save({ listen_on_open })} />
        <Field label="Microphone">
          <select aria-label="Microphone" value={v.input_device ?? ''} onChange={(e) => voice({ input_device: e.target.value || null })}>
            <option value="">Windows default</option>
            {v.input_device && !devices?.some((d) => d.id === v.input_device) && <option value={v.input_device}>{devices ? 'Disconnected microphone' : 'Loading'}</option>}
            {devices?.map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
          </select>
        </Field>
        <Slider label="Interruption sensitivity" min={0} max={1} low="Harder" high="Easier" value={v.sensitivity} onCommit={(sensitivity) => voice({ sensitivity })} />
        <Switch label="Second recognition pass" hint="Checks unclear speech with a larger model. Uses more memory." checked={v.secondary_enabled} onChange={(secondary_enabled) => voice({ secondary_enabled })} />
      </section>
      <section>
        <h2>Replies</h2>
        <Switch label="Speak replies" checked={settings.speak_replies} onChange={(speak_replies) => save({ speak_replies })} />
        <Slider label="Speaking rate" min={0.5} max={2} low="Slower" high="Faster" value={v.voice_rate} onCommit={(voice_rate) => voice({ voice_rate })} />
      </section>
      <section>
        <h2>Your voice profile</h2>
        {enrolled ? (
          <Field label="Voice profile saved" hint="Stored on this PC."><Confirm label="Delete profile" ask="Delete your voice profile?" action="Delete" onConfirm={async () => {
            if (await run(call('delete_voice'))) { if (v.verify_speaker) voice({ verify_speaker: false }); reload() }
          }} /></Field>
        ) : (
          <div className="consent">
            <p>Skyfall can learn to recognise your voice so that other people cannot give it commands. It records you speaking for a few seconds and makes a voice profile, which is biometric data about you. The profile stays on this PC, is used only to check who is speaking, and you can delete it here at any time. Everything else works without it.</p>
            <label><input type="checkbox" checked={agreed} disabled={recording} onChange={(e) => setAgreed(e.target.checked)} /> I agree to Skyfall making and storing a profile of my voice</label>
            <button disabled={!agreed || recording || enrolled === null} onClick={enroll}>Record my voice</button>
            <span role="status">{recording && 'Recording. Speak normally until this finishes.'}</span>
          </div>
        )}
        <Switch label="Only accept my voice" checked={v.verify_speaker && !!enrolled} disabled={!enrolled} onChange={(verify_speaker) => voice({ verify_speaker })} />
      </section>
    </>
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
      <section><Switch label="Screen capture" hint="Lets the model see the screen when a task needs it. When off, Skyfall works from window and control names only." checked={settings.screen_capture} onChange={(screen_capture) => save({ screen_capture })} /></section>
      <Apps label="Private apps" hint="Blacked out of every screenshot." apps={settings.private_apps} onChange={(private_apps) => save({ private_apps })} />
      <Apps label="Blocked apps" hint="Skyfall never acts in these." apps={settings.blocked_apps} onChange={(blocked_apps) => save({ blocked_apps })} />
      <section>
        <h2>Action log</h2>
        {log?.length ? (
          <>
            <div className="scroll" tabIndex={0} role="region" aria-label="Action log">
              <table>
                <thead><tr><th>Time</th><th>Action</th><th>Result</th><th>Asked by</th></tr></thead>
                <tbody>{log.map((l, i) => <tr key={i}><td>{new Date(l.at).toLocaleString([], { dateStyle: 'short', timeStyle: 'medium' })}</td><td>{l.label}</td><td>{STATUS[l.status] ?? l.status}</td><td>{l.origin}</td></tr>)}</tbody>
              </table>
            </div>
            <Confirm label="Clear log" ask="Clear the whole action log?" action="Clear" onConfirm={() => run(call('clear_log')).then(reload)} />
          </>
        ) : <p className="hint">{log ? 'No actions yet.' : 'Loading'}</p>}
      </section>
      <section>
        <h2>Memory</h2>
        <Field label="Wipe memory" hint="Deletes every alias, website, word, correction, preference and workflow.">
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
      <Segment label="Kind of memory" value={kind} options={KINDS.map(([k, n]) => [k, n])} onChange={(k) => { setKind(k); setKey(''); setValue('') }} />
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
        ) : <p className="hint">{!items ? 'Loading' : workflow ? 'No workflows yet. After a task finishes, choose “Save steps” in the panel.' : 'Nothing saved yet. Add the first one below.'}</p>}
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
  if (!d) return <p className="hint">Loading</p>
  const rows: [string, boolean, string][] = [
    ['Voice', d.voice.ready, d.voice.ready ? `Ready${d.voice.model ? `, ${d.voice.model}` : ''}` : d.voice.error ?? 'Not running'],
    ['Claude Code', d.claude.found, d.claude.found ? `Found${d.claude.version ? `, ${d.claude.version}` : ''}` : `Not found. Local commands still work. ${d.claude.error ?? ''}`],
    ['Stop shortcut', d.stop_shortcut_ok, d.stop_shortcut_ok ? `${settings.stop_shortcut} is active` : `${settings.stop_shortcut} is not working. Another app may use it. Choose a different one in General.`],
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
              return <tr key={m.name}><th scope="row">{m.name.replace(/_/g, ' ')}</th>{cell(m.p50_ms)}{cell(m.p95_ms)}{cell(m.p99_ms)}<td>{t ? `under ${t} ms` : 'none'}</td><td>{m.count}</td></tr>
            })}</tbody>
          </table>
        ) : <p className="hint">Nothing measured yet. Give Skyfall a command, then refresh.</p>}
      </section>
    </>
  )
}
