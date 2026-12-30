import { useEffect, useState } from 'react'
import { call, type Connected } from './ipc'
import { Fold, More, useLoad, type Props } from './settings'
import { Confirm, Icon, type Run } from './shared'

type PartProps = { st: Connected; run: Run; reload: () => void }
const Problem = ({ children }: { children: React.ReactNode }) => <p className="why" role="alert"><Icon name="warning" /><span>{children}</span></p>
const Input = ({ label, secret, value, onChange }: { label: string; secret?: boolean; value: string; onChange: (v: string) => void }) => (
  <input type={secret ? 'password' : 'text'} aria-label={label} placeholder={label} autoComplete="off" spellCheck={false} value={value} onChange={(e) => onChange(e.target.value)} />
)

/** Services Skyfall reaches directly instead of clicking through their pages. */
export function Connections({ run }: Props) {
  const [st, reload] = useLoad(run, () => call('connections'))
  const waiting = st?.signing?.stage === 'sign_in'
  useEffect(() => {
    if (!waiting) return
    const t = setInterval(reload, 700)
    return () => clearInterval(t)
  }, [waiting])
  if (!st) return <p className="hint">Checking</p>
  const part = { st, run, reload }
  return (
    <>
      <p className="lead">Faster and more reliable than clicking through the website. Without a connection, Skyfall clicks as before.</p>
      <section>
        <Google service="gmail" name="Gmail" hint="Search and read mails, write drafts, send." {...part} />
        <Google service="calendar" name="Google Calendar" hint="See, add, change and delete events in your main calendar." {...part} />
        <WhatsApp {...part} />
      </section>
      <More title="Privacy">Sending, inviting, and changing or deleting events ask for your yes first, unless you chose “Never ask” in Privacy. What Skyfall reads for a request goes to the AI provider you selected. The sign-ins are kept in Windows Credential Manager.</More>
    </>
  )
}

function Google({ service, name, hint, st, run, reload }: PartProps & { service: 'gmail' | 'calendar'; name: string; hint: string }) {
  const [id, setId] = useState('')
  const [secret, setSecret] = useState('')
  const [fresh, setFresh] = useState(false)
  const [me, other] = [st[service], st[service === 'gmail' ? 'calendar' : 'gmail']]
  const mine = st.signing?.service === service ? st.signing : null
  const waiting = mine?.stage === 'sign_in'
  const form = !st.client || (fresh && !other.connected)
  const problem = !waiting && ((mine?.stage === 'failed' && mine.error) || (!me.connected && me.problem))
  async function connect(e?: React.FormEvent) {
    e?.preventDefault()
    if (await run(call('connect_google', { service, id: form ? id.trim() : null, secret: form ? secret.trim() : null }))) { setSecret(''); setFresh(false) }
    reload()
  }
  return (
    <Fold label={name} hint={waiting ? 'Waiting for you to sign in' : me.connected ? `Connected, ${me.account}` : hint}>
      {problem && <Problem>{problem}</Problem>}
      {waiting ? (
        <div className="row"><span role="status">Finish signing in in your browser.</span><button onClick={() => run(call('cancel_connection')).then(reload)}>Cancel</button></div>
      ) : me.connected ? (
        <Confirm label="Disconnect" ask={other.connected ? 'Google ends Gmail and Calendar together. Disconnect both?' : `Disconnect ${name}?`} action="Disconnect" onConfirm={() => run(call('disconnect_service', { service })).then(reload)} />
      ) : form ? (
        <>
          <p className="hint">Google asks for a client of your own. It is free, takes a few minutes and serves Gmail and Calendar.</p>
          <ol className="how">
            <li><button type="button" className="link" onClick={() => run(call('open_page', { page: 'google_client' }))}>Open Google’s setup for personal use</button> with the account you want to connect.</li>
            <li>Create a new project and choose “Desktop app” as the application type. If “AI-powered agent” is ticked, leave it: Skyfall is one. Accept the policy and press Continue.</li>
            <li>Copy the client ID and the client secret into the fields below.</li>
            <li><button type="button" className="link" onClick={() => run(call('open_page', { page: 'google_apis' }))}>Switch on the Gmail and Calendar APIs</button> in that same project, then press Connect.</li>
          </ol>
          <form className="row gap" onSubmit={connect}>
            <Input label="Client ID" value={id} onChange={setId} />
            <Input label="Client secret" secret value={secret} onChange={setSecret} />
            <button className="primary" disabled={!id.trim()}>Connect</button>
          </form>
        </>
      ) : (
        <div className="row">
          <button className="primary" onClick={() => connect()}>Connect</button>
          {!other.connected && <button className="link" onClick={() => setFresh(true)}>Use another client</button>}
        </div>
      )}
    </Fold>
  )
}

function WhatsApp({ st, run, reload }: PartProps) {
  const [f, setF] = useState({ token: '', number: '', business: '' })
  const [busy, setBusy] = useState(false)
  const me = st.whatsapp
  async function connect(e: React.FormEvent) {
    e.preventDefault()
    setBusy(true)
    if (await run(call('connect_whatsapp', f))) setF({ token: '', number: '', business: '' })
    setBusy(false)
    reload()
  }
  return (
    <Fold label="WhatsApp Business" hint={me.connected ? `Connected, ${me.account}` : 'Send from a business number. Not your personal WhatsApp.'}>
      {me.connected ? (
        <>
          <p className="hint">Disconnecting deletes the token from this PC. To end it at Meta too, revoke it there under Business settings, System users.</p>
          <Confirm label="Disconnect" ask="Disconnect WhatsApp Business?" action="Disconnect" onConfirm={() => run(call('disconnect_service', { service: 'whatsapp' })).then(reload)} />
        </>
      ) : (
        <>
          <p className="hint">Only for a number on Meta’s WhatsApp Business Platform. It can send, but not read chats.</p>
          <p className="hint">This can cost money: Meta may charge your account for each template, and for texts beyond its free allowance.</p>
          <ol className="how">
            <li><button type="button" className="link" onClick={() => run(call('open_page', { page: 'whatsapp_setup' }))}>Follow Meta’s guide</button> to create an app with WhatsApp.</li>
            <li>Create a system user and a token with whatsapp_business_messaging and whatsapp_business_management.</li>
            <li>Copy the token, the phone number ID and the account ID (Messaging or WhatsApp Business account) from “API Setup”.</li>
          </ol>
          <form className="row gap" onSubmit={connect}>
            <Input label="Access token" secret value={f.token} onChange={(token) => setF({ ...f, token })} />
            <Input label="Phone number ID" value={f.number} onChange={(number) => setF({ ...f, number })} />
            <Input label="Account ID" value={f.business} onChange={(business) => setF({ ...f, business })} />
            <button className="primary" disabled={busy || !f.token.trim() || !f.number.trim() || !f.business.trim()}>{busy ? 'Checking' : 'Connect'}</button>
          </form>
        </>
      )}
    </Fold>
  )
}
