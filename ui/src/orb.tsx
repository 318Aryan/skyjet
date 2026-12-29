import { useEffect, useLayoutEffect, useRef } from 'react'
import { onUiEvent, type TaskState } from './ipc'
import { swell } from './logic'

/** What the orb is asked to do in each state. It eases from one row to the next, so no state starts or ends with a jump. */
const LOOKS = {
  //      flow  turn  breath think work amber dusk mute  size  light shape
  rest:   [0,   0,    0,     0,    0,   0,    0,   0.12, 0.94, 0,    0.02],
  listen: [0.9, 0.4,  0.012, 0,    0,   0,    0,   0,    0.96, 0.2,  0.055],
  think:  [1.6, 1,    0.01,  1,    0,   0,    0,   0,    0.95, 0.5,  0.065],
  work:   [1.3, 0.7,  0.01,  0,    1,   0,    0,   0,    0.96, 0.28, 0.06],
  ask:    [0.8, 0.25, 0.03,  0,    0,   1,    0,   0,    0.97, 0.25, 0.035],
  pause:  [0,   0,    0,     0,    0,   1,    0,   0.3,  0.94, 0,    0.02],
  done:   [1.2, 0.6,  0,     0,    0,   0,    0,   0,    1,    0.6,  0.05],
  fail:   [0,   0,    0,     0,    0,   0,    1,   0.2,  0.92, 0,    0.02],
}
type Look = keyof typeof LOOKS
const LOOK: Partial<Record<TaskState, Look>> = {
  interpreting: 'think', preparing: 'think', executing: 'work', recovering: 'work', awaiting_approval: 'ask', paused: 'pause', completed: 'done', failed: 'fail',
}
/** A push on the spring the orb's size hangs on: a hop when work begins, a jump for joy, a small sag. */
const PUSH: Partial<Record<Look, number>> = { think: 0.6, done: 2.4, fail: -0.9 }

/** Skyfall's signature: a pink flower with a green foot that never stands still while it listens or works, and which swells with the voice. */
export function Orb({ state, listening }: { state: TaskState; listening: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const orb = useRef<ReturnType<typeof animate>>(null)
  const look = LOOK[state] ?? (listening ? 'listen' : 'rest')
  useLayoutEffect(() => { orb.current = animate(canvas.current!); return orb.current.end }, [])
  useLayoutEffect(() => orb.current!.show(look), [look])
  useEffect(() => {
    if (!listening) return
    let off = () => {}, dead = false
    onUiEvent((e) => { if (e.type === 'level') orb.current?.hear(e.rms) }).then((un) => (dead ? un() : (off = un)))
    return () => { dead = true; off() }
  }, [listening])
  return <span className="orb" aria-hidden="true"><canvas ref={canvas} /></span>
}

/** Twenty half turns: every wave in the shader is back where it was, and the numbers stay small enough to be exact. */
const CYCLE = 20 * Math.PI

/** Draws only while something moves: at rest there is no loop. */
function animate(canvas: HTMLCanvasElement) {
  const still = matchMedia('(prefers-reduced-motion: reduce)')
  const paint = painter(canvas)
  let look: Look = 'rest', now = LOOKS.rest
  let heard = 0, heardAt = 0, level = 0, voice = 0
  let flow = 2, turn = 0, breath = 0, kick = 0, speed = 0
  let last = 0, frame = 0, timer = 0

  const draw = (at: number) => {
    frame = 0
    // A frame is stamped with its start, which can be just before the wake-up.
    const dt = Math.min(50, Math.max(0, at - last)), s = still.matches ? 0 : dt / 1000, goal = LOOKS[look]
    last = at
    const ease = still.matches ? 1 : 1 - Math.exp(-dt / 150)
    now = now.map((v, i) => v + (goal[i]! - v) * ease)
    if (at - heardAt > 120) heard = 0
    level = swell(level, heard, dt)
    // The second, short smoothing rounds off the corners between the 30 levels a second.
    voice += (level - voice) * (1 - Math.exp(-dt / 28))
    // Positions add up from speeds, so a change of speed is never a change of place.
    flow = (flow + (now[0]! + voice * 3) * s) % CYCLE
    turn = (turn + now[1]! * s) % CYCLE
    breath += (1.5 + now[5]! * 1.3) * s
    speed -= (200 * kick + 13 * speed) * s
    kick += speed * s

    const near = now.every((v, i) => Math.abs(v - goal[i]!) < 0.004) && Math.abs(kick) + Math.abs(speed) < 0.004
    const settled = near && voice < 0.004 && !heard && (still.matches || (!goal[0] && !goal[1]))
    if (settled) { now = goal; level = voice = kick = speed = 0 }
    const air = now[2]! * Math.sin(breath), sway = still.matches ? 0 : voice
    paint([flow, turn, now[10]!, voice, sway, now[3]!, now[4]!, now[5]!, now[6]!, now[7]!, now[8]! + air + sway * 0.08 + kick, now[9]! + air * 7 + voice * 0.75 + Math.max(0, kick) * 6])
    if (settled) return
    // The edge creeps along at a few pixels a second: 30 pictures a second look the same as 60, and silence can last for hours.
    if (near && voice < 0.02 && (look === 'listen' || look === 'ask')) timer = window.setTimeout(() => { timer = 0; frame = requestAnimationFrame(draw) }, 22)
    else frame = requestAnimationFrame(draw)
  }
  const wake = () => {
    if (frame) return
    if (!timer) last = performance.now()
    clearTimeout(timer)
    timer = 0
    frame = requestAnimationFrame(draw)
  }
  canvas.addEventListener('webglcontextrestored', wake)
  // The scale of the screen changed, or its graphics came back.
  addEventListener('resize', wake)
  document.addEventListener('visibilitychange', wake)
  still.addEventListener('change', wake)
  wake()
  return {
    show(next: Look) {
      if (next === look) return
      look = next
      speed += PUSH[next] ?? 0
      wake()
    },
    hear(rms: number) {
      // The level is already in decibels: a quiet room sits below 0.3 and must not move the orb.
      heard = Math.max(0, (rms - 0.35) * 2)
      heardAt = performance.now()
      if (heard > 0.02) wake()
    },
    end() {
      cancelAnimationFrame(frame)
      clearTimeout(timer)
      removeEventListener('resize', wake)
      document.removeEventListener('visibilitychange', wake)
      still.removeEventListener('change', wake)
    },
  }
}

const VERTEX = 'attribute vec2 p; void main() { gl_Position = vec4(p, 0., 1.); }'
/** The canvas, 70 px for an orb of 50, reaches 1.4 orb radii from the middle, which leaves room for the swell, the glow and the shadow. */
const FRAGMENT = `precision highp float;
uniform float u[13];
#define FLOW u[0]
#define TURN u[1]
#define SHAPE u[2]
#define VOICE u[3]
#define SWAY u[4]
#define THINK u[5]
#define WORK u[6]
#define AMBER u[7]
#define DUSK u[8]
#define MUTE u[9]
#define SIZE u[10]
#define LIGHT u[11]
#define PIXEL u[12]
#define PINK vec3(.953, .659, .686)
// Twelve round petals: how far out the edge is at an angle, for petals centred at .8 of the size.
float petals(float a) {
  float t = mod(a + .2618, .5236) - .2618, o = .8 * sin(t);
  return .8 * cos(t) + sqrt(max(.0465 - o * o, .0005));
}
void main() {
  vec2 p = gl_FragCoord.xy * PIXEL - 1.4;
  p.y -= SWAY * .03;
  float r = length(p), a = r > 0. ? atan(p.y, p.x) : 0.;
  // The flower goes round while the colours stay upright, and three broad swellings pass through it, never quite alike.
  float b = a - TURN;
  float wave = (.44 + .16 * sin(FLOW * .5)) * cos(3. * b + .5 * sin(FLOW * .7)) + .4 * cos(2. * b - FLOW * .6);
  float body = SIZE * (1. + (SHAPE + .04 * SWAY) * wave);
  float petal = petals(b), edge = body * petal;
  // Between two petals the edge runs steeply, and there it needs a wider seam to look smooth.
  float seam = PIXEL * min(2.5, length(vec2(1., (petals(b + .01) - petals(b - .01)) / .02)));

  // The colours, seen as if painted on a ball and stirred a little.
  vec2 q = p / body;
  float d = min(length(q) / petal, 1.);
  vec2 s = q * (1.15 - .3 * sqrt(max(0., 1. - d * d)));
  s += (.09 + .13 * SWAY) * vec2(sin(s.y * 3.2 + FLOW * 1.1), sin(s.x * 2.7 - FLOW * 1.4));
  float h = s.y;
  vec3 c = mix(vec3(.25, .62, .40), vec3(.55, .80, .56), smoothstep(-1., -.5, h));
  c = mix(c, vec3(.98, .87, .82), smoothstep(-.62, -.26, h));
  c = mix(c, PINK, smoothstep(-.32, .12, h));
  c = mix(c, vec3(.98, .79, .81), smoothstep(.45, 1., h));
  vec3 lamp = mix(vec3(.47, .29, .05), vec3(.92, .68, .30), smoothstep(-.95, -.1, h));
  c = mix(c, mix(lamp, vec3(.99, .92, .77), smoothstep(-.1, .8, h)), AMBER);
  c = mix(c, vec3(.30, .11, .15) + c * .35, DUSK);
  c = mix(c, vec3(dot(c, vec3(.3, .55, .15))) * .92, MUTE);

  // One light inside, which the voice feeds. While it thinks there are two, circling each other.
  vec2 sun = mix(vec2(.24 * sin(FLOW * .7), -.14 + .14 * sin(FLOW * .9)), .4 * vec2(cos(TURN * 4.), sin(TURN * 4.)), THINK);
  float wide = mix(5.5, 9., THINK) / (1. + 1.8 * VOICE);
  float glow = exp(-wide * dot(q - sun, q - sun)) + THINK * exp(-wide * dot(q + sun, q + sun));
  c = 1. - (1. - c) * (1. - min(vec3(1., .80, .74) * glow * LIGHT, 1.));

  // The voice deepens the colours.
  c = max(mix(vec3(dot(c, vec3(.3, .55, .15))), c, 1. + .35 * VOICE), 0.);

  // Glass: a lit upper rim, a darker foot, a highlight, and every few seconds a pale gleam along the edge.
  c *= 1. - .22 * d * d * d * smoothstep(.3, -1., q.y);
  c += pow(d, 7.) * (.05 + .2 * smoothstep(-.3, 1., q.y));
  c += .16 * exp(-26. * dot(q - vec2(-.34, .55), q - vec2(-.34, .55)));
  float gleam = pow(.5 + .5 * sin(FLOW * 1.4), 3.) * pow(.5 + .5 * cos(a + FLOW * .8), 2.) * (1. - MUTE * 2.);
  c = mix(c, vec3(1., .96, .94), (.62 + .2 * WORK) * smoothstep(.5, 1., d) * smoothstep(-.75, .1, q.y) * max(0., gleam));

  float inside = smoothstep(.8 * seam, -.8 * seam, r - edge), out_ = smoothstep(1.4, 1.1, r);
  float halo = out_ * exp(-8. * max(0., r - edge)) * min(.7, .5 * VOICE + .18 * LIGHT);
  float shade = out_ * .34 * exp(-8. * max(0., length(p + vec2(0., .06)) - edge));
  vec3 back = mix(PINK, vec3(.96, .74, .40), AMBER) * halo;
  gl_FragColor = vec4(mix(back, min(c, 1.), inside), mix(halo + shade * (1. - halo), 1., inside));
}`

/** Returns what draws one picture. Without WebGL the sky in the style sheet stays, and only its size moves. */
function painter(canvas: HTMLCanvasElement) {
  const gl = canvas.getContext('webgl', { antialias: false, depth: false, powerPreference: 'low-power' })
  const box = canvas.parentElement!
  if (!gl) return (u: number[]) => { box.style.scale = String(u[10]) }
  let at: WebGLUniformLocation | null = null
  const start = () => {
    const program = gl.createProgram()
    for (const [type, code] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
      const shader = gl.createShader(type)
      if (!shader) return
      gl.shaderSource(shader, code)
      gl.compileShader(shader)
      gl.attachShader(program, shader)
    }
    gl.linkProgram(program)
    gl.useProgram(program)
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer())
    // One triangle that covers the canvas.
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW)
    const p = gl.getAttribLocation(program, 'p')
    if (p < 0) return
    gl.enableVertexAttribArray(p)
    gl.vertexAttribPointer(p, 2, gl.FLOAT, false, 0, 0)
    at = gl.getUniformLocation(program, 'u')
    box.toggleAttribute('data-live', !!at)
  }
  start()
  canvas.addEventListener('webglcontextlost', (e) => { e.preventDefault(); box.removeAttribute('data-live') })
  canvas.addEventListener('webglcontextrestored', start)
  return (u: number[]) => {
    const size = Math.round(70 * devicePixelRatio)
    if (canvas.width !== size) { canvas.width = canvas.height = size; gl.viewport(0, 0, size, size) }
    gl.uniform1fv(at, [...u, 2.8 / size])
    gl.drawArrays(gl.TRIANGLES, 0, 3)
  }
}
