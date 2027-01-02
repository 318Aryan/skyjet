import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { onUiEvent, type TaskState } from './ipc'
import { swell } from './logic'
import { Arrow } from './look'

/** What the orb is asked to do in each state. It eases from one row to the next, so no state starts or ends with a jump. */
const LOOKS = {
  //      flow  turn  breath think work amber dusk mute  size  light shape
  rest:   [0,   0,    0,     0,    0,   0,    0,   0.12, 0.94, 0,    0.02],
  listen: [0.7, 0.15, 0.03,  0,    0,   0,    0,   0,    0.96, 0.2,  0.055],
  think:  [1.6, 2,    0.01,  1,    0,   0,    0,   0,    0.95, 0.5,  0.065],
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

/** Skyjet's signature: a green flower that never stands still while it listens or works, and which swells with the voice. The small one is mist, with the pointer waiting in it. */
/** `large`: the one in Home and setup, modelled in more depth and never quite still. `hollow`: the pointer has left it. */
export function Orb({ state, listening, large = false, hollow = false }: { state: TaskState; listening: boolean; large?: boolean; hollow?: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const orb = useRef<ReturnType<typeof animate>>(null)
  const look = LOOK[state] ?? (listening ? 'listen' : 'rest')
  useLayoutEffect(() => { orb.current = animate(canvas.current!, large); return orb.current.end }, [])
  useLayoutEffect(() => orb.current!.show(look), [look])
  useLayoutEffect(() => orb.current!.empty(hollow), [hollow])
  useEffect(() => {
    if (!listening) return
    let off = () => {}, dead = false
    onUiEvent((e) => { if (e.type === 'level') orb.current?.hear(e.rms) }).then((un) => (dead ? un() : (off = un)))
    return () => { dead = true; off() }
  }, [listening])
  return <span className="orb" aria-hidden="true" data-hollow={hollow}><canvas ref={canvas} />{!large && <Arrow />}</span>
}

/** Petals thrown out of the orb. Their paths are fixed when it appears. */
export function Burst() {
  const [petals] = useState(() => Array.from({ length: 44 }, (_, i) => {
    const a = (i / 44) * 2 * Math.PI + Math.random() * 0.3, far = 170 + Math.random() * 330
    return { '--dx': `${Math.cos(a) * far}px`, '--dy': `${Math.sin(a) * far * 0.8 - 90}px`, '--r': `${Math.random() * 900 - 450}deg`, '--s': 0.5 + Math.random() * 1.1, '--t': `${1100 + Math.random() * 900}ms`, '--g': `${120 + Math.random() * 45} ${45 + Math.random() * 35}% ${40 + Math.random() * 38}%` } as React.CSSProperties
  }))
  return <span className="burst" aria-hidden="true">{petals.map((p, i) => <i key={i} style={p} />)}</span>
}

/** Twenty half turns: every wave in the shader is back where it was, and the numbers stay small enough to be exact. */
const CYCLE = 20 * Math.PI

/** Draws only while something moves: at rest there is no loop. */
function animate(canvas: HTMLCanvasElement, large: boolean) {
  const still = matchMedia('(prefers-reduced-motion: reduce)')
  const paint = painter(canvas, large)
  let look: Look = 'rest', now = LOOKS.rest
  let heard = 0, heardAt = 0, level = 0, voice = 0
  let flow = 2, turn = 0, breath = 0, kick = 0, speed = 0
  let bare = 0, hollow = 0
  let last = 0, frame = 0, timer = 0

  const draw = (at: number) => {
    frame = 0
    // A frame is stamped with its start, which can be just before the wake-up.
    const dt = Math.min(50, Math.max(0, at - last)), s = still.matches ? 0 : dt / 1000, goal = LOOKS[look]
    last = at
    const ease = still.matches ? 1 : 1 - Math.exp(-dt / 150)
    now = now.map((v, i) => v + (goal[i]! - v) * ease)
    hollow += (bare - hollow) * ease
    if (at - heardAt > 120) heard = 0
    level = swell(level, heard, dt)
    // The second, short smoothing rounds off the corners between the 30 levels a second.
    voice += (level - voice) * (1 - Math.exp(-dt / 28))
    // Positions add up from speeds, so a change of speed is never a change of place.
    flow = (flow + ((large ? Math.max(now[0]!, 0.45) : now[0]!) + voice * 3) * s) % CYCLE
    turn = (turn + now[1]! * s) % CYCLE
    breath += (1.5 + now[5]! * 1.3) * s
    speed -= (200 * kick + 13 * speed) * s
    kick += speed * s

    const near = now.every((v, i) => Math.abs(v - goal[i]!) < 0.004) && Math.abs(bare - hollow) < 0.004 && Math.abs(kick) + Math.abs(speed) < 0.004
    const settled = near && voice < 0.004 && !heard && (still.matches || (!large && !goal[0] && !goal[1]))
    if (settled) { now = goal; hollow = bare; level = voice = kick = speed = 0 }
    const air = now[2]! * Math.sin(breath), sway = still.matches ? 0 : voice
    paint([flow, turn, now[10]!, voice, sway, now[3]!, now[4]!, now[5]!, now[6]!, now[7]!, now[8]! + air + sway * 0.08 + kick, now[9]! + air * 7 + voice * 0.75 + Math.max(0, kick) * 6, hollow])
    if (settled) return
    // The edge creeps along at a few pixels a second: 30 pictures a second look the same as 60, and silence can last for hours.
    if (near && voice < 0.02 && (look === 'listen' || look === 'ask' || look === 'rest' || look === 'pause' || look === 'fail')) timer = window.setTimeout(() => { timer = 0; frame = requestAnimationFrame(draw) }, 22)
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
    empty(on: boolean) {
      if (+on === bare) return
      bare = +on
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
uniform float u[16];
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
// The pointer has left: only a pale skin stays.
#define HOLLOW u[12]
#define PIXEL u[13]
#define LARGE u[14]
// How many orb radii the canvas reaches from the middle.
#define REACH u[15]
#define GREEN vec3(.30, .72, .43)
// Seven soft petals, a tenth deep: how far out the edge is at an angle, as circles centred at half the size.
float petals(float a) {
  float t = mod(a + .4488, .8976) - .4488, o = .5 * sin(t);
  return .5 * cos(t) + sqrt(.26 - o * o);
}
// The large flower: petals with soft valleys between them, and how high its surface is, from which the light follows.
float leaf(float a) { float c = cos(3.5 * a); return .885 + .115 * sqrt(c * c + .05); }
float height(vec2 q) {
  // Round in the middle, petalled only towards the rim.
  float l = length(q), d = l / mix(.96, leaf(atan(q.y, q.x) - TURN), smoothstep(.3, 1., l));
  return .8 * sqrt(max(0., 1. - d * d));
}
void main() {
  vec2 p = gl_FragCoord.xy * PIXEL - REACH;
  p.y -= SWAY * .03;
  float r = length(p), a = r > 0. ? atan(p.y, p.x) : 0.;
  // The flower goes round while the colours stay upright, and three broad swellings pass through it, never quite alike.
  float b = a - TURN;
  float wave = (.44 + .16 * sin(FLOW * .5)) * cos(3. * b + .5 * sin(FLOW * .7)) + .4 * cos(2. * b - FLOW * .6);
  float body = SIZE * (1. + (SHAPE + .04 * SWAY) * wave);
  float petal = LARGE > .5 ? leaf(b) : petals(b), edge = body * petal;
  // Between two petals the edge runs steeply, and there it needs a wider seam to look smooth.
  float seam = PIXEL * min(2.5, length(vec2(1., (petals(b + .01) - petals(b - .01)) / .02)));

  // The colours, seen as if painted on a ball and stirred a little.
  vec2 q = p / body;
  float d = min(length(q) / petal, 1.);
  vec2 s = q * (1.15 - .3 * sqrt(max(0., 1. - d * d)));
  s += (.09 + .13 * SWAY) * vec2(sin(s.y * 3.2 + FLOW * 1.1), sin(s.x * 2.7 - FLOW * 1.4));
  float h = s.y;
  // Mist: pale at the top and the rim, and a deeper cloud that drifts below. The voice and the work gather it.
  vec2 cloud = vec2(.22 * sin(FLOW * .45), -.30 + .12 * cos(FLOW * .6));
  float deep = exp(-1.9 * dot(s - cloud, s - cloud)) * min(1., .80 + .3 * VOICE + .15 * LIGHT);
  vec3 c = mix(vec3(.72, .91, .77), vec3(.88, .97, .87), smoothstep(-.6, .9, h + .25 * sin(s.x * 2.2 + FLOW * .5)));
  c = mix(c, vec3(.27, .70, .42), deep * .9);
 vec3 n = vec3(0., 0., 1.);
  if (LARGE > .5) {
    vec2 k = q * min(1., .985 / max(d, .001)), e = vec2(.012, 0.);
    n = normalize(vec3(height(k - e.xy) - height(k + e.xy), height(k - e.yx) - height(k + e.yx), .034));
    float lit = .5 + .5 * dot(n, normalize(vec3(-.42, .74, .52)));
    // Two slow currents of colour, as in stirred paint.
    vec2 m = q * 1.5 + .5 * vec2(sin(q.y * 2.3 + FLOW * .7), cos(q.x * 2.1 - FLOW * .5));
    float silk = .5 + .5 * sin(m.x * 1.7 + 1.4 * sin(m.y * 1.9 + FLOW * .4) + FLOW * .3);
    c = mix(vec3(.01, .24, .14), vec3(.10, .62, .34), smoothstep(.12, .62, lit));
    c = mix(c, vec3(.45, .90, .52), smoothstep(.55, 1., lit) * .7);
    c = mix(c, vec3(.72, .98, .58), silk * silk * .62 * smoothstep(.2, .85, lit));
    c = mix(c, vec3(.0, .42, .30), (1. - silk) * (1. - silk) * .55);
  }
  vec3 lamp = LARGE > .5 ? mix(vec3(.47, .29, .05), vec3(.92, .68, .30), smoothstep(-.95, -.1, h)) : vec3(.95, .73, .36);
  c = mix(c, mix(lamp, vec3(.99, .92, .77), smoothstep(-.1, .8, h)), AMBER);
  c = mix(c, LARGE > .5 ? vec3(.30, .11, .15) + c * .35 : mix(vec3(.96, .86, .87), vec3(.80, .50, .54), deep), DUSK);
  c = mix(c, vec3(dot(c, vec3(.3, .55, .15))) * .92, MUTE);

  // One light inside, which the voice feeds. While it thinks there are two, circling each other.
  vec2 sun = mix(vec2(.24 * sin(FLOW * .7), -.14 + .14 * sin(FLOW * .9)), .4 * vec2(cos(TURN * 4.), sin(TURN * 4.)), THINK);
  float wide = mix(5.5, 9., THINK) / (1. + 1.8 * VOICE);
  float glow = exp(-wide * dot(q - sun, q - sun)) + THINK * exp(-wide * dot(q + sun, q + sun));
  c = 1. - (1. - c) * (1. - min(vec3(.80, 1., .66) * glow * LIGHT, 1.));

  // The voice deepens the colours.
  c = max(mix(vec3(dot(c, vec3(.3, .55, .15))), c, 1. + .35 * VOICE), 0.);

  // The small one only grows paler towards the rim; the large one is glass. Every few seconds a pale gleam runs along the edge.
  if (LARGE < .5) c = mix(c, vec3(.95, 1., .95), .5 * pow(d, 5.) * (1. - .5 * MUTE));
  else {
    // The window it is lit by, and the light that comes through at the rim.
    vec2 w = (q - vec2(-.30, .50)) * mat2(.86, .50, -.50, .86) * vec2(2.6, 5.2);
    c += vec3(.92, 1., .93) * (.46 * exp(-dot(w, w) * 1.6) + .15 * exp(-dot(w, w) * .28)) * (1. - MUTE);
    // A second, faint one opposite, as glass has.
    w = (q - vec2(.36, -.56)) * mat2(.86, .50, -.50, .86) * vec2(2.2, 5.5);
    c += vec3(.60, 1., .72) * .22 * exp(-dot(w, w)) * (1. - MUTE);
    c += vec3(.42, .95, .58) * .42 * pow(1. - n.z, 3.) * (.35 + .65 * smoothstep(-1., .6, n.y)) * (1. - MUTE);
  }
  float gleam = pow(.5 + .5 * sin(FLOW * 1.4), 3.) * pow(.5 + .5 * cos(a + FLOW * .8), 2.) * (1. - MUTE * 2.);
  c = mix(c, vec3(.95, 1., .94), (1. - .65 * LARGE) * (.62 + .2 * WORK) * smoothstep(.5, 1., d) * smoothstep(-.75, .1, q.y) * max(0., gleam));

  c = mix(c, mix(c, vec3(.90, .98, .91), .72), HOLLOW);
  float skin = 1. - HOLLOW * .68 * smoothstep(1., .55, d);
  float blur = LARGE > .5 ? .8 * seam : max(.8 * seam, .075);
  float inside = smoothstep(blur, -blur, r - edge), out_ = smoothstep(REACH, REACH - .3, r);
  float halo = out_ * exp(-mix(8., 4.5, LARGE) * max(0., r - body * .93)) * min(.7, .5 * VOICE + .18 * LIGHT);
  // Round, not petalled: following the petals it would show rays between them.
  float shade = .26 * smoothstep(1.4, .78, length(p + vec2(0., .07)) / SIZE);
  // Under the large one the light has gone through green glass.
  if (LARGE > .5) shade = .30 * smoothstep(1.45, .55, length((p + vec2(0., .30)) * vec2(1., 1.12)));
  vec3 back = mix(GREEN, vec3(.96, .74, .40), AMBER) * halo;
  back += vec3(.03, .42, .20) * LARGE * shade * (1. - halo);
  gl_FragColor = vec4(mix(back, min(c, 1.) * skin, inside), mix(halo + shade * (1. - halo), skin, inside));
}`

/** Returns what draws one picture. Without WebGL the sky in the style sheet stays, and only its size moves. */
function painter(canvas: HTMLCanvasElement, large: boolean) {
  const gl = canvas.getContext('webgl', { antialias: false, depth: false, powerPreference: 'low-power' })
  const box = canvas.parentElement!, reach = large ? 1.9 : 1.4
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
    const size = Math.round(canvas.clientWidth * devicePixelRatio)
    if (canvas.width !== size) { canvas.width = canvas.height = size; gl.viewport(0, 0, size, size) }
    gl.uniform1fv(at, [...u, (2 * reach) / size, +large, reach])
    gl.drawArrays(gl.TRIANGLES, 0, 3)
  }
}
