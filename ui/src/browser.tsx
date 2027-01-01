import { useEffect } from 'react'
import { call } from './ipc'
import { Orb } from './orb'
import { type Props, useLoad } from './settings'
import { Confirm, Icon } from './shared'

const NAMES: Record<string, string> = { chrome: 'Chrome', msedge: 'Edge', brave: 'Brave', vivaldi: 'Vivaldi', opera: 'Opera' }

/** The extension is the user's own step: nothing is written for browsers before the button is pressed. */
export function Extensions({ run, simple }: Pick<Props, 'run'> & { simple?: boolean }) {
  const [st, reload] = useLoad(run, () => call('browser_status'))
  const linked = [...new Set(st?.connected.map((b) => NAMES[b] ?? b))].join(' and ')
  // It connects while the user is in the browser.
  useEffect(() => {
    const t = setInterval(reload, 3000)
    return () => clearInterval(t)
  }, [])
  const allow = (on: boolean) => run(call('browser_allow', { on })).then(reload)
  return (
    <>
      <section className="ext">
        <div className="row">
          <span className="mark"><Orb state="idle" listening={false} /></span>
          <div className="text"><strong>Skyjet for your browser</strong><span className="quiet-text">Skyjet can use web pages without it. With it, it sees and uses them faster.</span></div>
          {st && !st.allowed && <button className="primary" onClick={() => allow(true)}>Set up</button>}
          {st?.allowed && <Confirm label="Remove" ask="Stop using the extension?" action="Remove" onConfirm={() => allow(false)} />}
        </div>
        {['chrome', 'msedge'].map((b) => { const on = st?.connected.includes(b); return (
          <div key={b} className="row at"><span>{NAMES[b]}</span><span className="spacer" /><span className={on ? 'ok' : 'quiet-text'}>{on && <Icon name="check" />}{!st ? 'Checking' : on ? 'Connected' : 'Not connected'}</span></div>
        ) })}
      </section>
      {!simple && (
        <section>
          <h2>What it does</h2>
          <ul className="does">
            <li><Icon name="pulse" /><span>Tells Skyjet about a change on the page <strong>at once</strong>. Without it, that takes about half a second each time.</span></li>
            <li><Icon name="check" /><span>Lets Skyjet <strong>scroll, fill in and press</strong> things on the page directly, so long tasks go quicker.</span></li>
            <li><Icon name="lock" /><span>Works <strong>only while Skyjet looks at that window</strong>. It is off in private windows and never passes on passwords.</span></li>
          </ul>
        </section>
      )}
      {st?.allowed && (
        <section>
          <h2>{linked ? 'Add it to another browser' : 'Add it to your browser'}</h2>
          <ol>
            <li>Open <strong>chrome://extensions</strong> or <strong>edge://extensions</strong>.</li>
            <li>Switch on Developer mode.</li>
            <li>Choose “Load unpacked” and this folder: <strong className="folder">{st.folder}</strong></li>
            <li>Reload the pages that are open already.</li>
          </ol>
          <div className="row gap">
            <button onClick={() => run(call('browser_folder'))}>Show folder</button>
          </div>
        </section>
      )}
    </>
  )
}
