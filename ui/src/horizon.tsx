import { useEffect, useRef } from 'react'
import { onUiEvent, type TaskState } from './ipc'
import { swell } from './logic'

const BUSY: TaskState[] = ['interpreting', 'preparing', 'executing', 'recovering']

/** Skyfall's signature: one line under the words that is flat at rest, lifts with the voice and carries a light while working. */
export function Horizon({ state, listening, theme }: { state: TaskState; listening: boolean; theme?: string }) {
  const canvas = useRef<HTMLCanvasElement>(null)

  useEffect(() => {
    const c = canvas.current!
    const g = c.getContext('2d')!
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches
    let level = 0, heard = 0, frame = 0, last = 0, dead = false
    let off = () => {}

    const draw = (now: number) => {
      const dt = Math.min(50, now - last)
      last = now
      level = swell(level, heard, dt)
      heard *= 0.5 ** (dt / 120)
      const { clientWidth: w, clientHeight: h } = c
      const k = devicePixelRatio
      if (c.width !== Math.round(w * k)) { c.width = Math.round(w * k); c.height = Math.round(h * k) }
      g.setTransform(k, 0, 0, k, 0, 0)
      g.clearRect(0, 0, w, h)
      g.strokeStyle = getComputedStyle(c).color
      g.lineWidth = 1.5
      g.beginPath()
      const t = still ? 0 : now / 1000
      for (let x = 0; x <= w; x += 3) {
        const u = x / w
        const wave = Math.sin(u * 19 - t * 7) * 0.6 + Math.sin(u * 31 + t * 5) * 0.4
        const y = h - 1.5 - level * (h - 4) * Math.sin(Math.PI * u) ** 2 * (0.5 + 0.5 * wave)
        x ? g.lineTo(x, y) : g.moveTo(x, y)
      }
      g.stroke()
      // Silence costs nothing: the loop ends once the line is flat.
      frame = level > 0.004 ? requestAnimationFrame(draw) : 0
    }
    const wake = () => { if (!frame && !dead) { last = performance.now(); frame = requestAnimationFrame(draw) } }
    wake()
    const scheme = matchMedia('(prefers-color-scheme: dark)')
    scheme.addEventListener('change', wake)
    if (listening) onUiEvent((e) => {
      if (e.type !== 'level') return
      heard = Math.max(heard, Math.sqrt(Math.min(1, Math.max(0, e.rms))) * 1.6)
      if (heard > 0.08) wake()
    }).then((un) => (dead ? un() : (off = un)))
    return () => { dead = true; cancelAnimationFrame(frame); off(); scheme.removeEventListener('change', wake) }
  }, [listening, theme, state])

  const look = BUSY.includes(state) ? 'busy' : state === 'awaiting_approval' ? 'ask' : state
  return <div className="horizon" data-look={look} data-on={listening} aria-hidden="true"><canvas ref={canvas} /><i /></div>
}
