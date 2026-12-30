import { useEffect } from 'react'
import { call } from './ipc'
import { Fold, type Props, useLoad } from './settings'
import { Confirm } from './shared'

const NAMES: Record<string, string> = { chrome: 'Chrome', msedge: 'Edge', brave: 'Brave', vivaldi: 'Vivaldi', opera: 'Opera' }

/** The extension is the user's own step: nothing is written for browsers before the button is pressed. */
export function Browser({ run }: Pick<Props, 'run'>) {
  const [st, reload] = useLoad(run, () => call('browser_status'))
  const linked = [...new Set(st?.connected.map((b) => NAMES[b] ?? b))].join(' and ')
  // It connects while the user is in the browser.
  useEffect(() => {
    const t = setInterval(reload, 3000)
    return () => clearInterval(t)
  }, [])
  const allow = (on: boolean) => run(call('browser_allow', { on })).then(reload)
  return (
    <Fold label="Browser" hint={!st ? 'Checking' : linked ? `Connected to ${linked}.` : 'Not connected. An extension lets Skyfall see changes in a page sooner.'}>
      <p className="hint">Skyfall reads and presses things in Chrome and Edge without this too, but hears of new parts of a page about half a second late. The extension tells it at once, only while Skyfall looks at that window. It leaves out private windows and what is in password fields, and talks to nothing but Skyfall on this PC.</p>
      {!st?.allowed ? <button className="primary" disabled={!st} onClick={() => allow(true)}>Set up the extension</button> : (
        <>
          {!linked && <ol>
            <li>In Chrome open <strong>chrome://extensions</strong>, in Edge <strong>edge://extensions</strong>.</li>
            <li>Switch on Developer mode.</li>
            <li>Choose “Load unpacked” and this folder: <strong style={{ userSelect: 'text', overflowWrap: 'anywhere' }}>{st.folder}</strong></li>
            <li>Reload the pages that are open already.</li>
          </ol>}
          <div className="row gap">
            <button onClick={() => run(call('browser_folder'))}>Show folder</button>
            <Confirm label="Remove" ask="Stop using the extension?" action="Remove" onConfirm={() => allow(false)} />
          </div>
        </>
      )}
    </Fold>
  )
}
