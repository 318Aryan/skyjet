import { useEffect, useRef, useState } from 'react'
import { call, type Connecting, type Page, type Provider, type ProviderStatus } from './ipc'
import { resets } from './logic'
import { Field, Fold, More, Switch, type Props } from './settings'
import { Choice, Confirm, Dialog, Icon, ModelPicker, type Run } from './shared'
import './providers.css'

type Group = { name: string; maker: string; program: string; plan: Provider; key: Provider; hint: string; signOut: string; keyHint: string; terms: string; pages: { keys: Page; install: Page; terms: Page } }
const GROUPS: Group[] = [
  {
    name: 'Claude', maker: 'Anthropic', program: 'Claude Code', plan: 'claude_code', key: 'api',
    hint: 'Needs a paid Claude plan. You sign in with Anthropic, in Claude Code’s own window.',
    signOut: 'Sign out of Claude Code? Other programs on this PC that use it are signed out too.',
    keyHint: 'A Claude Console key is separate from a Claude plan and has its own bill.',
    terms: 'Anthropic allows your own plan in the unmodified Claude Code, for ordinary personal use, and asks developers of apps to use API keys.',
    pages: { keys: 'claude_keys', install: 'claude_install', terms: 'claude_terms' },
  },
  {
    name: 'ChatGPT', maker: 'OpenAI', program: 'Codex', plan: 'chatgpt', key: 'openai_api',
    hint: 'You sign in with OpenAI in your browser, through OpenAI’s Codex program.',
    signOut: 'Disconnect ChatGPT from Skyfall? Codex elsewhere on this PC stays signed in.',
    keyHint: 'An OpenAI key is separate from a ChatGPT plan and has its own bill.',
    terms: 'OpenAI allows this sign-in in local and open-source apps like this one, not in commercial or hosted ones.',
    pages: { keys: 'openai_keys', install: 'openai_install', terms: 'openai_terms' },
  },
]
const busy = (c: Connecting | null) => c?.stage === 'install' || c?.stage === 'sign_in'

/** `simple`: only the choice of who to connect, the plans first. */
export function Providers({ settings, save, run, simple }: Props & { simple?: boolean }) {
  const [now, setNow] = useState<Connecting | null>(null)
  const [open, setOpen] = useState<Provider | null>(null)
  const [error, setError] = useState('')
  const waiting = busy(now)
  useEffect(() => {
    let current = true
    const look = () => call('connecting').then((c) => { if (current) setNow(c) }, () => {})
    look()
    const t = waiting ? setInterval(look, 700) : undefined
    return () => { current = false; clearInterval(t) }
  }, [waiting])

  // The page's own error line is out of reach behind the popup, so an open popup shows them itself.
  const tell: Run = open ? (p, background = false) => p.then(() => (background || setError(''), true), (e) => (setError(String(e)), false)) : run
  const all: Record<Provider, Status> = { claude_code: useStatus(tell, 'claude_code', now), api: useStatus(tell, 'api', now), chatgpt: useStatus(tell, 'chatgpt', now), openai_api: useStatus(tell, 'openai_api', now) }
  const connect = async (provider: Provider) => { if (await tell(call('connect', { provider }))) setNow({ provider, stage: 'sign_in', error: null }) }
  const part = (provider: Provider) => ({ g: GROUPS.find((g) => g.plan === provider || g.key === provider)!, status: all[provider], now, settings, save, run: tell, connect: () => connect(provider) })

  if (simple) return (
    <>
      {GROUPS.map((g) => (
        <section key={g.plan} aria-labelledby={`p-${g.plan}`}>
          <h2 id={`p-${g.plan}`} className="sr">{g.name}</h2>
          <SimplePlan {...part(g.plan)} />
        </section>
      ))}
      <Fold label="Use an API key instead" hint="Billed by use, separately from a plan.">{GROUPS.map((g) => <SimpleKey key={g.key} {...part(g.key)} />)}</Fold>
    </>
  )
  const used = settings.provider
  // A frame later the menu has closed and given the focus back, so the popup returns it to the right place.
  const show = (p: Provider) => { setError(''); requestAnimationFrame(() => setOpen(p)) }
  const { text, bad } = brief(part(used), used)
  return (
    <>
      <p className="lead">For tasks with several steps. Everyday commands work without it.</p>
      <section>
        <Field label="Use" hint="A plan is included in your subscription. An API key is billed separately, by use.">
          <Choice label="Use" value={used} options={Object.entries(NAMES) as [Provider, string][]} onChange={(provider) => (all[provider][0]?.connected ? save({ provider }) : show(provider))} />
        </Field>
        <div className="item">
          <div className="field ai-open">
            <span>{NAMES[used]}</span>
            <span id="ai-state" role="status" className={bad ? 'bad' : 'quiet-text'}>{text}</span>
            <button aria-label={`${NAMES[used]}, details`} aria-describedby="ai-state" aria-haspopup="dialog" onClick={() => show(used)}><Icon name="next" /></button>
          </div>
        </div>
        <Field label="Model" hint="Automatic uses the model that did best in our tests, and thinks longer about big jobs."><ModelPicker settings={settings} save={save} /></Field>
        <Switch label="Go on with paid credits when my plan runs out" hint="When off, Skyfall stops and tells you." more="This is about credits in your Claude or ChatGPT account. Skyfall never moves from a plan to an API key by itself." checked={settings.paid_extra} disabled={!isPlan(used)} onChange={(paid_extra) => save({ paid_extra })} />
      </section>
      {open && (
        <Dialog key={open} title={NAMES[open]} className="ai" onClose={() => setOpen(null)}>
          {isPlan(open) ? <Plan {...part(open)} error={error} /> : <Key {...part(open)} error={error} />}
        </Dialog>
      )}
    </>
  )
}

export const NAMES: Record<Provider, string> = { claude_code: 'Claude plan', api: 'Claude API key', chatgpt: 'ChatGPT plan', openai_api: 'OpenAI API key' }
const isPlan = (p: Provider) => p === 'claude_code' || p === 'chatgpt'

/** Loads again when a sign-in ends or `nudge` changes. */
export function useStatus(run: Run, provider: Provider, now: Connecting | null) {
  const [st, setSt] = useState<ProviderStatus | null>(null)
  const [checking, setChecking] = useState(true)
  const alive = useRef(true)
  const load = async () => {
    setChecking(true)
    await run(call('provider_status', { provider }).then((s) => { if (alive.current) setSt(s) }), true)
    if (alive.current) setChecking(false)
  }
  useEffect(() => { alive.current = true; return () => { alive.current = false } }, [])
  const settled = now?.provider === provider && !busy(now) ? now.stage : ''
  useEffect(() => { load() }, [provider, settled])
  return [st, checking, load] as const
}

type Status = ReturnType<typeof useStatus>
type PartProps = Props & { g: Group; status: Status; now: Connecting | null; connect: () => void }

const planName = (st: ProviderStatus | null) => st?.plan && `${st.plan[0]!.toUpperCase()}${st.plan.slice(1)} plan`
const waitText = (g: Group, stage: Connecting['stage']) => (stage === 'install' ? `Installing ${g.program}. Follow the window that opened.` : `Finish signing in ${g.plan === 'chatgpt' ? 'in your browser' : 'in the window that opened'}.`)
const Problem = ({ children }: { children: React.ReactNode }) => <p className="why" role="alert"><Icon name="warning" /><span>{children}</span></p>

/** How the one in use stands, in a few words. */
function brief({ g, status: [st, checking], now }: PartProps, provider: Provider): { text: string; bad?: boolean } {
  if (now?.provider === provider && busy(now)) return { text: now.stage === 'install' ? `Installing ${g.program}` : 'Waiting for you to sign in' }
  if (!st) return checking ? { text: 'Checking' } : { text: 'Could not check', bad: true }
  if (!st.connected) return { text: 'Not connected', bad: true }
  if (!isPlan(provider)) return st.installed ? { text: 'Connected, billed by use' } : { text: `Needs ${g.program}`, bad: true }
  const used = st.usage?.windows.find((w) => w.used_percent !== null)
  const out = !!st.usage?.exhausted
  return { text: ['Connected', planName(st), out ? 'allowance used up' : used && `${Math.round(used.used_percent!)}% used`].filter(Boolean).join(', '), bad: out }
}

function Rules({ g, run, children }: Pick<PartProps, 'g' | 'run'> & { children?: React.ReactNode }) {
  return <More title={`${g.maker}’s rules for this`}>{children}{g.terms} <button className="link" onClick={() => run(call('open_page', { page: g.pages.terms }))}>Read the terms</button></More>
}

function SimplePlan({ g, status: [st], settings, save, run, now, connect }: PartProps) {
  const mine = now?.provider === g.plan ? now : null
  const waiting = busy(mine)
  const problem = !waiting && (mine?.error ?? st?.problem)
  return (
    <div className="item">
      <div className="field">
        <div><span>{g.name}</span><small role="status">{!st ? 'Checking' : waiting ? waitText(g, mine!.stage) : st.connected ? ['Connected', planName(st)].filter(Boolean).join(', ') : g.hint}</small></div>
        <div className="row">
          {waiting ? <button onClick={() => run(call('cancel_connect'))}>Cancel</button>
            : st?.connected ? (settings.provider === g.plan ? <span className="ok"><Icon name="check" />In use</span> : <button onClick={() => save({ provider: g.plan })}>Use this</button>)
            : <button className="primary" disabled={!st} onClick={connect}>Connect</button>}
        </div>
      </div>
      {problem && <Problem>{problem}</Problem>}
      {st && !st.connected && <Rules g={g} run={run}>{!st.installed && `This also installs ${g.program}, ${g.maker}’s own program. `}</Rules>}
    </div>
  )
}

function SimpleKey(props: PartProps) {
  const { g, status: [st], settings, save } = props
  const on = settings.provider === g.key && !!st?.connected
  return (
    <div className="provider" data-on={on}>
      <label>
        <input type="radio" name="provider" checked={on} disabled={!st?.connected} onChange={() => save({ provider: g.key })} />
        <span className="text"><b>{g.maker} API key</b><small>Billed separately by {g.maker}, by use</small></span>
      </label>
      <div className="about">
        {!st ? <p className="hint">Checking</p> : st.connected ? <SavedKey {...props} st={st} /> : <details className="more"><summary>Use a key</summary><KeyForm {...props} /></details>}
      </div>
    </div>
  )
}

/** The top of a popup: who pays, how it stands, what went wrong. */
function Standing({ status: [st, checking, reload], pays, text, error }: Pick<PartProps, 'status'> & { pays: string; text: string; error?: string | null | false }) {
  return (
    <>
      <p className="hint">{pays}</p>
      <p className="ok" role="status">{st?.connected && <Icon name="check" />}{st ? text : checking ? 'Checking' : 'Skyfall could not check this.'}</p>
      {error && <Problem>{error}</Problem>}
      {!st && !checking && <div className="row"><button onClick={reload}>Check again</button></div>}
    </>
  )
}

const UseThis = ({ provider, settings, save }: Pick<Props, 'settings' | 'save'> & { provider: Provider }) => settings.provider === provider ? null
  : <button className="primary" onClick={(e) => { save({ provider }); e.currentTarget.closest('dialog')?.close() }}>Use this</button>

function Plan({ g, status, settings, save, run, now, connect, error }: PartProps & { error: string }) {
  const [st, checking, reload] = status
  const mine = now?.provider === g.plan ? now : null
  const waiting = busy(mine)
  return (
    <>
      <Standing status={status} pays="Included in your subscription" error={error || (!waiting && (mine?.error ?? st?.problem))}
        text={waiting ? `${waitText(g, mine!.stage)} This page updates by itself.` : !st?.connected ? 'Not connected' : settings.provider === g.plan ? 'Connected and in use' : 'Connected'} />
      {!st ? null : waiting ? <div className="row"><button onClick={() => run(call('cancel_connect'))}>Cancel</button></div> : st.connected ? (
        <>
          <div>
            {st.account && <Field label="Account"><span className="quiet-text">{st.account}</span></Field>}
            {st.plan && <Field label="Plan"><span className="quiet-text">{planName(st)}</span></Field>}
          </div>
          <div><AiUsage st={st} /></div>
          <div className="row">
            <UseThis provider={g.plan} settings={settings} save={save} />
            <button disabled={checking} onClick={reload}>{checking ? 'Checking' : 'Check again'}</button>
            <button onClick={connect}>Switch account</button>
            <Confirm label="Disconnect" ask={g.signOut} action="Disconnect" onConfirm={() => run(call('disconnect', { provider: g.plan })).then(reload)} />
          </div>
        </>
      ) : (
        <>
          <p className="quiet-text">{g.hint}</p>
          <div className="row">
            <button className="primary" onClick={connect}>{st.installed ? `Connect ${g.name}` : `Install ${g.program} and connect ${g.name}`}</button>
            {!st.installed && <button className="link" onClick={() => run(call('open_page', { page: g.pages.install }))}>Install it yourself</button>}
          </div>
        </>
      )}
      <Rules g={g} run={run} />
    </>
  )
}

function Key({ error, ...props }: PartProps & { error: string }) {
  const { g, status, settings, save } = props
  const [st] = status
  return (
    <>
      <Standing status={status} pays={`Billed separately by ${g.maker}, by use`} error={error} text={st?.connected ? 'Key saved in Windows Credential Manager' : 'Not connected'} />
      {st && (st.connected ? <SavedKey {...props} st={st}><UseThis provider={g.key} settings={settings} save={save} /></SavedKey> : <KeyForm {...props} />)}
    </>
  )
}

/** `children`: what else can be done with it. In a popup, which says by itself that the key is saved. */
function SavedKey({ g, st, status: [, , reload], run, children }: PartProps & { st: ProviderStatus; children?: React.ReactNode }) {
  const remove = <Confirm label="Remove key" ask="Remove the saved key?" action="Remove" onConfirm={() => run(call('disconnect', { provider: g.key })).then(reload)} />
  return (
    <>
      {children === undefined && <p className="ok"><Icon name="check" />Key saved in Windows Credential Manager</p>}
      {!st.installed && <p className="why"><Icon name="warning" /><span>This also needs {g.program}. <button className="link" onClick={() => run(call('open_page', { page: g.pages.install }))}>Install it</button></span></p>}
      <AiUsage st={st} />
      {children === undefined ? remove : <div className="row">{children}{remove}</div>}
    </>
  )
}

function KeyForm({ g, status: [, , reload], run }: PartProps) {
  const [key, setKey] = useState('')
  const [saving, setSaving] = useState(false)
  async function submit(e: React.FormEvent) {
    e.preventDefault()
    setSaving(true)
    if (await run(call('set_api_key', { provider: g.key, key: key.trim() }))) { setKey(''); await reload() }
    setSaving(false)
  }
  return (
    <>
      <form className="row gap" onSubmit={submit}>
        <input type="password" aria-label={`${g.maker} API key`} placeholder="Paste a key" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} />
        <button className="primary" disabled={!key.trim() || saving}>{saving ? 'Checking' : 'Save and use'}</button>
        <button type="button" className="link" onClick={() => run(call('open_page', { page: g.pages.keys }))}>Get a key</button>
      </form>
      <p>{g.keyHint}</p>
    </>
  )
}

export function AiUsage({ st }: { st: ProviderStatus }) {
  const u = st.usage
  return (
    <>
      {u?.windows.map((w) => (
        <div className="allow" key={w.label}>
          <span>{w.label}</span>
          {w.used_percent !== null && <progress max={100} value={w.used_percent} aria-label={`${w.label}, used`} />}
          <small>{[w.used_percent !== null && `${Math.round(w.used_percent)}% used`, w.resets_at && resets(w.resets_at)].filter(Boolean).join(', ')}</small>
        </div>
      ))}
      {u?.exhausted && <p className="why"><Icon name="warning" />{u.paid ? 'Your allowance is used up. Your account has paid credits, which Skyfall uses only if you allow it in Settings, AI.' : 'Your allowance is used up.'}</p>}
      {st.connected && st.usage === null && st.cost === null && <p className="hint">Usage appears here after the first request.</p>}
      {st.cost !== null && st.cost > 0 && <p className="hint">About ${st.cost < 0.01 ? 'less than 0.01' : st.cost.toFixed(2)} since Skyfall started. This is an estimate, not your bill.</p>}
      {st.last_limit && <p className="hint">Last limit message, {new Date(st.last_limit[0] * 1000).toLocaleString([], { dateStyle: 'short', timeStyle: 'short' })}: {st.last_limit[1]}</p>}
    </>
  )
}
