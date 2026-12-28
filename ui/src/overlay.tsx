import { useEffect, useRef, useState } from 'react'
import { watchOrigin, type Point, type UiEvent } from './ipc'
import { glide, plain, toCss, visible } from './logic'
import { useSkyfall } from './shared'

export function Overlay() {
  const [origin, setOrigin] = useState<Point | null>(null)
  const [pointer, setPointer] = useState<Extract<UiEvent, { type: 'pointer' }> | null>(null)
  const { s } = useSkyfall((e) => { if (e.type === 'pointer') setPointer(e) })
  const working = s.state !== 'idle' && s.state !== 'listening' && s.state !== 'completed' && s.state !== 'failed' && s.state !== 'cancelled'
  useEffect(() => { if (!working) setPointer(null) }, [working])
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
      {origin && pointer && <Pointer origin={origin} at={pointer} />}
    </>
  )
}

/** The AI's own pointer: glides to where it acts and shows the press. The person's pointer stays theirs. */
function Pointer({ origin, at }: { origin: Point; at: { x: number; y: number; to: [number, number] | null; press: boolean } }) {
  const el = useRef<HTMLDivElement>(null)
  const last = useRef<Point | null>(null)
  useEffect(() => {
    const css = (x: number, y: number) => ({ x: (x - origin.x) / devicePixelRatio, y: (y - origin.y) / devicePixelRatio })
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches
    const stops = [css(at.x, at.y), ...(at.to ? [css(...at.to)] : [])]
    // It appears a little below its first target, so that it is seen coming.
    let from = last.current ?? { x: stops[0]!.x + 60, y: stops[0]!.y + 80 }
    let gone = false
    ;(async () => {
      for (const [i, to] of stops.entries()) {
        const move = el.current!.animate({ translate: [`${from.x}px ${from.y}px`, `${to.x}px ${to.y}px`] }, { duration: still ? 0 : glide(from, to), easing: 'cubic-bezier(0.3, 0, 0.1, 1)', fill: 'forwards' })
        await move.finished.catch(() => {})
        if (gone) return
        last.current = from = to
        if (at.press && i === 0) el.current?.querySelector('i')?.animate({ scale: [0.2, 1.5], opacity: [0.75, 0] }, { duration: 420, easing: 'ease-out' })
      }
    })()
    return () => { gone = true; const now = el.current && getComputedStyle(el.current).translate.split(' ').map(parseFloat); if (now?.length === 2) last.current = { x: now[0]!, y: now[1]! } }
  }, [at, origin])
  return (
    <div ref={el} className="pointer" aria-hidden="true"><i />
      <svg width="26" height="28" viewBox="0 0 26 28"><path d="M3 2.5 22.5 13.2 13.6 15.6 9.2 24.2Z" /></svg>
    </div>
  )
}
