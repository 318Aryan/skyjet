import { useEffect, useState } from 'react'
import { call, type LogEntry, type MemoryItem, type TaskState } from './ipc'
import { RESTING, days } from './logic'
import { Orb } from './orb'
import { AiUsage, NAMES, useStatus } from './providers'
import { Field, SettingsWindow, SUBS, useLoad, type Props } from './settings'
import { Choice, Confirm, Icon, Keys, STATUS, Text, useSkyjet, type State } from './shared'

/** A page, or a tab of the settings, which open over the page. */
type Place = { page: string } | { sub: string }
type PageProps = Props & { live: State; go: (p: Place) => void }

const PAGES = [['Usage', Usage, 'usage'], ['History', History, 'history'], ['Memory', Memory, 'memory']] as const
/** The list is read again when a task has ended. */
const live = (state: TaskState) => (RESTING.includes(state) ? 'done' : 'busy')
const wanted = new URLSearchParams(location.search).get('tab') ?? 'Home'

export function HomeWindow() {
  const { s, save, run, error, setError } = useSkyjet()
  const [at, setAt] = useState(wanted)
  const [sub, setSub] = useState(SUBS.includes(wanted) ? wanted : '')
  const [name, Page] = PAGES.find(([n]) => n === at) ?? (['Home', Home] as const)
  const [log] = useLoad<LogEntry[]>(run, () => call('actions_log', { limit: 12 }), live(s.state))
  const [fresh, setFresh] = useState(false)
  async function anew() {
    go({ page: 'Home' })
    if (!(await run(call('new_conversation')))) return
    setFresh(true)
    setTimeout(() => setFresh(false), 2000)
  }
  const go = (p: Place) => { setError(''); 'sub' in p ? setSub(p.sub) : setAt(p.page) }
  const alert = error && <p className="error" role="alert"><span>{error}</span><button className="quiet" aria-label="Dismiss" onClick={() => setError('')}><Icon name="close" /></button></p>
  return (
    <div className="settings">
      <nav className="tabs nav" aria-label="Skyjet">
        <button title="New conversation" onClick={anew}><Icon name={fresh ? 'check' : 'compose'} /><span role="status">{fresh ? 'Started a new one' : 'New conversation'}</span></button>
        <button aria-current={name === 'Home' ? 'page' : undefined} title="Home" onClick={() => go({ page: 'Home' })}><Icon name="home" />Home</button>
        {PAGES.map(([n, , icon]) => <button key={n} aria-current={n === name ? 'page' : undefined} title={n} onClick={() => go({ page: n })}><Icon name={icon} />{n}</button>)}
        <div className="recent">
          {!!log?.length && <><h2>Recent</h2>{log.map((l, i) => <button key={i} title={l.label} onClick={() => go({ page: 'History' })}>{l.label}</button>)}</>}
        </div>
        <button title="Settings" aria-haspopup="dialog" onClick={() => go({ sub: 'General' })}><Icon name="settings" />Settings</button>
      </nav>
      <main className="page" data-home={name === 'Home'} key={name}>
        {name !== 'Home' && <h1>{name}</h1>}
        {!sub && alert}
        {s.settings && <Page settings={s.settings} save={save} run={run} live={s} go={go} />}
      </main>
      {sub && s.settings && <SettingsWindow sub={sub} settings={s.settings} save={save} run={run} error={alert} onClose={() => go({ sub: '' })} />}
    </div>
  )
}

/** A line that says how something stands and leads to where it is changed. */
const Line = ({ label, text, bad, onClick }: { label: string; text: string; bad?: boolean; onClick: () => void }) => (
  <button className="line" onClick={onClick}><span>{label}</span><span className={bad ? 'bad' : 'quiet-text'}>{text}</span><Icon name="next" /></button>
)

function Home({ settings, run, live, go }: PageProps) {
  const [setup] = useLoad(run, () => call('setup_status'))
  const [ai] = useStatus(run, settings.provider, null)
  const [text, setText] = useState('')
  const busy = !RESTING.includes(live.state)
  const listen = () => run(call('set_listening', { on: !live.listening }))
  async function send(e: React.FormEvent) {
    e.preventDefault()
    if (text.trim() && await run(call('submit', { text: text.trim() }))) setText('')
  }
  return (
    <>
      <section className="hero">
        <button className="big-orb" aria-label={live.listening ? 'Stop listening' : 'Start listening'} onClick={listen}><Orb large state={live.state} listening={live.listening} /></button>
        <h1 aria-live="polite">{live.listening ? 'Listening' : busy ? 'Working on it' : 'What can I do for you?'}</h1>
      </section>
      <form className="composer" onSubmit={send}>
        <input type="text" aria-label="Tell Skyjet what to do" placeholder="Tell Skyjet what to do" value={text} onChange={(e) => setText(e.target.value)} />
        {text.trim()
          ? <button className="round" aria-label="Send"><Icon name="send" /></button>
          : <button type="button" className="round" aria-label={live.listening ? 'Stop listening' : 'Talk'} aria-pressed={live.listening} onClick={listen}><Icon name={live.listening ? 'close' : 'mic'} /></button>}
      </form>
      <p className="center hint">Press <Keys keys={settings.listen_shortcut} /> to talk from any app</p>
      <section>
        {setup && (!!setup.required_bytes || !setup.voice.ready) && <Line label="Voice" text={setup.required_bytes ? 'Needs a download' : setup.voice.error ?? 'Starting'} bad={!!setup.required_bytes || !!setup.voice.error} onClick={() => go({ sub: 'Voice' })} />}
        {ai && !ai.connected && <Line label="AI" text="Not connected" bad onClick={() => go({ sub: 'AI' })} />}
      </section>
    </>
  )
}

const Actions = ({ log }: { log: LogEntry[] }) => (
  <ul className="actions">{log.map((l, i) => (
    <li key={i}><span>{l.label}</span><span className={l.status === 'failed' ? 'bad' : 'quiet-text'}>{l.status === 'done' ? '' : STATUS[l.status] ?? l.status}</span><time className="quiet-text">{new Date(l.at).toLocaleTimeString([], { timeStyle: 'short' })}</time></li>
  ))}</ul>
)

function Usage({ settings, run, go }: PageProps) {
  const [ai] = useStatus(run, settings.provider, null)
  const [ear] = useLoad(run, () => call('listening_status'))
  const [log] = useLoad<LogEntry[]>(run, () => call('actions_log', { limit: 10_000 }))
  const since = (n: number) => { const d = new Date(); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() - n); return log?.filter((l) => l.at >= d.getTime()).length }
  return (
    <>
      <section className="first">
        <div className="row"><h2>{NAMES[settings.provider]}</h2><span className="spacer" /><button onClick={() => go({ sub: 'AI' })}>Change</button></div>
        {!ai ? <p className="hint">Checking</p> : ai.connected ? <AiUsage st={ai} /> : <p className="hint">Not connected. Everyday commands work without it.</p>}
      </section>
      {ear?.key && settings.provider !== 'chatgpt' && (
        <section>
          <h2>Listening with Google Gemini</h2>
          <div className="allow">
            <span>Today</span>
            {settings.cloud_limit > 0 && <progress max={settings.cloud_limit} value={ear.used} aria-label="Of the daily limit, used" />}
            <small>{`About $${ear.used.toFixed(2)}${settings.cloud_limit ? ` of $${settings.cloud_limit.toFixed(2)}` : ''}`}</small>
          </div>
          <p className="hint">An estimate at paid prices. With a free key it costs nothing.</p>
        </section>
      )}
      <section>
        <h2>What Skyjet did</h2>
        <Field label="Today"><span>{log ? `${since(0)} actions` : 'Loading'}</span></Field>
        <Field label="Last 7 days"><span>{log ? `${since(6)} actions` : 'Loading'}</span></Field>
      </section>
    </>
  )
}

function History({ run }: PageProps) {
  const [log, reload] = useLoad<LogEntry[]>(run, () => call('actions_log', { limit: 200 }))
  if (!log?.length) return <p className="lead">{log ? 'What Skyjet does for you appears here.' : 'Loading'}</p>
  return (
    <>
      <div className="row lead"><span>The latest actions, kept on this PC.</span><span className="spacer" /><Confirm label="Clear" ask="Clear the whole history?" action="Clear" onConfirm={() => run(call('clear_log')).then(reload)} /></div>
      {days(log).map(([day, entries]) => <section key={day}><h2>{day}</h2><Actions log={entries} /></section>)}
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
      <textarea aria-labelledby="own" aria-describedby="own-hint" rows={3} maxLength={2000} placeholder="Write emails in a casual tone" value={draft} onChange={(e) => setDraft(e.target.value)} onBlur={() => { if (draft.trim() !== value) onCommit(draft.trim()) }} />
    </section>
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
  ['route', 'Learned tasks', 'When I say', ''],
  ['mistake', 'Mistakes', 'What I asked', ''],
]

/** What was done, and what the user wanted instead. */
function Mistake({ value }: { value: string }) {
  const { did, wanted } = JSON.parse(value) as { did: string[]; wanted: string | null }
  return <p className="hint">Skyjet did: {did.join('; ') || 'nothing'}{wanted && <><br />I wanted: {wanted}</>}</p>
}

function Memory({ settings, save, run }: PageProps) {
  const [wiped, setWiped] = useState(false)
  const [kind, setKind] = useState('alias')
  const [items, reload] = useLoad<MemoryItem[]>(run, () => call('memory_list', { kind }), kind)
  const [key, setKey] = useState('')
  const [value, setValue] = useState('')
  const [, title, keyName, valueName] = KINDS.find(([k]) => k === kind)!
  const workflow = kind === 'workflow'
  const learned = kind === 'route'

  async function edit(old: MemoryItem, next: Partial<MemoryItem>) {
    await run((async () => {
      const id = await call('memory_put', { kind, key: next.key ?? old.key, value: next.value ?? old.value })
      if (id !== old.id) await call('memory_delete', { id: old.id })
    })())
    reload()
  }
  return (
    <>
      <Instructions value={settings.instructions} onCommit={(instructions) => save({ instructions })} />
      <section>
      <h2>What Skyjet remembers</h2>
      <Field label="Show"><Choice label="Kind of memory" value={kind} options={KINDS.map(([k, n]) => [k, n])} onChange={(k) => { setKind(k); setKey(''); setValue('') }} /></Field>
        {items?.length ? (
          <table className="memory" aria-label={title}>
            <thead><tr><th>{keyName}</th>{valueName && <th>{valueName}</th>}<th><span className="sr">Actions</span></th></tr></thead>
            <tbody>{items.map((m) => (
              <tr key={m.id}>
                {!valueName ? <td>{m.key}{kind === 'mistake' && <Mistake value={m.value} />}</td> : <>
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
        ) : <p className="hint">{!items ? 'Loading' : workflow ? 'No workflows yet.' : learned ? 'Nothing learned yet. When a task works, Skyjet keeps its steps here and does it faster the next time.' : kind === 'mistake' ? 'Nothing here. Say "that was wrong" after a mistake, and Skyjet keeps it here so that it is not made again.' : 'Nothing saved yet. Add the first one below.'}</p>}
        {workflow && (
          <form className="row add" onSubmit={async (e) => { e.preventDefault(); if (await run(call('save_workflow', { name: key.trim() }))) { setKey(''); reload() } }}>
            <input type="text" aria-label="Name for the last task" placeholder="Name for the last task" value={key} onChange={(e) => setKey(e.target.value)} />
            <button disabled={!key.trim()}>Save its steps</button>
          </form>
        )}
        {valueName && (
          <form className="row add" onSubmit={async (e) => { e.preventDefault(); if (await run(call('memory_put', { kind, key: key.trim(), value: value.trim() }))) { setKey(''); setValue(''); reload() } }}>
            <input type="text" aria-label={keyName} placeholder={keyName} value={key} onChange={(e) => setKey(e.target.value)} />
            <input type="text" aria-label={valueName} placeholder={valueName} value={value} onChange={(e) => setValue(e.target.value)} />
            <button disabled={!key.trim() || !value.trim()}>Add</button>
          </form>
        )}
      </section>
      <section>
        <Field label="Wipe memory" hint="Deletes everything Skyjet remembers, your past requests and the history.">
          {wiped ? <span role="status">Memory wiped</span> : <Confirm label="Wipe memory" ask="Delete all of it? This cannot be undone." action="Wipe" onConfirm={() => run(call('memory_wipe')).then((ok) => { setWiped(ok); reload() })} />}
        </Field>
      </section>
    </>
  )
}
