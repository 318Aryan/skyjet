import { useEffect } from 'react'
import { call } from './ipc'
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
      {!simple && <p className="lead">Lets Skyjet see a page change at once, not half a second later. Optional.</p>}
      <section className="ext">
        {['chrome', 'msedge'].map((b) => { const on = st?.connected.includes(b); return (
          <div key={b} data-on={on}><strong>{NAMES[b]}</strong><span className={on ? 'ok' : 'quiet-text'}>{on && <Icon name="check" />}{!st ? 'Checking' : on ? 'Connected' : 'Not connected'}</span></div>
        ) })}
      </section>
      {st && !st.allowed && <button className="primary" onClick={() => allow(true)}>Set up the extension</button>}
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
            <Confirm label="Remove" ask="Stop using the extension?" action="Remove" onConfirm={() => allow(false)} />
          </div>
        </section>
      )}
      {!simple && <p className="hint">Works only while Skyjet looks at that window. It leaves out private windows and password fields.</p>}
    </>
  )
}
