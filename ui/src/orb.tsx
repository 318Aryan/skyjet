import { useEffect, useRef } from 'react'
import { onUiEvent, type TaskState } from './ipc'
import { swell } from './logic'

const BUSY: TaskState[] = ['interpreting', 'preparing', 'executing', 'recovering']

/** Skyfall's signature: a small evening sky that drifts while it listens, swells with the voice and turns while it works. */
export function Orb({ state, listening }: { state: TaskState; listening: boolean }) {
  const el = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    if (!listening) return
    let level = 0, heard = 0, frame = 0, last = 0, dead = false
    let off = () => {}
    const draw = (now: number) => {
      // A frame is stamped with its start, which can be just before the wake-up.
      const dt = Math.min(50, Math.max(0, now - last))
      last = now
      level = swell(level, heard, dt)
      heard *= 0.5 ** (dt / 120)
      el.current?.style.setProperty('--voice', level.toFixed(3))
      // Silence costs nothing: the loop ends once the voice is gone.
      frame = level > 0.004 ? requestAnimationFrame(draw) : 0
    }
    onUiEvent((e) => {
      if (e.type !== 'level') return
      // The level is already in decibels: a quiet room sits below 0.3 and must not move the orb.
      heard = Math.max(heard, (e.rms - 0.35) * 2)
      if (heard > 0.02 && !frame && !dead) { last = performance.now(); frame = requestAnimationFrame(draw) }
    }).then((un) => (dead ? un() : (off = un)))
    return () => { dead = true; cancelAnimationFrame(frame); off(); el.current?.style.setProperty('--voice', '0') }
  }, [listening])
  const look = BUSY.includes(state) ? 'busy' : state === 'awaiting_approval' || state === 'paused' ? 'ask' : state === 'failed' ? 'failed' : listening ? 'listening' : 'rest'
  return <span ref={el} className="orb" data-look={look} aria-hidden="true"><i /><i /><i /></span>
}
