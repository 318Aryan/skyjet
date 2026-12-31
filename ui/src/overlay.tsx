import { useEffect, useMemo, useRef, useState, type RefObject } from 'react'
import { call, onNative, watchOrigin, type Trip, type Mark, type Point, type Rect, type UiEvent } from './ipc'
import { RESTING, closed, entering, fitting, lean, outline, resting, spring, tip, toCss, visible, type Body } from './logic'
import { Arrow, Look } from './look'
import { useSkyfall } from './shared'

type Target = Extract<UiEvent, { type: 'pointer' }>

export function Overlay() {
  const [origin, setOrigin] = useState<Point | null>(null)
  const [target, setTarget] = useState<Target | null>(null)
  /** Out of the orb: led by `Look` from mark to mark, or by itself to what the AI presses. */
  const [out, setOut] = useState<'look' | 'act' | null>(null)
  const last = useRef<Point | null>(null)
  const trip = useRef<Trip>({ trip: 0, out: false, at: null })
  const settle = useRef(() => {})
  const here = (x: number, y: number) => ({ x: (x - origin!.x) / devicePixelRatio, y: (y - origin!.y) / devicePixelRatio })
  const home = () => (origin && trip.current.at ? here(...trip.current.at) : null)
  const { s } = useSkyfall((e) => {
    if (e.type === 'pointer') { setTarget(e); setOut('act') }
    if (e.type === 'overlay') {
      const box = e.marks.findLast((m) => m.shape === 'box')
      setTarget(null)
      // Every monitor has this page: those that do not show the mark must know, too, where the pointer is.
      if (box && origin && !visible(toCss(box.rect, origin, devicePixelRatio), innerWidth, innerHeight)) last.current = tip(toCss(box.rect, origin, devicePixelRatio))
      setOut((now) => (box ? 'look' : now && 'act'))
    }
    if (e.type === 'pointer' || e.type === 'settle') settle.current()
  })
  const working = !RESTING.includes(s.state)
  const landed = () => { last.current = null; setOut(null); setTarget(null); call('landed', { trip: trip.current.trip }) }
  const [size, redraw] = useState(0)

  useEffect(() => {
    let off = () => {}
    let dead = false
    Promise.all([watchOrigin(setOrigin), onNative('trip', (t) => { trip.current = t })]).then((all) => { off = () => all.forEach((un) => un()); if (dead) off() })
    const resize = () => redraw((n) => n + 1)
    addEventListener('resize', resize)
    return () => { dead = true; off(); removeEventListener('resize', resize) }
  }, [])

  // devicePixelRatio, not Tauri's scaleFactor: WebView2 also multiplies in the Windows text-size setting.
  const [boxes, drawn, notes] = useMemo(() => {
    const marks = origin ? s.marks.map((m) => ({ ...m, rect: toCss(m.rect, origin, devicePixelRatio) })).filter((m) => visible(m.rect, innerWidth, innerHeight)) : []
    const drawn = marks.filter((m) => m.shape === 'arrow' || !!m.path?.length), notes = marks.filter((m) => m.shape === 'note')
    return [marks.filter((m) => !drawn.includes(m) && !notes.includes(m)), drawn, notes]
  }, [s.marks, origin, size])
  return (
    <>
      {s.recording > 0 && <Recording seconds={s.recording} />}
      <div className="notes">{notes.map((m, i) => <Note key={m.id ?? `n${i}`} text={m.label ?? ''} color={m.color} />)}</div>
      {/* What is drawn on the screen would not move with the view. */}
      <Look marks={boxes} zoom={!drawn.length} acting={out !== 'look'} last={last} home={home} settle={settle} />
      {drawn.map((m, i) => {
        if (m.path?.length) return <Drawing key={m.id ?? `d${i}`} mark={m} points={m.path.map(([x, y]) => toCss({ x, y, w: 0, h: 0 }, origin!, devicePixelRatio))} />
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
      {origin && out === 'act' && <Pointer at={target} back={!working} stopped={s.state === 'cancelled'} last={last} here={here} home={home} landed={landed} />}
    </>
  )
}

/** On every monitor for as long as the screen is recorded, away from the orb at the top. The recording itself does not show it. */
function Recording({ seconds }: { seconds: number }) {
  const [left, setLeft] = useState(seconds)
  useEffect(() => { const end = Date.now() + seconds * 1000; const t = setInterval(() => setLeft(Math.max(0, Math.ceil((end - Date.now()) / 1000))), 200); return () => clearInterval(t) }, [seconds])
  return <div className="recording" role="timer"><i />Recording the screen, {left} s<span>Esc twice stops it</span></div>
}

/** Drawn or written by the AI. The label is past the end of a line, where an arrow begins, above a closed shape and inside a filled one; a single point is only the label. */
function Drawing({ mark: { rect: r, shape, label, color, width, fill, size }, points }: { mark: Mark; points: Point[] }) {
  const [end, before] = shape === 'arrow' ? [points[0]!, points[1]] : [points.at(-1)!, points.at(-2)]
  const loop = closed(points) || ['rect', 'ellipse', 'polygon'].includes(shape), inner = !before || (loop && !!fill)
  const { x, y } = loop ? { x: r.x + r.w / 2, y: fill ? r.y + r.h / 2 : Math.max(r.y, Math.min(40, r.y + r.h)) } : end
  const down = !loop && !!before && end.y > before.y
  const w = width === 'thin' ? 3 : width === 'thick' ? 10 : width === 'huge' ? 20 : 5, d = outline(shape, points, r, w)
  // Percentages are of the label itself: it stays on the monitor whatever its size.
  const inside = (want: string, at: number, size: number) => `clamp(${8 - at}px, ${want}, calc(${size - 8 - at}px - 100%))`
  const place = (up: string) => ({ left: x, top: y, translate: `${inside('-50%', x, innerWidth)} ${inside(up, y, innerHeight)}` })
  if (shape === 'text') return <div className="text" data-color={color ?? undefined} style={{ ...place('-50%'), fontSize: fitting(label ?? '', (size ?? 54) / devicePixelRatio, innerWidth, innerHeight) }}>{label}</div>
  return (
    <div data-color={color ?? undefined}>
      {before && <svg className="path" data-fill={loop && !!fill}><path d={d} pathLength="1" strokeWidth={w + 3} /><path d={d} pathLength="1" strokeWidth={w} /></svg>}
      {label && visible({ x, y, w: 1, h: 1 }, innerWidth, innerHeight) && (
        <div className="tag" style={place(inner ? '-50%' : down ? `${w + 6}px` : `calc(-100% - ${w + 6}px)`)}>{label}</div>
      )}
    </div>
  )
}

/** How soon it arrives: about 300 ms from the orb to the first target, which `FLIGHT` in `runtime.rs` counts on, and 400 ms back. */
const FIRST = 34, NEXT = 24, BACK = 26
/** It stays this long where it has just pressed. */
const STAY = 300

/** The AI's own pointer: comes out of the orb, glides to where it acts, shows the press, and goes back in when the work is done. The person's pointer stays theirs. */
function Pointer({ at, back, stopped, last, here, home, landed }: { at: Target | null; back: boolean; stopped: boolean; last: RefObject<Point | null>; here: (x: number, y: number) => Point; home: () => Point | null; landed: () => void }) {
  const el = useRef<HTMLDivElement>(null)
  const way = useRef<{ b: Body; size: number; at: Target | null; i: number; speed: number; since: number } | null>(null)
  useEffect(() => {
    const node = el.current!, still = matchMedia('(prefers-reduced-motion: reduce)').matches
    const stops = at ? [here(at.x, at.y), ...(at.to ? [here(...at.to)] : [])] : []
    if (!way.current) {
      // Without the orb it comes from a little below, so that it is seen coming.
      const from = last.current ?? home() ?? (stops[0] && { x: stops[0].x + 90, y: stops[0].y + 120 })
      if (!from) return landed()
      const born = !last.current && !!home() && !still
      way.current = { b: resting(from), size: born ? 0 : 1, at, i: 0, speed: born ? FIRST : NEXT, since: 0 }
    }
    const w = way.current, b = w.b
    if (w.at !== at) Object.assign(w, { at, i: 0 })
    // Told to stop, it turns round at once; otherwise it first does what it came for.
    if (stopped) Object.assign(w, { i: stops.length, since: 0 })
    let before = 0, id = 0
    const put = () => { last.current = { x: b.x, y: b.y }; node.style.translate = `${b.x}px ${b.y}px`; node.style.rotate = `${lean(b)}deg`; node.style.scale = `${w.size}` }
    const step = (now: number) => {
      const ms = before ? now - before : 16, to = stops[w.i], orb = home()
      before = now
      let size = 1
      if (to) {
        if (still ? !!Object.assign(b, resting(to)) : spring(b, to, ms, w.speed)) {
          if (at!.press && w.i === 0) {
            node.querySelector('i')!.animate({ scale: [0.2, 1.5], opacity: [0.75, 0] }, { duration: 420, easing: 'ease-out' })
            if (!still) node.querySelector('svg')!.animate({ scale: [1, 0.8, 1] }, { duration: 240, easing: 'ease-out' })
          }
          Object.assign(w, { i: w.i + 1, speed: NEXT, since: now })
        }
      } else if (back && now - w.since > STAY) {
        if (!orb || still) return landed()
        spring(b, orb, ms, BACK)
        const far = Math.hypot(b.x - orb.x, b.y - orb.y)
        if (far < 4) return landed()
        size = entering(far)
      }
      w.size += (size - w.size) * (still ? 1 : 1 - Math.exp(-ms / 45))
      if (!back && !stops[w.i] && w.size > 0.995) w.size = 1
      put()
      if (back || stops[w.i] || w.size < 1) id = requestAnimationFrame(step)
    }
    put()
    id = requestAnimationFrame(step)
    // The next target takes over place and speed, so several steps are one flowing movement.
    return () => cancelAnimationFrame(id)
  }, [at, back, stopped])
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
