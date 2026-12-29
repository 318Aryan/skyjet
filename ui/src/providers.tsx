import { useEffect, useRef, useState } from 'react'
import { call, type Connecting, type Page, type Provider, type ProviderStatus } from './ipc'
import { resets } from './logic'
import { Field, Fold, More, Switch, type Props } from './settings'
import { Confirm, Icon, ModelPicker, type Run } from './shared'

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
  const waiting = busy(now)
  useEffect(() => {
    let current = true
    const look = () => call('connecting').then((c) => { if (current) setNow(c) }, () => {})
    look()
    const t = waiting ? setInterval(look, 700) : undefined
    return () => { current = false; clearInterval(t) }
  }, [waiting])

  const onPlan = settings.provider === 'claude_code' || settings.provider === 'chatgpt'
  return (
    <>
      {!simple && <p className="lead">For tasks with several steps. Everyday commands work without it.</p>}
      {GROUPS.map((g) => (
        <section key={g.plan} aria-labelledby={`p-${g.plan}`}>
          <h2 id={`p-${g.plan}`} className={simple ? 'sr' : undefined}>{g.name}</h2>
          <Plan g={g} settings={settings} save={save} run={run} now={now} simple={simple} connect={async () => { if (await run(call('connect', { provider: g.plan }))) setNow({ provider: g.plan, stage: 'sign_in', error: null }) }} />
          {!simple && <Key g={g} settings={settings} save={save} run={run} now={now} />}
        </section>
      ))}
      {simple && <Fold label="Use an API key instead" hint="Billed by use, separately from a plan.">{GROUPS.map((g) => <Key key={g.key} g={g} settings={settings} save={save} run={run} now={now} />)}</Fold>}
      {!simple && <section>
        <Field label="Model" hint="Smaller models answer sooner. Larger ones manage harder tasks."><ModelPicker settings={settings} save={save} /></Field>
        <Switch label="Go on with paid credits when my plan runs out" hint="When off, Skyfall stops and tells you." more="This is about credits in your Claude or ChatGPT account. Skyfall never moves from a plan to an API key by itself." checked={settings.paid_extra} disabled={!onPlan} onChange={(paid_extra) => save({ paid_extra })} />
      </section>}
    </>
  )
}

export const NAMES: Record<Provider, string> = { claude_code: 'Claude plan', api: 'Anthropic API key', chatgpt: 'ChatGPT plan', openai_api: 'OpenAI API key' }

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

type RowProps = Props & { g: Group; now: Connecting | null }

function Pick({ provider, title, tag, connected, settings, save, children }: { provider: Provider; title: string; tag: string; connected: boolean; children: React.ReactNode } & Pick<Props, 'settings' | 'save'>) {
  const on = settings.provider === provider
  return (
    <div className="provider" data-on={on && connected}>
      <label>
        <input type="radio" name="provider" checked={on && connected} disabled={!connected} onChange={() => save({ provider })} />
        <span className="text"><b>{title}</b><small>{tag}</small></span>
      </label>
      <div className="about">{children}</div>
    </div>
  )
}

function Plan({ g, settings, save, run, now, connect, simple }: RowProps & { connect: () => void; simple?: boolean }) {
  const [st, checking, reload] = useStatus(run, g.plan, now)
  const mine = now?.provider === g.plan ? now : null
  const waiting = busy(mine)
  const plan = st?.plan && `${st.plan[0]!.toUpperCase()}${st.plan.slice(1)} plan`
  const problem = (mine?.error || st?.problem) && !waiting && <p className="why" role="alert"><Icon name="warning" />{mine?.error ?? st?.problem}</p>
  if (simple) return (
    <div className="item">
      <div className="field">
        <div><span>{g.name}</span><small role="status">{!st ? 'Checking' : waiting ? (mine!.stage === 'install' ? `Installing ${g.program}. Follow the window that opened.` : `Finish signing in ${g.plan === 'chatgpt' ? 'in your browser' : 'in the window that opened'}.`) : st.connected ? ['Connected', plan].filter(Boolean).join(', ') : g.hint}</small></div>
        <div className="row">
          {waiting ? <button onClick={() => run(call('cancel_connect'))}>Cancel</button>
            : st?.connected ? (settings.provider === g.plan ? <span className="ok"><Icon name="check" />In use</span> : <button onClick={() => save({ provider: g.plan })}>Use this</button>)
            : <button className="primary" disabled={!st} onClick={connect}>Connect</button>}
        </div>
      </div>
      {problem}
      {st && !st.connected && <More title={`${g.maker}’s rules for this`}>{!st.installed && `This also installs ${g.program}, ${g.maker}’s own program. `}{g.terms} <button className="link" onClick={() => run(call('open_page', { page: g.pages.terms }))}>Read the terms</button></More>}
    </div>
  )
  return (
    <Pick provider={g.plan} title={`My ${g.name} plan`} tag="Included in your subscription" connected={!!st?.connected} settings={settings} save={save}>
      {!st ? <p className="hint">Checking</p> : waiting ? (
        <>
          <p role="status">{mine!.stage === 'install' ? `Installing ${g.program}. Follow the window that opened.` : `Finish signing in ${g.plan === 'chatgpt' ? 'in your browser' : 'in the window that opened'}. This page updates by itself.`}</p>
          <button onClick={() => run(call('cancel_connect'))}>Cancel</button>
        </>
      ) : st.connected ? (
        <>
          <p className="ok" role="status"><Icon name="check" />{['Connected', st.account, plan].filter(Boolean).join(', ')}</p>
          <AiUsage st={st} />
          <div className="row gap">
            <button disabled={checking} onClick={reload}>{checking ? 'Checking' : 'Check again'}</button>
            <button onClick={connect}>Switch account</button>
            <Confirm label="Disconnect" ask={g.signOut} action="Disconnect" onConfirm={() => run(call('disconnect', { provider: g.plan })).then(reload)} />
          </div>
        </>
      ) : (
        <>
          <div className="row gap">
            <button className="primary" onClick={connect}>{st.installed ? `Connect ${g.name}` : `Install ${g.program} and connect ${g.name}`}</button>
            {!st.installed && <button className="link" onClick={() => run(call('open_page', { page: g.pages.install }))}>Install it yourself</button>}
          </div>
          <p className="hint">{g.hint}</p>
        </>
      )}
      {problem}
      <More title={`${g.maker}’s rules for this`}>{g.terms} <button className="link" onClick={() => run(call('open_page', { page: g.pages.terms }))}>Read the terms</button></More>
    </Pick>
  )
}

function Key({ g, settings, save, run, now }: RowProps) {
  const [st, , reload] = useStatus(run, g.key, now)
  const [key, setKey] = useState('')
  const [saving, setSaving] = useState(false)
  async function submit(e: React.FormEvent) {
    e.preventDefault()
    setSaving(true)
    if (await run(call('set_api_key', { provider: g.key, key: key.trim() }))) { setKey(''); await reload() }
    setSaving(false)
  }
  return (
    <Pick provider={g.key} title={`${g.maker} API key`} tag={`Billed separately by ${g.maker}, by use`} connected={!!st?.connected} settings={settings} save={save}>
      {!st ? <p className="hint">Checking</p> : st.connected ? (
        <>
          <p className="ok"><Icon name="check" />Key saved in Windows Credential Manager</p>
          {!st.installed && <p className="why"><Icon name="warning" />This also needs {g.program}. <button className="link" onClick={() => run(call('open_page', { page: g.pages.install }))}>Install it</button></p>}
          <AiUsage st={st} />
          <Confirm label="Remove key" ask="Remove the saved key?" action="Remove" onConfirm={() => run(call('disconnect', { provider: g.key })).then(reload)} />
        </>
      ) : (
        <details className="more"><summary>Use a key</summary>
          <form className="row gap" onSubmit={submit}>
            <input type="password" aria-label={`${g.maker} API key`} placeholder="Paste a key" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} />
            <button className="primary" disabled={!key.trim() || saving}>{saving ? 'Checking' : 'Save and use'}</button>
            <button type="button" className="link" onClick={() => run(call('open_page', { page: g.pages.keys }))}>Get a key</button>
          </form>
          <p>{g.keyHint}</p>
        </details>
      )}
    </Pick>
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
      {u?.exhausted && <p className="why"><Icon name="warning" />{u.paid ? 'Your allowance is used up. Your account has paid credits, which Skyfall uses only if you allow it below.' : 'Your allowance is used up.'}</p>}
      {st.connected && st.usage === null && st.cost === null && <p className="hint">Usage appears here after the first request.</p>}
      {st.cost !== null && st.cost > 0 && <p className="hint">About ${st.cost < 0.01 ? 'less than 0.01' : st.cost.toFixed(2)} since Skyfall started. This is an estimate, not your bill.</p>}
      {st.last_limit && <p className="hint">Last limit message, {new Date(st.last_limit[0] * 1000).toLocaleString([], { dateStyle: 'short', timeStyle: 'short' })}: {st.last_limit[1]}</p>}
    </>
  )
}
