import { useEffect, useState } from 'react'
import { call, type LogEntry, type MemoryItem } from './ipc'
import { days } from './logic'
import { AiUsage, NAMES, planName, useStatus } from './providers'
import { Field, useLoad, type Props } from './settings'
import { Choice, Confirm, Icon, STATUS, Text } from './shared'

/** `go` leads to another page of the settings. */
export type PageProps = Props & { go: (page: string) => void }

const Actions = ({ log }: { log: LogEntry[] }) => (
  <ul className="actions">{log.map((l, i) => (
    <li key={i}><span>{l.label}</span><span className={l.status === 'failed' ? 'bad' : 'quiet-text'}>{l.status === 'done' ? '' : STATUS[l.status] ?? l.status}</span><time className="quiet-text">{new Date(l.at).toLocaleTimeString([], { timeStyle: 'short' })}</time></li>
  ))}</ul>
)

/** What the chosen AI says about itself, with how much of a Claude plan is used. That is slower, so nothing waits for it. */
export function useUsage({ settings, run }: Pick<Props, 'settings' | 'run'>) {
  const [ai] = useStatus(run, settings.provider, null)
  const claude = settings.provider === 'claude_code'
  const [plan] = useLoad(run, async () => ({ windows: claude ? await call('claude_allowance') : null }), settings.provider)
  const st = ai && plan?.windows ? { ...ai, usage: { exhausted: false, paid: false, ...ai.usage, windows: plan.windows } } : ai
  return { st, checking: !st || (claude && st.connected && !st.usage && !plan) }
}

export function Usage({ settings, run, go }: PageProps) {
  const { st, checking } = useUsage({ settings, run })
  const [log] = useLoad<LogEntry[]>(run, () => call('actions_log', { limit: 10_000 }))
  const since = (n: number) => { const d = new Date(); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() - n); return log?.filter((l) => l.at >= d.getTime()).length ?? '' }
  return (
    <>
      <section className="plan">
        <div className="row"><h2>{NAMES[settings.provider]}</h2>{st && planName(st) && <span className="quiet-text">{planName(st)}</span>}<span className="spacer" /><button onClick={() => go('AI')}>Change</button></div>
        {checking ? <p className="hint">Checking</p> : st!.connected ? <AiUsage st={st!} /> : <p className="hint">Not connected. Everyday commands work without it.</p>}
      </section>
      <section className="counts">
        <div><strong>{since(0)}</strong><span className="quiet-text">things done today</span></div>
        <div><strong>{since(6)}</strong><span className="quiet-text">in the last 7 days</span></div>
      </section>
    </>
  )
}

export function History({ run }: Props) {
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
  ['schedule', 'Scheduled', 'When and what', ''],
  ['route', 'Learned tasks', 'When I say', ''],
  ['mistake', 'Mistakes', 'What I asked', ''],
]

/** What was done, and what the user wanted instead. */
function Mistake({ value }: { value: string }) {
  const { did, wanted } = JSON.parse(value) as { did: string[]; wanted: string | null }
  return <p className="hint">Skyjet did: {did.join('; ') || 'nothing'}{wanted && <><br />I wanted: {wanted}</>}</p>
}

export function Memory({ settings, save, run }: Props) {
  const [wiped, setWiped] = useState(false)
  const [fresh, setFresh] = useState(false)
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
        ) : <p className="hint">{!items ? 'Loading' : workflow ? 'No workflows yet.' : learned ? 'Nothing learned yet. When a task works, Skyjet keeps its steps here and does it faster the next time.' : kind === 'schedule' ? 'Nothing scheduled. Say "every day at 9 open Gmail", and it stands here.' : kind === 'mistake' ? 'Nothing here. Say "that was wrong" after a mistake, and Skyjet keeps it here so that it is not made again.' : 'Nothing saved yet. Add the first one below.'}</p>}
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
        <Field label="Start fresh" hint="Skyjet forgets what you just talked about. Everything above stays.">
          {fresh ? <span role="status">Started fresh</span> : <button onClick={async () => setFresh(await run(call('new_conversation')))}>Start fresh</button>}
        </Field>
        <Field label="Wipe memory" hint="Deletes everything Skyjet remembers and the history.">
          {wiped ? <span role="status">Memory wiped</span> : <Confirm label="Wipe memory" ask="Delete all of it? This cannot be undone." action="Wipe" onConfirm={() => run(call('memory_wipe')).then((ok) => { setWiped(ok); reload() })} />}
        </Field>
      </section>
    </>
  )
}
