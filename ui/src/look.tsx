import { useEffect, useRef, type RefObject } from 'react'
import { call, type Mark, type Point, type Rect } from './ipc'
import { frame, sides, tip, union, visits, type View } from './logic'

const IN = 700, PAN = 540, OUT = 620, HOLD = 900, MOST = 3900
/** Leaves gently and arrives without a jolt. */
const CURVE = 'cubic-bezier(0.42, 0, 0.18, 1)'
/** How long the picture may take; later than that it would come as a surprise. */
const PATIENCE = 300
const BACK = 210
const STILL: View = { k: 1, x: 0, y: 0 }

type Anim = { a: Animation; el: Element; prop: 'transform' | 'opacity' | 'translate'; rest: string }

/**
 * Moves in on what is marked and comes back. The screen itself is never changed: a picture of it, taken once and kept only in memory,
 * is enlarged above it. Everything runs on the compositor and ends invisible, so nothing stays even if this page hangs.
 */
export function Look({ marks, zoom, acting, last, home, settle }: { marks: Mark[]; zoom: boolean; acting: boolean; last: RefObject<Point | null>; home: () => Point | null; settle: RefObject<() => void> }) {
  const root = useRef<HTMLDivElement>(null)
  const seen = useRef({ places: '', colors: '' })
  const running = useRef<Anim[]>([])

  useEffect(() => {
    const at = <T extends Element>(s: string) => root.current!.querySelector<T>(s)!
    const stage = at<HTMLElement>('.view'), shot = at<HTMLCanvasElement>('canvas'), dim = at('.dim'), pointer = at<HTMLElement>('.pointer')
    let off = false
    const now = (x: { el: Element; prop: Anim['prop'] }) => getComputedStyle(x.el)[x.prop]
    const swap = (next: Omit<Anim, 'a'>[], go: (x: Omit<Anim, 'a'>, now: string) => Animation) => {
      const from = next.map(now)
      const old = running.current
      running.current = next.map((x, i) => ({ ...x, a: go(x, from[i]!) }))
      old.forEach((x) => x.a.cancel())
      // The picture is 8 MB, so it goes as soon as it is out of sight.
      running.current.find((x) => x.el === shot)?.a.finished.then(() => { shot.width = shot.height = 0 }, () => {})
    }
    settle.current = () => {
      off = true
      if (!running.current.some((x) => x.a.playState === 'running')) return
      swap(running.current.map(({ el, prop, rest }) => ({ el, prop, rest })), ({ el, prop, rest }, from) =>
        el.animate({ [prop]: el === shot ? [from, from, rest] : [from, rest] }, { duration: el === shot ? BACK + 80 : BACK, easing: el === shot ? 'linear' : 'cubic-bezier(0.3, 0, 0.2, 1)', fill: 'forwards' }))
    }
    if (!marks.length) { settle.current(); seen.current = { places: '', colors: '' }; return }

    const places = JSON.stringify(marks.map((m) => m.rect)), colors = JSON.stringify(marks.map((m) => m.color))
    // Only the colour was changed: nothing to look for again.
    const same = seen.current.places === places && seen.current.colors !== colors
    seen.current = { places, colors }
    if (same) return

    const [w, h] = [innerWidth, innerHeight]
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches
    const stops = visits(marks.map((m) => m.rect), w, h)
    let views = stops.map((s) => (zoom && !still ? frame(union(s), w, h) : STILL))
    const tips = stops.map((s) => tip(s[0]!))

    const play = () => {
      const n = stops.length
      const hold = Math.min(HOLD, (MOST - IN - OUT - (n - 1) * PAN) / n)
      const all = IN + n * hold + (n - 1) * PAN + OUT
      const arrive = (i: number) => (IN + i * (hold + PAN)) / all
      /** Moves from stop to stop on one clock, so that what belongs together stays together. */
      const tour = (prop: string, first: string, each: string[], end: string, easing = CURVE): Keyframe[] => [
        { offset: 0, [prop]: first, easing },
        ...each.flatMap((v, i) => [{ offset: arrive(i), [prop]: v }, { offset: arrive(i) + hold / all, [prop]: v, easing }]),
        { offset: 1, [prop]: end },
      ]
      // It comes out of the orb, or from the side where there is room, so that it is seen coming.
      const t = tips[0]!, far = Math.hypot(w / 2 - t.x, h * 0.6 - t.y) || 1
      const orb = last.current ? null : home()
      if (orb && !still) pointer.querySelector('svg')!.animate({ scale: [0, 1] }, { duration: 240, easing: 'ease-out' })
      const from = last.current ?? orb ?? { x: t.x + ((w / 2 - t.x) / far) * 230, y: t.y + ((h * 0.6 - t.y) / far) * 230 }
      const px = (p: Point) => `${p.x}px ${p.y}px`
      last.current = tips.at(-1)!
      const tags = [...root.current!.querySelectorAll<HTMLElement>('.tag')]
      const items: Omit<Anim, 'a'>[] = [
        { el: stage, prop: 'transform', rest: 'none' }, { el: shot, prop: 'opacity', rest: '0' }, { el: dim, prop: 'opacity', rest: '0' }, { el: pointer, prop: 'translate', rest: px(last.current) },
        ...tags.map((el) => ({ el, prop: 'transform' as const, rest: 'none' })),
      ]
      swap(items, ({ el }, now) => {
        const run = (k: Keyframe[], duration = all) => el.animate(k, { duration, fill: 'forwards' })
        if (el === stage) return run(tour('transform', now, views.map((v) => `translate(${v.x}px, ${v.y}px) scale(${v.k})`), 'none'))
        // Identical to the screen at both ends; the short fade hides what changed there meanwhile.
        if (el === shot) return run([{ opacity: now }, { offset: 60 / (all + 120), opacity: +!!shot.width }, { offset: all / (all + 120), opacity: +!!shot.width }, { opacity: 0 }], all + 120)
        if (el === dim) return run([{ opacity: now, easing: 'ease-out' }, { offset: (IN * 0.8) / all, opacity: 1 }, { offset: 1 - OUT / all, opacity: 1, easing: 'ease-in-out' }, { opacity: 0 }])
        if (el === pointer) return run(tour('translate', px(still ? tips[0]! : from), tips.map(px), px(tips.at(-1)!), 'cubic-bezier(0.4, 0, 0.05, 1)'))
        // A label keeps its size and stays at its place in the moving view, or at the edge if that is outside.
        const r = el.getBoundingClientRect()
        const shift = (v: View) => {
          const x = v.x + v.k * r.x - r.x, y = v.y + v.k * r.y - r.y
          const near = r.right + x > 0 && r.x + x < w && r.bottom + y > 0 && r.y + y < h
          return near ? `translate(${Math.min(w - 8 - r.right, Math.max(8 - r.x, x))}px, ${Math.min(h - 8 - r.bottom, Math.max(8 - r.y, y))}px)` : `translate(${x}px, ${y}px)`
        }
        return run(tour('transform', 'none', views.map(shift), 'none'))
      })
    }
    ;(async () => {
      if (views.some((v) => v.k > 1)) {
        const picture = await Promise.race([call('view').then((b) => createImageBitmap(new Blob([b]))).catch(() => null), new Promise<null>((r) => setTimeout(r, PATIENCE, null))])
        if (off) { picture?.close(); return }
        if (picture) {
          [shot.width, shot.height] = [picture.width, picture.height]
          shot.getContext('bitmaprenderer')!.transferFromImageBitmap(picture)
        } else views = views.map(() => STILL)
      }
      if (off) { pointer.style.translate = `${tips[0]!.x}px ${tips[0]!.y}px`; last.current = tips[0]!; return }
      play()
    })()
    return () => { off = true }
  }, [marks])

  const above = sides(marks)
  return (
    <div ref={root} className="look">
      <div className="view">
        <canvas width="0" height="0" />
        <svg className="dim">
          <filter id="soft" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="5" /></filter>
          <mask id="spots"><rect width="100%" height="100%" fill="#fff" />{marks.map((m, i) => <rect key={i} {...grown(m.rect)} filter="url(#soft)" />)}</mask>
          <rect width="100%" height="100%" mask="url(#spots)" />
        </svg>
        {marks.map(({ rect: r, color }, i) => <div key={i} className="lift" data-color={color ?? undefined} style={{ left: r.x, top: r.y, width: r.w, height: r.h }} />)}
        <div className="pointer" aria-hidden="true" hidden={acting || !marks.length}><Arrow /></div>
      </div>
      {marks.map((m, i) => m.label && <Label key={i} mark={m} above={above[i]!} />)}
    </div>
  )
}

const grown = (r: Rect) => ({ x: r.x - 8, y: r.y - 8, width: r.w + 16, height: r.h + 16, rx: 12 })

function Label({ mark: { rect: { x, y, w, h }, label, color }, above }: { mark: Mark; above: boolean }) {
  const right = x + w / 2 > innerWidth / 2
  return (
    <div className="tag" data-color={color ?? undefined} style={{
      left: Math.min(innerWidth - 8, Math.max(8, right ? x + w : x)),
      // Below a control it leaves room for the pointer.
      top: above ? y - 12 : y + h + 26,
      // Labels near the right edge grow leftwards so they stay on the monitor.
      translate: `${right ? '-100%' : '0'} ${above ? '-100%' : '0'}`,
    }}>{label}</div>
  )
}

export const Arrow = () => <svg width="24" height="24" viewBox="0 0 24 24"><path d="M4.2 3.4 19.4 8.9Q21 9.6 19.5 10.6L13.4 13.4 10.6 19.5Q9.6 21 8.9 19.4L3.4 4.2Q3.2 3.2 4.2 3.4Z" /></svg>
