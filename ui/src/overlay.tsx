import { useEffect, useState } from 'react'
import { watchOrigin, type Point } from './ipc'
import { plain, toCss, visible } from './logic'
import { useSkyfall } from './shared'

export function Overlay() {
  const { s } = useSkyfall()
  const [origin, setOrigin] = useState<Point | null>(null)
  const [, redraw] = useState(0)

  useEffect(() => {
    let off = () => {}
    let dead = false
    watchOrigin(setOrigin).then((un) => (dead ? un() : (off = un)))
    const resize = () => redraw((n) => n + 1)
    addEventListener('resize', resize)
    return () => { dead = true; off(); removeEventListener('resize', resize) }
  }, [])

  // devicePixelRatio, not Tauri's scaleFactor: WebView2 also multiplies in the Windows text-size setting.
  const marks = origin ? s.marks.map((m) => ({ ...m, rect: toCss(m.rect, origin, devicePixelRatio) })).filter((m) => visible(m.rect, innerWidth, innerHeight)) : []
  const notes = marks.filter((m) => m.shape === 'note')
  return (
    <>
      {(s.state === 'executing' || s.state === 'recovering') && <div className="edge">Skyfall is working{s.settings && <span>{plain(s.settings.stop_shortcut)} to stop</span>}</div>}
      <div className="notes">{notes.map((m, i) => <p key={i} className="note">{m.label}</p>)}</div>
      {marks.filter((m) => m.shape !== 'note').map((m, i) => {
        const { x, y, w, h } = m.rect
        const arrow = m.shape === 'arrow'
        const above = y > 80
        const right = x + w / 2 > innerWidth / 2
        const cx = Math.min(innerWidth - 8, Math.max(8, x + w / 2))
        return (
          <div key={i}>
            {arrow
              ? <svg className="arrow" style={{ left: cx - 8, top: above ? y - 44 : y + h + 4 }} width="16" height="40" viewBox="0 0 16 40">
                  <path d={above ? 'M8 0V37M2 30l6 7 6-7' : 'M8 40V3M2 10l6-7 6 7'} /><path d={above ? 'M8 0V37M2 30l6 7 6-7' : 'M8 40V3M2 10l6-7 6 7'} />
                </svg>
              : <div className="box" style={{ left: x, top: y, width: w, height: h }} />}
            {m.label && (
              <div className="tag" style={{
                left: Math.min(innerWidth - 8, Math.max(8, arrow ? cx : right ? x + w : x)),
                top: above ? y - (arrow ? 48 : 6) : y + h + (arrow ? 48 : 6),
                // Labels near the right edge grow leftwards so they stay on the monitor.
                translate: `${right ? '-100%' : '0'} ${above ? '-100%' : '0'}`,
              }}>{m.label}</div>
            )}
          </div>
        )
      })}
    </>
  )
}
