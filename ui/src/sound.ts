/** Skyjet's sounds are made here, so there are no files. Each note: Hz, start and length in seconds, loudness, Hz it glides to. */
type Note = [hz: number, at: number, len: number, loud: number, to?: number]
const run = (hz: number[], gap: number, len: number, loud: number): Note[] => hz.map((f, i) => [f, i * gap, len, loud])
const SOUNDS = {
  open: run([523, 784], 0.07, 0.32, 0.05),
  close: run([784, 523], 0.07, 0.26, 0.045),
  // The orb: a bubble that comes up and one that goes down.
  appear: [[196, 0, 0.3, 0.07, 784], [1047, 0.13, 0.4, 0.03]] as Note[],
  vanish: [[784, 0, 0.26, 0.06, 147]] as Note[],
  listen: run([659, 988], 0.06, 0.2, 0.03),
  hush: run([988, 659], 0.06, 0.18, 0.025),
  ask: run([587, 587, 880], 0.12, 0.3, 0.04),
  good: run([523, 659, 784, 1047], 0.055, 0.45, 0.035),
  bad: run([311, 233], 0.14, 0.4, 0.05),
  // The first page: the orb comes up out of the deep.
  rise: [[65, 0, 1.6, 0.12, 131], ...run([262, 392, 523, 659, 784], 0.13, 1.3, 0.035)] as Note[],
  next: [[392, 0, 0.22, 0.05, 784], [1175, 0.1, 0.35, 0.025]] as Note[],
  heard: run([784, 988, 1175, 1568], 0.05, 0.5, 0.04),
  done: [[98, 0, 1.4, 0.12, 196], ...run([392, 523, 659, 784, 1047, 1319], 0.07, 1.4, 0.035)] as Note[],
  leave: [[784, 0, 0.6, 0.06, 98]] as Note[],
}
export type Sound = keyof typeof SOUNDS

/** How loud everything is together. */
const VOLUME = 0.55

export function play(name: Sound) {
  const ctx = new AudioContext(), t0 = ctx.currentTime + 0.02
  for (const [hz, at, len, loud, to] of SOUNDS[name]) {
    const o = ctx.createOscillator(), g = ctx.createGain(), t = t0 + at
    o.type = 'triangle'
    o.frequency.setValueAtTime(hz, t)
    if (to) o.frequency.exponentialRampToValueAtTime(to, t + len * 0.8)
    g.gain.setValueAtTime(0, t)
    g.gain.linearRampToValueAtTime(loud * VOLUME, t + 0.012)
    g.gain.exponentialRampToValueAtTime(0.0001, t + len)
    o.connect(g).connect(ctx.destination)
    o.start(t)
    o.stop(t + len)
  }
  // An open one keeps the sound card awake.
  setTimeout(() => ctx.close(), 2500)
}
