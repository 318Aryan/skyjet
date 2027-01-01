import { useEffect, useState } from 'react'
import { call, type MemoryItem } from './ipc'
import { RESTING, ending, turns } from './logic'
import { Orb } from './orb'
import { useUsage } from './pages'
import { useStatus } from './providers'
import { SettingsWindow, SUBS, useLoad, type Props } from './settings'
import { Icon, Keys, STATUS, useSkyjet, type State } from './shared'

type HomeProps = Props & { live: State; go: (page: string) => void }

const wanted = new URLSearchParams(location.search).get('tab') ?? ''

/** One screen to talk, type and watch. Everything else is in the settings, over it. */
export function HomeWindow() {
  const { s, save, run, error, setError } = useSkyjet()
  const [sub, setSub] = useState(SUBS.includes(wanted) ? wanted : '')
  const go = (page: string) => { setError(''); setSub(page) }
  const alert = error && <p className="error" role="alert"><span>{error}</span><button className="quiet" aria-label="Dismiss" onClick={() => setError('')}><Icon name="close" /></button></p>
  return (
    <div className="home">
      <div className="sky" aria-hidden="true" />
      <header>
        {s.settings && <Used settings={s.settings} run={run} onClick={() => go('Usage')} />}
        <button className="tool" aria-label="Settings" title="Settings" aria-haspopup="dialog" onClick={() => go('General')}><Icon name="settings" /></button>
      </header>
      <main className="page">
        {!sub && alert}
        {s.settings && <Home settings={s.settings} save={save} run={run} live={s} go={go} />}
      </main>
      {sub && s.settings && <SettingsWindow sub={sub} settings={s.settings} save={save} run={run} error={alert} onClose={() => go('')} />}
    </div>
  )
}

/** How much of the plan is used, by whichever limit is closest. Not every AI tells. */
function Used({ settings, run, onClick }: Pick<Props, 'settings' | 'run'> & { onClick: () => void }) {
  const { st } = useUsage({ settings, run })
  const used = Math.round(Math.max(-1, ...(st?.connected ? st.usage?.windows ?? [] : []).map((w) => w.used_percent ?? -1)))
  if (used < 0) return null
  return <button className="used" aria-label={`${used}% of your AI plan is used`} title="How much of your AI plan is used" onClick={onClick}><i style={{ '--used': `${used}%` } as React.CSSProperties} />{used}%</button>
}

/** A line that says how something stands and leads to where it is changed. */
const Line = ({ label, text, bad, onClick }: { label: string; text: string; bad?: boolean; onClick: () => void }) => (
  <button className="line" onClick={onClick}><span>{label}</span><span className={bad ? 'bad' : 'quiet-text'}>{text}</span><Icon name="next" /></button>
)

const IDEAS = ['Open YouTube', 'Open Downloads', 'What is on my screen?']

function Home({ settings, run, live, go }: HomeProps) {
  const [setup] = useLoad(run, () => call('setup_status'))
  const [ai] = useStatus(run, settings.provider, null)
  const [learned] = useLoad<MemoryItem[]>(run, () => call('memory_list', { kind: 'route' }))
  const [text, setText] = useState('')
  const busy = !RESTING.includes(live.state)
  // What was done before this window opened is over.
  const [watched, setWatched] = useState(false)
  useEffect(() => { if (busy) setWatched(true) }, [busy])
  const turn = busy || watched ? turns(live.messages, live.steps).at(-1) : undefined
  const steps = turn?.items.flatMap((x) => ('steps' in x ? x.steps : [])) ?? []
  const said = turn?.items.findLast((x) => 'message' in x)?.message
  const title = live.clarify ? live.clarify.question
    : live.state === 'awaiting_approval' ? 'Waiting for your yes'
    : live.state === 'paused' ? 'Paused'
    : busy ? live.task ?? 'Working on it'
    : live.listening ? 'Listening'
    : !turn ? 'What can I do for you?'
    : live.state === 'failed' ? 'That did not work' : live.state === 'cancelled' ? 'Stopped' : ending(turn).text
  // What was learned last comes first.
  const ideas = [...(learned ?? []).filter((m) => m.key.length <= 32).sort((a, b) => b.id - a.id).map((m) => m.key[0]!.toUpperCase() + m.key.slice(1)), ...IDEAS].slice(0, 3)
  const listen = () => run(call('set_listening', { on: !live.listening }))
  async function send(e: React.FormEvent) {
    e.preventDefault()
    if (text.trim() && await run(call('submit', { text: text.trim() }))) setText('')
  }
  return (
    <>
      <section className="hero" data-small={!!turn}>
        <button className="big-orb" aria-label={live.listening ? 'Stop listening' : 'Start listening'} onClick={listen}><Orb large state={live.state} listening={live.listening} /></button>
        <h1 aria-live="polite">{title}</h1>
      </section>
      {turn && (steps.length > 0 || said) && (
        <section className="work">
          <ul>{steps.slice(-5).map((x) => (
            <li key={x.id} data-status={x.status}>
              {x.status === 'done' ? <Icon name="check" /> : x.status === 'running' ? <i className="dot" /> : <Icon name="warning" />}
              <span>{x.label}</span>{x.status !== 'done' && <span className="quiet-text">{STATUS[x.status]}</span>}
            </li>
          ))}</ul>
          {said && <p>{said.text}</p>}
        </section>
      )}
      {busy && <button className="halt" onClick={() => run(call('control', { op: 'stop' }))}>Stop</button>}
      <form className="composer" onSubmit={send}>
        <input type="text" aria-label="Tell Skyjet what to do" placeholder="Tell Skyjet what to do" value={text} onChange={(e) => setText(e.target.value)} />
        {text.trim()
          ? <button className="round" aria-label="Send"><Icon name="send" /></button>
          : <button type="button" className="round" aria-label={live.listening ? 'Stop listening' : 'Talk'} aria-pressed={live.listening} onClick={listen}><Icon name={live.listening ? 'close' : 'mic'} /></button>}
      </form>
      {!busy && learned && <div className="ideas">{ideas.map((x) => <button key={x} onClick={() => run(call('submit', { text: x }))}>{x}</button>)}</div>}
      <p className="center hint">Press <Keys keys={settings.listen_shortcut} /> to talk from any app</p>
      <section>
        {setup && (!!setup.required_bytes || !setup.voice.ready) && <Line label="Voice" text={setup.required_bytes ? 'Needs a download' : setup.voice.error ?? 'Starting'} bad={!!setup.required_bytes || !!setup.voice.error} onClick={() => go('Voice')} />}
        {ai && !ai.connected && <Line label="AI" text="Not connected" bad onClick={() => go('AI')} />}
      </section>
    </>
  )
}
