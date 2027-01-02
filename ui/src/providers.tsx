import { useEffect, useRef, useState } from 'react'
import { call, type Connecting, type Page, type Provider, type ProviderStatus } from './ipc'
import { resets } from './logic'
import { CloudListening, Field, More, Switch, type Props } from './settings'
import { KEY_SAVED } from './icons'
import { Choice, Confirm, Dialog, Icon, ModelPicker, Problem, type Run } from './shared'
import './providers.css'

type Group = { name: string; maker: string; /** What the sign-in with a plan runs in. */ program: string; plan?: Provider; key: Provider; hint: string; signOut: string; keyHint: string; terms: string; pages: { keys: Page; install?: Page; terms: Page } }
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
    hint: 'You sign in with OpenAI in your browser, through OpenAI’s Codex program. While it is in use ChatGPT also listens, so your voice is sent to OpenAI.',
    signOut: 'Disconnect ChatGPT from Skyjet? Codex elsewhere on this PC stays signed in.',
    keyHint: 'An OpenAI key is separate from a ChatGPT plan and has its own bill.',
    terms: 'OpenAI allows this sign-in in local and open-source apps like this one, not in commercial or hosted ones.',
    pages: { keys: 'openai_keys', install: 'openai_install', terms: 'openai_terms' },
  },
  {
    name: 'Gemini', maker: 'Google', program: '', key: 'gemini', hint: 'With a key from Google AI Studio.', signOut: '',
    keyHint: 'Google does not let other apps use a Gemini subscription, so this needs a key. Google may use what you send with a free key to improve its products.',
    terms: 'Your requests go to Google under its rules for the Gemini API.',
    pages: { keys: 'gemini_keys', terms: 'gemini_terms' },
  },
  {
    name: 'Grok', maker: 'xAI', program: '', key: 'grok', hint: 'With a key from xAI.', signOut: '',
    keyHint: 'A key is separate from a SuperGrok subscription and has its own bill.',
    terms: 'Your requests go to xAI under its rules for the API.',
    pages: { keys: 'grok_keys', terms: 'grok_terms' },
  },
  {
    name: 'On this PC', maker: '', program: '', key: 'local', hint: 'Private and free. Slower, and makes more mistakes.', signOut: '', keyHint: '', terms: '',
    pages: { keys: 'ollama', terms: 'ollama' },
  },
]
const busy = (c: Connecting | null) => c?.stage === 'install' || c?.stage === 'sign_in'

/** `simple`: only a card for each AI. */
export function Providers({ settings, save, run, simple }: Props & { simple?: boolean }) {
  const [now, setNow] = useState<Connecting | null>(null)
  const [open, setOpen] = useState<Provider | null>(null)
  const [group, setGroup] = useState<Group | null>(null)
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
  const tell: Run = open || group ? (p, background = false) => p.then(() => (background || setError(''), true), (e) => (setError(String(e)), false)) : run
  const all: Record<Provider, Status> = { claude_code: useStatus(tell, 'claude_code', now), api: useStatus(tell, 'api', now), chatgpt: useStatus(tell, 'chatgpt', now), openai_api: useStatus(tell, 'openai_api', now), gemini: useStatus(tell, 'gemini', now), grok: useStatus(tell, 'grok', now), local: useStatus(tell, 'local', now) }
  const connect = async (provider: Provider) => { if (await tell(call('connect', { provider }))) setNow({ provider, stage: 'sign_in', error: null }) }
  const part = (provider: Provider) => ({ g: GROUPS.find((g) => g.plan === provider || g.key === provider)!, status: all[provider], now, settings, save, run: tell, connect: () => connect(provider) })

  const page = (p: Provider) => p === 'local' ? <Local {...part(p)} error={error} /> : isPlan(p) ? <Plan {...part(p)} error={error} /> : <Key {...part(p)} error={error} />
  const pick = (p: Provider) => { setError(''); setOpen(p); if (isPlan(p) && all[p][0]?.installed && !all[p][0]?.connected) connect(p) }
  const start = (g: Group) => { setError(''); setOpen(g.plan ? null : g.key); setGroup(g) }
  if (simple) return (
    <>
      {GROUPS.map((g) => {
        const ways = [g.plan, g.key].filter((p) => p !== undefined)
        const on = ways.find((p) => all[p][0]?.connected && settings.provider === p), ready = on ?? ways.find((p) => all[p][0]?.connected)
        return (
          <section key={g.key} data-on={!!on} aria-labelledby={`p-${g.key}`}>
            <h2 id={`p-${g.key}`}>{g.name}</h2>
            <p role="status">{!ready ? ways.some((p) => !all[p][0] && all[p][1]) ? 'Checking' : g.plan ? 'With your account or an API key.' : g.hint : isPlan(ready) ? ['Connected', planName(all[ready][0])].filter(Boolean).join(', ') : ready === 'local' ? 'Ready' : 'API key saved, billed by use'}</p>
            <div className="row">
              {ready && !on ? <button aria-label={`Use ${g.name}`} onClick={() => save({ provider: ready })}>Use this</button>
                : <button aria-label={`${on ? 'Change' : 'Set up'} ${g.name}`} aria-haspopup="dialog" onClick={() => start(g)}>{on ? 'Change' : 'Set up'}</button>}
              {on && <span className="ok"><Icon name="check" />In use</span>}
            </div>
          </section>
        )
      })}
      {group && (
        <Dialog title={open && group.plan ? NAMES[open] : `Set up ${group.name === 'On this PC' ? 'a model on this PC' : group.name}`} className="ai" onClose={() => { setGroup(null); setOpen(null) }}>
          {open ? page(open) : (
            <div className="ways">
              <button autoFocus onClick={() => pick(group.plan!)}><b>My {group.name} account</b><small>Included in your subscription. You sign in with {group.maker}.</small></button>
              <button onClick={() => pick(group.key)}><b>API key</b><small>Billed separately by {group.maker}, by use.</small></button>
            </div>
          )}
          <p className="hint">{group.key === 'local' ? 'It' : group.name} sees your words and your screen while it works on a task.</p>
          {open && group.plan && <button className="link" onClick={() => { setError(''); setOpen(null) }}>Choose another way</button>}
        </Dialog>
      )}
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
        <Field label="Use" hint="A plan is included in your subscription. An API key is billed separately, by use. A model on this PC is free.">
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
        <Switch label="Go on with paid credits when my plan runs out" hint="When off, Skyjet stops and tells you." more="This is about credits in your Claude or ChatGPT account. Skyjet never moves from a plan to an API key by itself." checked={settings.paid_extra} disabled={!isPlan(used)} onChange={(paid_extra) => save({ paid_extra })} />
        {used === 'chatgpt' ? <Field label="Listening" hint="Your voice is sent to OpenAI whenever Skyjet hears speech. This PC listens along, so “stop” never waits."><span className="quiet-text">ChatGPT</span></Field>
          : <CloudListening settings={settings} save={save} run={run} />}
      </section>
      {open && (
        <Dialog key={open} title={NAMES[open]} className="ai" onClose={() => setOpen(null)}>
          {page(open)}
        </Dialog>
      )}
    </>
  )
}

export const NAMES: Record<Provider, string> = { claude_code: 'Claude plan', api: 'Claude API key', chatgpt: 'ChatGPT plan', openai_api: 'OpenAI API key', gemini: 'Gemini API key', grok: 'Grok API key', local: 'Model on this PC' }
const isPlan = (p: Provider) => p === 'claude_code' || p === 'chatgpt'

/** Loads again when a sign-in ends or the provider changes. */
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

export const planName = (st: ProviderStatus | null) => st?.plan && `${st.plan[0]!.toUpperCase()}${st.plan.slice(1)} plan`
const waitText = (g: Group, stage: Connecting['stage']) => (stage === 'install' ? `Installing ${g.program}. Follow the window that opened.` : `Finish the sign-in ${g.plan === 'chatgpt' ? 'in your browser' : 'in the window that opened'}.`)

/** How the one in use stands, in a few words. */
function brief({ g, status: [st, checking], now }: PartProps, provider: Provider): { text: string; bad?: boolean } {
  if (now?.provider === provider && busy(now)) return { text: now.stage === 'install' ? `Installing ${g.program}` : 'Waiting for you to sign in' }
  if (!st) return checking ? { text: 'Checking' } : { text: 'Could not check', bad: true }
  if (!st.connected) return { text: 'Not connected', bad: true }
  if (provider === 'local') return { text: 'Runs on this PC' }
  if (!isPlan(provider)) return st.installed ? { text: 'Connected, billed by use' } : { text: `Needs ${g.program}`, bad: true }
  const used = st.usage?.windows.find((w) => w.used_percent !== null)
  const out = !!st.usage?.exhausted
  return { text: ['Connected', planName(st), out ? 'allowance used up' : used && `${Math.round(used.used_percent!)}% used`].filter(Boolean).join(', '), bad: out }
}

function Rules({ g, run, children }: Pick<PartProps, 'g' | 'run'> & { children?: React.ReactNode }) {
  return <More title={`${g.maker}’s rules for this`}>{children}{g.terms} <button className="link" onClick={() => run(call('open_page', { page: g.pages.terms }))}>Read the terms</button></More>
}

/** The top of a popup: who pays, how it stands, what went wrong. */
function Standing({ status: [st, checking, reload], pays, text, error }: Pick<PartProps, 'status'> & { pays: string; text: string; error?: string | null | false }) {
  return (
    <>
      <p className="hint">{pays}</p>
      <p className="ok" role="status">{st?.connected && <Icon name="check" />}{st ? text : checking ? 'Checking' : 'Skyjet could not check this.'}</p>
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
            <UseThis provider={g.plan!} settings={settings} save={save} />
            <button disabled={checking} onClick={reload}>{checking ? 'Checking' : 'Check again'}</button>
            <button onClick={connect}>Switch account</button>
            <Confirm label="Disconnect" ask={g.signOut} action="Disconnect" onConfirm={() => run(call('disconnect', { provider: g.plan! })).then(reload)} />
          </div>
        </>
      ) : (
        <>
          <p className="quiet-text">{g.hint}</p>
          <div className="row">
            <button className="primary" onClick={connect}>{st.installed ? `Connect ${g.name}` : `Install ${g.program} and connect ${g.name}`}</button>
            {!st.installed && <button className="link" onClick={() => run(call('open_page', { page: g.pages.install! }))}>Install it yourself</button>}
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
      <Standing status={status} pays={`Billed separately by ${g.maker}, by use`} error={error} text={st?.connected ? KEY_SAVED : 'Not connected'} />
      {st && (st.connected ? <SavedKey {...props} st={st}><UseThis provider={g.key} settings={settings} save={save} /></SavedKey> : <KeyForm {...props} />)}
      {!g.plan && <Rules g={g} run={props.run} />}
    </>
  )
}

function Local({ status, settings, save, run, error }: PartProps & { error: string }) {
  const [st, checking, reload] = status
  return (
    <>
      <Standing status={status} pays="Free. What a task needs stays on this PC." error={error} text={st?.connected ? settings.provider === 'local' ? 'Ready and in use' : 'Ready' : st?.installed ? 'It runs, but has no model that can use tools' : 'No program for local models is running'} />
      {st?.connected && settings.provider === 'local' && <Field label="Model"><ModelPicker settings={settings} save={save} /></Field>}
      {st && !st.connected && <p className="quiet-text">{st.installed ? 'Get one that can, such as qwen3 in Ollama, then check again.' : 'Skyjet works with Ollama and LM Studio. Install one, get a model that can use tools, such as qwen3, and start it.'}</p>}
      <p className="hint">It needs a strong PC: 16 GB of memory runs only small models, which are slow and often get longer tasks wrong.</p>
      {st && (
        <div className="row">
          {st.connected && <UseThis provider="local" settings={settings} save={save} />}
          {!st.installed && <button className="primary" onClick={() => run(call('open_page', { page: 'ollama' }))}>Get Ollama</button>}
          <button disabled={checking} onClick={reload}>{checking ? 'Checking' : 'Check again'}</button>
        </div>
      )}
    </>
  )
}

/** `children`: what else can be done with it. */
function SavedKey({ g, st, status: [, , reload], run, children }: PartProps & { st: ProviderStatus; children: React.ReactNode }) {
  const remove = <Confirm label="Remove key" ask="Remove the saved key?" action="Remove" onConfirm={() => run(call('disconnect', { provider: g.key })).then(reload)} />
  return (
    <>
      {!st.installed && <p className="why"><Icon name="warning" /><span>This also needs {g.program}. <button className="link" onClick={() => run(call('open_page', { page: g.pages.install! }))}>Install it</button></span></p>}
      <AiUsage st={st} />
      <div className="row">{children}{remove}</div>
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
          <small>{[w.used_percent !== null && `${Math.round(w.used_percent)}% used`, w.resets_at ? resets(w.resets_at) : w.resets && `resets ${w.resets}`].filter(Boolean).join(', ')}</small>
        </div>
      ))}
      {u?.exhausted && <p className="why"><Icon name="warning" />{u.paid ? 'Your allowance is used up. Your account has paid credits, which Skyjet uses only if you allow it in Settings, AI.' : 'Your allowance is used up.'}</p>}
      {st.connected && st.usage === null && st.cost === null && <p className="hint">Usage appears here after the first request.</p>}
      {st.cost !== null && st.cost > 0 && <p className="hint">About ${st.cost < 0.01 ? 'less than 0.01' : st.cost.toFixed(2)} since Skyjet started. This is an estimate, not your bill.</p>}
      {st.last_limit && <p className="hint">Last limit message, {new Date(st.last_limit[0] * 1000).toLocaleString([], { dateStyle: 'short', timeStyle: 'short' })}: {st.last_limit[1]}</p>}
    </>
  )
}
