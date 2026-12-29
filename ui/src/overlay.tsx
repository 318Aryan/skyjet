import { useEffect, useMemo, useRef, useState, type RefObject } from 'react'
import { watchOrigin, type Mark, type Point, type Rect, type UiEvent } from './ipc'
import { closed, glide, stroke, toCss, visible } from './logic'
import { Arrow, Look } from './look'
import { useSkyfall } from './shared'

export function Overlay() {
  const [origin, setOrigin] = useState<Point | null>(null)
  const [pointer, setPointer] = useState<Extract<UiEvent, { type: 'pointer' }> | null>(null)
  const last = useRef<Point | null>(null)
  const settle = useRef(() => {})
  const { s } = useSkyfall((e) => {
    if (e.type === 'pointer') setPointer(e)
    if (e.type === 'overlay') setPointer(null)
    if (e.type === 'pointer' || e.type === 'settle') settle.current()
  })
  const working = s.state !== 'idle' && s.state !== 'listening' && s.state !== 'completed' && s.state !== 'failed' && s.state !== 'cancelled'
  useEffect(() => { if (!working) setPointer(null) }, [working])
  const [size, redraw] = useState(0)

  useEffect(() => {
    let off = () => {}
    let dead = false
    watchOrigin(setOrigin).then((un) => (dead ? un() : (off = un)))
    const resize = () => redraw((n) => n + 1)
    addEventListener('resize', resize)
    return () => { dead = true; off(); removeEventListener('resize', resize) }
  }, [])

  // devicePixelRatio, not Tauri's scaleFactor: WebView2 also multiplies in the Windows text-size setting.
  const [boxes, drawn, notes] = useMemo(() => {
    const marks = origin ? s.marks.map((m) => ({ ...m, rect: toCss(m.rect, origin, devicePixelRatio) })).filter((m) => visible(m.rect, innerWidth, innerHeight)) : []
    const drawn = marks.filter((m) => m.shape === 'arrow' || m.shape === 'path'), notes = marks.filter((m) => m.shape === 'note')
    return [marks.filter((m) => !drawn.includes(m) && !notes.includes(m)), drawn, notes]
  }, [s.marks, origin, size])
  return (
    <>
      {s.recording > 0 && <Recording seconds={s.recording} />}
      <div className="notes">{notes.map((m, i) => <Note key={i} text={m.label ?? ''} color={m.color} />)}</div>
      {/* What is drawn on the screen would not move with the view. */}
      <Look marks={boxes} zoom={!drawn.length} acting={!!pointer} last={last} settle={settle} />
      {drawn.map((m, i) => {
        if (m.shape === 'path') return <Path key={i} mark={m} points={(m.path ?? []).map(([x, y]) => toCss({ x, y, w: 0, h: 0 }, origin!, devicePixelRatio))} />
        const { x, y, w, h } = m.rect
        const above = y > 80
        const right = x + w / 2 > innerWidth / 2
        const cx = Math.min(innerWidth - 8, Math.max(8, x + w / 2))
        return (
          <div key={i} data-color={m.color ?? undefined}>
            <svg className="arrow" style={{ left: cx - 8, top: above ? y - 44 : y + h + 4 }} width="16" height="40" viewBox="0 0 16 40">
                  <path d={above ? 'M8 0V37M2 30l6 7 6-7' : 'M8 40V3M2 10l6-7 6 7'} /><path d={above ? 'M8 0V37M2 30l6 7 6-7' : 'M8 40V3M2 10l6-7 6 7'} />
                </svg>
            {m.label && (
              <div className="tag" style={{
                left: Math.min(innerWidth - 8, Math.max(8, cx)),
                top: above ? y - 48 : y + h + 48,
                // Labels near the right edge grow leftwards so they stay on the monitor.
                translate: `${right ? '-100%' : '0'} ${above ? '-100%' : '0'}`,
              }}>{m.label}</div>
            )}
          </div>
        )
      })}
      {origin && s.approval?.at && <Offer rect={toCss(s.approval.at, origin, devicePixelRatio)} reason={s.approval.reason} />}
      {origin && pointer && <Pointer origin={origin} at={pointer} last={last} />}
    </>
  )
}

/** On every monitor for as long as the screen is recorded, away from the orb at the top. The recording itself does not show it. */
function Recording({ seconds }: { seconds: number }) {
  const [left, setLeft] = useState(seconds)
  useEffect(() => { const end = Date.now() + seconds * 1000; const t = setInterval(() => setLeft(Math.max(0, Math.ceil((end - Date.now()) / 1000))), 200); return () => clearInterval(t) }, [seconds])
  return <div className="recording" role="timer"><i />Recording the screen, {left} s<span>Esc twice stops it</span></div>
}

/** A line drawn by the AI. Its label is past the end, for a closed one above it; a single point is only the label. */
function Path({ mark: { rect: r, label, color, width }, points }: { mark: Mark; points: Point[] }) {
  const end = points.at(-1)!, before = points.at(-2)
  const loop = closed(points)
  const { x, y } = loop ? { x: r.x + r.w / 2, y: r.y } : end
  const down = !loop && !!before && end.y > before.y
  const d = stroke(points), w = width === 'thin' ? 3 : width === 'thick' ? 10 : 5
  // Percentages are of the label itself: it stays on the monitor whatever its size.
  const inside = (want: string, at: number, size: number) => `clamp(${8 - at}px, ${want}, calc(${size - 8 - at}px - 100%))`
  return (
    <div data-color={color ?? undefined}>
      {before && <svg className="path"><path d={d} strokeWidth={w + 3} /><path d={d} strokeWidth={w} /></svg>}
      {label && visible({ x, y, w: 1, h: 1 }, innerWidth, innerHeight) && (
        <div className="tag" style={{ left: x, top: y, translate: `${inside('-50%', x, innerWidth)} ${inside(!before ? '-50%' : down ? `${w + 6}px` : `calc(-100% - ${w + 6}px)`, y, innerHeight)}` }}>{label}</div>
      )}
    </div>
  )
}

/** The AI's own pointer: glides to where it acts and shows the press. The person's pointer stays theirs. */
function Pointer({ origin, at, last }: { origin: Point; last: RefObject<Point | null>; at: { x: number; y: number; to: [number, number] | null; press: boolean } }) {
  const el = useRef<HTMLDivElement>(null)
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
      <Arrow />
    </div>
  )
}

/** Lines that begin with a tick are done. */
const Note = ({ text, color }: { text: string; color?: string | null }) => (
  <div className="note" data-color={color ?? undefined}>{text.split('\n').map((l, i) => { const done = /^\s*(✓|✔|\[x\])\s*/i.exec(l); return <p key={i} data-done={!!done}>{done ? l.slice(done[0].length) : l}</p> })}</div>
)

/** At the button itself, while Skyfall waits. It never sends by itself: when the ring is full, it goes on waiting. */
function Offer({ rect, reason }: { rect: Rect; reason: string }) {
  if (!visible(rect, innerWidth, innerHeight)) return null
  const word = /"\s*([\p{L}]+)/u.exec(reason)?.[1]?.toLowerCase() ?? 'send'
  const above = rect.y > 48
  return (
    <div className="offer" style={{ left: Math.min(innerWidth - 210, Math.max(8, rect.x + rect.w * 0.45)), top: above ? rect.y - 30 : rect.y + rect.h + 4 }}>
      <svg width="20" height="20" viewBox="0 0 20 20"><circle cx="10" cy="10" r="7.5" /><circle cx="10" cy="10" r="7.5" pathLength="1" /></svg>Tab to {word} now
    </div>
  )
}
