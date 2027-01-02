import { useEffect, useState } from 'react'
import { call, type Diagnostics as Diag, type Settings, type Which } from './ipc'
import { accelerator, ms, plain, target } from './logic'
import { Extensions } from './browser'
import { History, Memory, Usage } from './pages'
import { Providers } from './providers'
import { Models, useStatus } from './setup'
import { KEY_SAVED, MAC } from './icons'
import { Choice, Confirm, Dialog, Icon, Keys, MODES, type Run } from './shared'
import { LANGUAGES } from './lines'
import { Training } from './train'

export type Props = { settings: Settings; save: (p: Partial<Settings>) => void; run: Run }

/** The last column is what people may look for that the name does not say. */
const TABS = [
  ['General', General, 'settings', 'appearance theme dark light mode speed text box typing'],
  ['Voice', Voice, 'mic', 'microphone claps snaps my voice training sensitivity download language'],
  ['AI', Providers, 'ai', 'claude chatgpt gemini grok local model key account listening'],
  ['Usage', Usage, 'usage', 'plan limit allowance cost'],
  ['Extensions', Extensions, 'extension', 'browser chrome edge'],
  ['Shortcuts', Shortcuts, 'keyboard', 'keys hotkey emergency stop hold to talk'],
  ['Memory', Memory, 'memory', 'custom instructions aliases websites vocabulary rules learned mistakes start fresh wipe'],
  ['History', History, 'history', 'actions log clear'],
  ['Privacy', Privacy, 'lock', 'risky steps ask camera screen capture private blocked apps second look'],
  ['Advanced', Diagnostics, 'pulse', 'diagnostics response times monitors versions'],
] as const
export const SUBS: string[] = TABS.map(([n]) => n)

/** Settings, over Home. `error` is shown here because Home is behind it. */
export function SettingsWindow({ sub, error, onClose, ...props }: Props & { sub: string; error: React.ReactNode; onClose: () => void }) {
  const [at, setAt] = useState(sub)
  const [find, setFind] = useState('')
  const shown = TABS.filter(([n, , , words]) => `${n} ${words}`.toLowerCase().includes(find.trim().toLowerCase()))
  const tab = Math.max(0, shown.findIndex(([n]) => n === at))
  const [name, Page] = shown[tab] ?? []

  function keys(e: React.KeyboardEvent<HTMLElement>) {
    const next = { ArrowDown: tab + 1, ArrowUp: tab - 1, Home: 0, End: shown.length - 1 }[e.key]
    if (next === undefined) return
    e.preventDefault()
    const i = (next + shown.length) % shown.length
    setAt(shown[i]![0])
    ;(e.currentTarget.children[i] as HTMLElement).focus()
  }
  return (
    <Dialog title="Settings" className="prefs" onClose={onClose}>
      <div className="side">
        <input type="text" aria-label="Search settings" placeholder="Search" value={find} onChange={(e) => setFind(e.target.value)} />
        <div className="nav" role="tablist" aria-label="Settings" aria-orientation="vertical" onKeyDown={keys}>
          {shown.map(([n, , icon], i) => <button key={n} id={`tab-${n}`} role="tab" title={n} aria-selected={i === tab} aria-controls="panel" tabIndex={i === tab ? 0 : -1} onClick={() => setAt(n)}><Icon name={icon} />{n}</button>)}
        </div>
      </div>
      <div id="panel" className="pane" role="tabpanel" aria-labelledby={`tab-${name}`} key={name}>{Page ? <><h2 className="pane-title">{name}</h2>{error}<Page {...props} go={(page: string) => { setFind(''); setAt(page) }} /></> : <p className="lead">Nothing found.</p>}</div>
    </Dialog>
  )
}

/** What few people need, one line until it is opened. */
export const Fold = ({ label, hint, children }: { label: string; hint: string; children: React.ReactNode }) => (
  <details className="item fold"><summary className="field"><span className="text"><span>{label}</span><small>{hint}</small></span><Icon name="down" /></summary><div className="inside">{children}</div></details>
)

export function Risky({ settings, save }: Pick<Props, 'settings' | 'save'>) {
  return (
        <Field label="Before risky steps" hint={settings.allow_all ? <span className="bad">Dangerous: Skyjet sends, buys, deletes and installs without asking.</span> : settings.countdown ? 'Goes ahead after 5 to 15 seconds unless you say no.' : 'Waits for your yes.'}
          more={settings.allow_all ? 'If Skyjet mishears you, or a web page tricks the AI, nothing stops the step first. It also deletes for good, runs programs and, if you let it use the camera, takes pictures without asking, and the second look is off. A red dot on the orb reminds you. Blocked apps and password fields stay off limits, and the stop shortcut still works.' : settings.countdown ? 'This is for messages, closing windows, moving files and the Recycle Bin. Buying, deleting for good, installing and anything unclear still wait for your yes. Say no, press Deny or stop to prevent a step.' : undefined}>
          <Choice label="Before risky steps" value={settings.allow_all ? 'never' : settings.countdown ? 'count' : 'ask'} options={[['ask', 'Ask me'], ['count', 'Count down'], ['never', 'Never ask']]} onChange={(v) => save({ allow_all: v === 'never', countdown: v === 'count' })} />
        </Field>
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

export function Shortcuts({ settings, save, run }: Props) {
  const { shortcut, listen_shortcut, stop_shortcut, listen_mode } = settings
  const [active] = useLoad(run, () => call('shortcut_status'), [shortcut, listen_shortcut, stop_shortcut].join())
  const hold = listen_mode === 'hold'
  return (
    <>
      <p className="lead">These work in every app. Select one to change it.</p>
      <section>
        <Shortcut which="listen" label="Talk to Skyjet" hint={hold ? 'Hold while you speak.' : 'Press to start listening, press again to stop.'} value={listen_shortcut} active={active?.listen} onChange={(v) => save({ listen_shortcut: v })} />
        <Field label="How it works"><Choice label="How it works" value={listen_mode} options={[['toggle', 'Press on, press off'], ['hold', 'Hold to talk']]} onChange={(v) => save({ listen_mode: v })} /></Field>
        <Shortcut which="open" label="Show or hide Skyjet" hint="Shows the orb, or hides it." value={shortcut} active={active?.open} onChange={(v) => save({ shortcut: v })} />
        <Shortcut which="stop" label="Emergency stop" hint="Stops everything at once, even if Skyjet is stuck." value={stop_shortcut} active={active?.stop} onChange={(v) => save({ stop_shortcut: v })} />
      </section>
    </>
  )
}

function General({ settings, save }: Props) {
  return (
    <>
      <section>
        <Field label="Appearance"><Choice label="Appearance" value={settings.theme} options={[['system', 'System'], ['light', 'Light'], ['dark', 'Dark']]} onChange={(theme) => save({ theme })} /></Field>
        <Field label="Mode" hint={{ ask: 'Only answers you.', guide: 'Points at the screen, you do the clicking.', execute: 'Does it for you.' }[settings.mode]}><Choice label="Mode" value={settings.mode} options={MODES} onChange={(mode) => save({ mode })} /></Field>
        <Field label="Speed" hint={settings.pace === 'careful' ? 'Points at each button for a moment first, so you can stop it.' : undefined}><Choice label="Speed" value={settings.pace} options={[['fast', 'Fast'], ['careful', 'Careful']]} onChange={(pace) => save({ pace })} /></Field>
        <Switch label="Text box" hint="Type to Skyjet as well as talk." checked={settings.typing} onChange={(typing) => save({ typing })} />
      </section>
    </>
  )
}

export function Language({ settings: { voice: v }, save }: Pick<Props, 'settings' | 'save'>) {
  return <Field label="I speak"><Choice label="I speak" value={v.language} options={LANGUAGES} onChange={(language) => save({ voice: { ...v, language } })} /></Field>
}

export function Microphone({ settings: { voice: v }, save, run }: Props) {
  const [devices] = useLoad(run, () => call('input_devices'))
  return (
    <Field label="Microphone">
      <select aria-label="Microphone" value={v.input_device ?? ''} onChange={(e) => save({ voice: { ...v, input_device: e.target.value || null } })}>
        <option value="">{MAC ? 'Mac default' : 'Windows default'}</option>
        {v.input_device && !devices?.some((d) => d.id === v.input_device) && <option value={v.input_device}>{devices ? 'Disconnected microphone' : 'Loading'}</option>}
        {devices?.map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
      </select>
    </Field>
  )
}

function Voice({ settings, save, run }: Props) {
  const v = settings.voice
  const st = useStatus()
  const voice = (p: Partial<Settings['voice']>) => save({ voice: { ...v, ...p } })
  const [enrolled, reload] = useLoad(run, () => call('voice_enrolled'))
  const [training, setTraining] = useState(false)
  return (
    <>
      <section>
        <Switch label="Start with two claps or snaps" hint="Keeps the microphone on in the background." more={`${MAC ? 'macOS' : 'Windows'} shows the microphone as in use. Skyjet only checks how loud and sharp each sound is, on this PC, and saves nothing. A video or a noise can set it off.`} checked={v.snap} onChange={(snap) => voice({ snap })} />
        <Models />
        <Language settings={settings} save={save} />
        <Microphone settings={settings} save={save} run={run} />
        <Slider label="Interruption sensitivity" min={0} max={1} low="Harder" high="Easier" value={v.sensitivity} onCommit={(sensitivity) => voice({ sensitivity })} />
        {st?.second && !st.optional_bytes && <Switch label="Second recognition pass" hint="Checks unclear speech with another model." more="Uses about 100 MB more memory." checked={v.secondary_enabled} onChange={(secondary_enabled) => voice({ secondary_enabled })} />}
        <Field label="Your voice" hint={enrolled ? 'Skyjet knows your voice and ignores clearly different ones.' : 'Read a few lines so Skyjet can ignore other people.'}>
          {enrolled && <Confirm label="Delete" ask="Delete your voice profile?" action="Delete" onConfirm={async () => {
            if (await run(call('delete_voice'))) { if (v.verify_speaker) voice({ verify_speaker: false }); reload() }
          }} />}
          <button onClick={() => setTraining(true)}>{enrolled ? 'Teach again' : 'Teach my voice'}</button>
        </Field>
        <Switch label="Only accept my voice" hint="Ignores other voices, except for “stop”." more="With this on you can also approve steps by voice. It is strict, and may sometimes not know you either." checked={v.verify_speaker && !!enrolled} disabled={!enrolled} onChange={(verify_speaker) => voice({ verify_speaker })} />
      </section>
      {training && <Training language={v.language} onClose={() => { setTraining(false); reload() }} />}
    </>
  )
}

/** The key that Gemini listens with. */
export function ListeningKey({ run, onSaved }: Pick<Props, 'run'> & { onSaved: () => unknown }) {
  const [key, setKey] = useState('')
  const [busy, setBusy] = useState(false)
  async function submit(e: React.FormEvent) {
    e.preventDefault()
    setBusy(true)
    if (await run(call('set_api_key', { provider: 'listening', key: key.trim() }))) { setKey(''); await onSaved() }
    setBusy(false)
  }
  return (
    <form className="row gap" onSubmit={submit}>
      <input type="password" aria-label="Google Gemini API key" placeholder="Paste a Gemini API key" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} />
      <button className="primary" disabled={!key.trim() || busy}>{busy ? 'Checking' : 'Save key'}</button>
      <button type="button" className="link" onClick={() => run(call('open_page', { page: 'gemini_keys' }))}>Get a key</button>
    </form>
  )
}

/** Off by default: the only part of Skyjet that sends a voice away. */
export function CloudListening({ settings, save, run }: Props) {
  const [st, reload] = useLoad(run, () => call('listening_status'))
  const on = settings.cloud_listening && !!st?.key
  return (
    <Fold label="Listen with Google Gemini" hint={on ? 'On. Your voice is sent to Google.' : 'Off. Better when you mix languages.'}>
      <p className="hint">While this is on, <strong>your voice is sent to Google</strong> whenever Skyjet hears speech, with your own key.</p>
      <More title="Cost and privacy">With a free key it costs nothing, but Google may use what it hears to improve its products. With a paid key it does not, and it costs about 0.4 cents per spoken command, and up to a few dollars for an hour of people talking non-stop nearby. That is Google’s own information from December 2026. Gemini does quick things at once; bigger tasks still go to your chosen AI.</More>
      {!st ? <p className="hint">Checking</p> : !st.key ? <ListeningKey run={run} onSaved={reload} /> : (
        <>
          <Switch label="Listen with Gemini" hint="This PC listens along, so “stop” never waits." checked={on} onChange={(cloud_listening) => save({ cloud_listening })} />
          <Field label="Most it may cost per day" hint={`About $${st.used.toFixed(2)} today at paid prices. After the limit, speech stays on this PC.`}>
            <select aria-label="Most it may cost per day" value={settings.cloud_limit} onChange={(e) => save({ cloud_limit: Number(e.target.value) })}>
              {[0.25, 0.5, 1, 2, 0].map((x) => <option key={x} value={x}>{x ? `$${x.toFixed(2)}` : 'No limit'}</option>)}
            </select>
          </Field>
          {st.problem && <p className="why" role="alert"><Icon name="warning" />{st.problem}</p>}
          <p className="ok"><Icon name="check" />{KEY_SAVED}, used only for listening</p>
          <Confirm label="Remove key" ask="Remove the saved key?" action="Remove" onConfirm={() => { save({ cloud_listening: false }); run(call('disconnect', { provider: 'listening' })).then(reload) }} />
        </>
      )}
    </Fold>
  )
}

function Apps({ label, hint, apps, onChange }: { label: string; hint: string; apps: string[]; onChange: (a: string[]) => void }) {
  const [name, setName] = useState('')
  // The backend matches lower-case executable names without the extension.
  const clean = name.trim().toLowerCase().replace(/\.exe$/, '')
  return (
    <Fold label={label} hint={`${hint} ${apps.length === 1 ? '1 app' : `${apps.length} apps`}`}>
      <ul className="chips">{apps.map((a) => <li key={a}>{a}<button className="quiet" aria-label={`Remove ${a}`} onClick={() => onChange(apps.filter((x) => x !== a))}><Icon name="close" /></button></li>)}</ul>
      <form className="row" onSubmit={(e) => { e.preventDefault(); if (clean && !apps.includes(clean)) onChange([...apps, clean]); setName('') }}>
        <input type="text" aria-label={`Add to ${label.toLowerCase()}`} size={26} placeholder="App name, such as outlook" spellCheck={false} value={name} onChange={(e) => setName(e.target.value)} />
        <button disabled={!clean}>Add</button>
      </form>
    </Fold>
  )
}

function Privacy({ settings, save }: Props) {
  return (
    <>
      <section>
        <Risky settings={settings} save={save} />
        <Switch label="Second look" hint="A small AI checks that a risky step fits what you said." more="Used before the AI opens an address you did not name, puts words that are not yours into a web page, copies files or records the screen. If the step does not fit, Skyjet asks you. Such steps wait about a second. It uses the same provider and counts towards the same plan or key." checked={settings.second_look} onChange={(second_look) => save({ second_look })} />
        <Switch label="Screen capture" hint="Lets the AI see the screen when a task needs it." more="When off, Skyjet works from window and control names only." checked={settings.screen_capture} onChange={(screen_capture) => save({ screen_capture })} />
        <Switch label="Camera" hint="Takes one picture when you ask about something you hold up." more="Skyjet counts down first, and asks you in every task. The picture goes to the AI provider you selected. Skyjet saves nothing." checked={settings.camera} onChange={(camera) => save({ camera })} />
        <Apps label="Private apps" hint="Blacked out of every screenshot." apps={settings.private_apps} onChange={(private_apps) => save({ private_apps })} />
        <Apps label="Blocked apps" hint="Skyjet never acts in these." apps={settings.blocked_apps} onChange={(blocked_apps) => save({ blocked_apps })} />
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
        <Fold label="Response times" hint="How fast Skyjet reacted since it started.">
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
        ) : <p className="hint">Nothing measured yet. Give Skyjet a command, then refresh.</p>}
        </Fold>
      </section>
    </>
  )
}
