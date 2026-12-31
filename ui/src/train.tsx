import { useEffect, useRef, useState } from 'react'
import { call, onUiEvent } from './ipc'
import { said } from './logic'
import { Dialog, Icon, Problem } from './shared'

const LINES = [
  'Open YouTube and play some music',
  'Search for a good restaurant near me',
  'Write a short message to my best friend',
  'Turn the volume down a little bit',
  'What is the weather going to be tomorrow',
  'Scroll down and click on the first result',
  'Take a picture of my screen and save it',
  'Close this window and go back to my work',
  'Show me the cheapest flight for next week',
  'Remind me to call my mother this evening',
  'Read this page and tell me the main points',
  'Thank you, that is all for today',
]

const NOTHING = { last: '', all: '' }

/** Learns the user's voice from lines read aloud. `onClose` comes when it is saved, or given up. */
export function Training({ onClose }: { onClose: () => void }) {
  const [at, setAt] = useState(-1)
  /** What was heard last, and all that was heard for this line: a pause for breath begins a new text. */
  const [heard, setHeard] = useState(NOTHING)
  const [ticked, setTicked] = useState(false)
  const [saved, setSaved] = useState(false)
  const [error, setError] = useState('')
  const box = useRef<HTMLDivElement>(null)
  const on = at >= 0 && at < LINES.length
  const over = at === LINES.length

  useEffect(() => {
    if (!on) return
    let current = true
    const off = onUiEvent((e) => { if (current && e.type === 'partial') setHeard((h) => (e.text ? { last: e.text, all: `${h.all} ${e.text}` } : h)) })
    call('train_voice', { on: true }).catch((e) => { if (current) { setError(String(e)); setAt(-1) } })
    return () => { current = false; off.then((f) => f()) }
  }, [on])
  // Also when the popup is closed half-way.
  useEffect(() => () => { call('train_voice', { on: false }).catch(() => {}) }, [])
  useEffect(() => {
    if (!on || ticked || !said(LINES[at]!, heard.all)) return
    setTicked(true)
    call('keep_voice_line').catch((e) => setError(String(e)))
  }, [on, at, heard, ticked])
  useEffect(() => {
    if (!ticked) return
    const t = setTimeout(() => { setTicked(false); setHeard(NOTHING); setAt((i) => i + 1) }, 900)
    return () => clearTimeout(t)
  }, [ticked])
  useEffect(() => {
    if (!over) return
    let current = true
    call('finish_voice').then(() => { if (current) setSaved(true) }, (e) => { if (current) { setError(String(e)); setAt(-1) } })
    return () => { current = false }
  }, [over])
  useEffect(() => {
    if (!saved) return
    const t = setTimeout(() => box.current?.closest('dialog')?.close(), 1600)
    return () => clearTimeout(t)
  }, [saved])

  return (
    <Dialog title="Teach Skyjet your voice" className="train" onClose={onClose}>
      <div ref={box}>
        {error && <Problem>{error}</Problem>}
        {at < 0 ? (
          <>
            <p>Read {LINES.length} short lines aloud, in a quiet place. Each one gets a tick when Skyjet hears it. It takes about a minute.</p>
            <p className="hint">Skyjet then knows your voice from other people’s. It keeps a voice profile, which is biometric data, on this PC only. No recording is saved, and you can delete the profile at any time.</p>
            <div className="row end"><button className="primary" autoFocus onClick={() => { setError(''); setHeard(NOTHING); setAt(0) }}>I agree, start</button></div>
          </>
        ) : over ? (
          <p className="read-line" role="status">{saved ? <><Icon name="check" /> Done. Skyjet knows your voice.</> : 'Saving'}</p>
        ) : (
          <>
            <progress aria-label="Lines read" max={LINES.length} value={at + (ticked ? 1 : 0)} />
            <p className="hint">Say this, {at + 1} of {LINES.length}</p>
            <p className="read-line" aria-live="polite">{ticked && <Icon name="check" />} {LINES[at]}</p>
            <div className="row">
              <span className="hint" role="status">{ticked ? 'Correct' : heard.last ? `I heard “${heard.last}”` : 'Listening'}</span>
              <span className="spacer" />
              <button disabled={ticked} onClick={() => { setHeard(NOTHING); setAt(at + 1) }}>Skip</button>
            </div>
          </>
        )}
      </div>
    </Dialog>
  )
}
