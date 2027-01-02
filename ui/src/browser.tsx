import { Fragment, useEffect, useState } from 'react'
import { MAC } from './icons'
import { call } from './ipc'
import logo from './logo.png'
import { type Props, useLoad } from './settings'
import { Confirm, Icon } from './shared'

const NAMES: Record<string, string> = { chrome: 'Chrome', msedge: 'Edge', brave: 'Brave', vivaldi: 'Vivaldi', opera: 'Opera', chromium: 'Chromium', arc: 'Arc' }
const OFFERED: [string, string][] = [['chrome', 'chrome://extensions'], ['msedge', 'edge://extensions']]

/** The extension is the user's own step: nothing is written for browsers before the button is pressed. */
export function Extensions({ run, simple }: Pick<Props, 'run'> & { simple?: boolean }) {
  const [st, reload] = useLoad(run, () => call('browser_status'))
  const [more, setMore] = useState(false)
  const [adding, setAdding] = useState('')
  const linked = [...new Set(st?.connected)]
  const others = OFFERED.filter(([b]) => !linked.includes(b))
  // It connects while the user is in the browser.
  useEffect(() => {
    const t = setInterval(reload, 3000)
    return () => clearInterval(t)
  }, [])
  useEffect(() => { if (linked.includes(adding)) { setAdding(''); setMore(false) } }, [linked.includes(adding)])
  const add = (browser: string, folder: string) => run((async () => {
    // First, while this window still has the keyboard.
    await navigator.clipboard.writeText(folder)
    await call('browser_allow', { on: true })
    setAdding(browser)
    await call('browser_show', { browser })
  })()).then(reload)
  return (
    <>
      <section className="ext">
        <div className="row">
          <img className="mark" src={logo} alt="" />
          <div className="text"><strong>Skyjet for your browser</strong><span className="quiet-text">It sees and uses web pages faster.</span></div>
          {st?.allowed && <Confirm label="Remove" ask="Stop using the extension?" action="Remove" onConfirm={() => { setAdding(''); run(call('browser_allow', { on: false })).then(reload) }} />}
        </div>
        <div role="status">{linked.map((b) => <div key={b} className="row at"><span>{NAMES[b] ?? b}</span><span className="spacer" /><span className="ok"><Icon name="check" />Connected</span></div>)}</div>
        {st && (!linked.length || more) && others.map(([b, address]) => (
          <Fragment key={b}>
            <div className="row at"><span>{NAMES[b]}</span><span className="spacer" /><button className={linked.length || adding ? '' : 'primary'} aria-label={`${b === adding ? 'Open again' : 'Add'}: ${NAMES[b]}`} onClick={() => add(b, st.folder)}>{b === adding ? 'Open again' : 'Add'}</button></div>
            {b === adding && (
              <ol>
                <li>In {NAMES[b]}, type <strong>{address}</strong> at the top and press Enter.</li>
                <li>Switch on <strong>Developer mode</strong>.</li>
                {MAC
                  ? <li>Press <strong>Load unpacked</strong>, then <strong>⌘⇧G</strong>, <strong>⌘V</strong> and <strong>Enter</strong>, then <strong>Select</strong>.</li>
                  : <li>Press <strong>Load unpacked</strong>, then <strong>Ctrl+V</strong>, then <strong>Select Folder</strong>.</li>}
              </ol>
            )}
          </Fragment>
        ))}
        {linked.length > 0 && !more && others.length > 0 && <div className="row at"><button className="quiet" onClick={() => setMore(true)}>Add to another browser</button></div>}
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
    </>
  )
}
