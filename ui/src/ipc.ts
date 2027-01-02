// Mirrors crates/skyfall-core/src/ui.rs and the Tauri commands in app/.
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { Sound } from './sound'

export type TaskState =
  | 'idle' | 'listening' | 'interpreting' | 'preparing' | 'executing' | 'paused'
  | 'awaiting_approval' | 'recovering' | 'completed' | 'failed' | 'cancelled'
export type Mode = 'ask' | 'guide' | 'execute'
export type StepStatus = 'running' | 'done' | 'unverified' | 'failed' | 'denied' | 'cancelled'
export type Rect = { x: number; y: number; w: number; h: number }
export type Mark = { id?: number | null; rect: Rect; shape: string; label: string | null; color?: string | null; path?: [number, number][]; width?: string | null; fill?: boolean; size?: number | null }
export type Monitor = { index: number; rect: Rect; scale: number; primary: boolean }

export type VoiceConfig = {
  model_dir: string
  input_device: string | null
  sensitivity: number
  secondary_enabled: boolean
  /** What the user speaks besides English; `en` for English only. */
  language: string
  verify_speaker: boolean
  snap: boolean
}
/** On a plan: `claude_code`, `chatgpt`. Billed by use: `api` (Anthropic), `openai_api`. */
export type Provider = 'claude_code' | 'api' | 'chatgpt' | 'openai_api' | 'gemini' | 'grok' | 'local'
export type Settings = {
  theme: string
  mode: Mode
  model: string
  /** Empty: the model Codex recommends. */
  openai_model: string
  other_model: string
  provider: Provider
  paid_extra: boolean
  shortcut: string
  stop_shortcut: string
  listen_shortcut: string
  /** `toggle` or `hold` */
  listen_mode: string
  screen_capture: boolean
  /** The AI may take a still picture with the camera. */
  camera: boolean
  /** A second AI compares doubtful steps with what the user said. */
  second_look: boolean
  /** No step waits for a yes. */
  allow_all: boolean
  /** Harmless steps go ahead after a few seconds without a no. */
  countdown: boolean
  /** A text box in the bar. */
  typing: boolean
  /** What the user always wants of the AI. */
  instructions: string
  /** `fast` or `careful` */
  pace: string
  /** Speech is understood by Google Gemini, with the user's own key. */
  cloud_listening: boolean
  /** Dollars a day, 0 for no limit. */
  cloud_limit: number
  voice: VoiceConfig
  blocked_apps: string[]
  private_apps: string[]
  /** The first-launch setup has been finished or skipped. */
  onboarded: boolean
}

export type Message = { id: number; role: 'user' | 'assistant' | 'notice'; text: string }
export type Step = { id: number; label: string; status: StepStatus; detail: string | null; ms: number | null }
/** `at`: the button that sends, where Tab is offered. */
export type Approval = { id: number; reason: string; detail: string; at: Rect | null; /** Goes ahead by itself after this many seconds without a no. */ seconds: number | null }
export type Clarify = { question: string; options: string[] }

export type UiEvent =
  | { type: 'state'; state: TaskState; task: string | null; listening: boolean }
  /** How far the task is, such as `3 of 8`. */
  | { type: 'progress'; text: string | null }
  | { type: 'partial'; text: string }
  | ({ type: 'message'; delta: boolean } & Message)
  | ({ type: 'step' } & Step)
  | ({ type: 'approval' } & Approval)
  | { type: 'approval_closed'; id: number }
  | ({ type: 'clarify' } & Clarify)
  | { type: 'level'; rms: number }
  | { type: 'overlay'; marks: Mark[] }
  | { type: 'pointer'; x: number; y: number; to: [number, number] | null; press: boolean }
  | { type: 'settle' | 'aside' }
  | { type: 'settings'; settings: Settings }
  /** For this many more seconds; 0 when it ends. */
  | { type: 'recording'; seconds: number }

export type Snapshot = {
  state: TaskState
  task: string | null
  progress: string | null
  listening: boolean
  settings: Settings
  messages: Message[]
  steps: Step[]
  approval: Approval | null
  /** Seconds the screen is still being recorded. */
  recording: number
}
export type MemoryItem = { id: number; key: string; value: string }
/** `at` is Unix milliseconds. */
export type LogEntry = { at: number; label: string; status: StepStatus; origin: string }
export type Summary = { name: string; count: number; p50_ms: number; p95_ms: number; p99_ms: number; max_ms: number }
export type Diagnostics = {
  metrics: Summary[]
  cpu_percent: number
  memory_mb: number
  voice: { ready: boolean; model: string | null; error: string | null }
  claude: { found: boolean; version: string | null; error: string | null }
  codex: string | null
  monitors: Monitor[]
}

export type SetupStatus = {
  /** Still to download; 0 when it is there. */
  required_bytes: number
  optional_bytes: number
  /** There is a second model for the language. */
  second: boolean
  download: { active: boolean; done: number; total: number; doing: string; error: string | null }
  voice: Diagnostics['voice']
}
/** `resets` is what the provider itself wrote, where there is no time in seconds. */
export type Window = { label: string; used_percent: number | null; resets_at: number | null; resets?: string | null }
export type ProviderStatus = {
  installed: boolean
  connected: boolean
  account: string | null
  plan: string | null
  problem: string | null
  /** `resets_at` is Unix seconds. */
  usage: { windows: Window[]; exhausted: boolean; paid: boolean } | null
  /** Estimated dollars since Skyjet started; only for keys. */
  cost: number | null
  last_limit: [number, string] | null
}
export type Connecting = { provider: Provider; stage: 'install' | 'sign_in' | 'done' | 'failed'; error: string | null }
export type Page = `${'claude' | 'openai'}_${'keys' | 'install' | 'terms'}` | `${'gemini' | 'grok'}_${'keys' | 'terms'}` | 'ollama' | 'google_client' | 'google_apis' | 'whatsapp_setup'

export type Permission = 'microphone' | 'accessibility' | 'screen'
export type Service = 'gmail' | 'calendar' | 'whatsapp'
export type Connected = {
  /** The user's own Google client is saved. */
  client: boolean
  signing: { service: Service; stage: 'sign_in' | 'done' | 'failed'; error: string | null } | null
} & Record<Service, { connected: boolean; account: string; problem: string | null }>

export type Which = 'open' | 'listen' | 'stop'

export type Commands = {
  snapshot(): Snapshot
  submit(a: { text: string }): void
  set_listening(a: { on: boolean }): void
  control(a: { op: 'pause' | 'resume' | 'stop' }): void
  approve(a: { id: number; allow: boolean }): void
  /** Physical pixels. */
  set_bar_parts(a: { width: number; height: number; parts: Rect[] }): Room
  /** The orb follows the mouse until its button is let go. */
  drag_bar(): void
  /** The pointer is back in the orb. */
  landed(a: { trip: number }): void
  hide_bar(): void
  /** The monitor below this overlay as a bitmap file. Rejects when there must be no picture. */
  view(): ArrayBuffer
  new_conversation(): void
  /** Rejects with the reason the keys cannot be used. */
  check_shortcut(a: { which: Which; keys: string }): void
  shortcut_status(): Record<Which, boolean>
  open_settings(): void
  save_settings(a: { settings: Settings }): void
  memory_list(a: { kind: string }): MemoryItem[]
  memory_put(a: { kind: string; key: string; value: string }): number
  memory_delete(a: { id: number }): void
  memory_wipe(): void
  run_workflow(a: { name: string }): void
  save_workflow(a: { name: string }): void
  actions_log(a: { limit: number }): LogEntry[]
  clear_log(): void
  diagnostics(): Diagnostics
  input_devices(): { id: string; name: string }[]
  /** While on, nothing that is said is acted on. `keep_voice_line`: what was just said is a line. */
  train_voice(a: { on: boolean }): void
  keep_voice_line(): void
  finish_voice(): void
  delete_voice(): void
  voice_enrolled(): boolean
  /** `used`: dollars today, estimated. */
  listening_status(): { key: boolean; used: number; problem: string | null }
  provider_status(a: { provider: Provider }): ProviderStatus
  /** Installs what is missing and opens the provider's own sign-in. Follow it with `connecting`. */
  connect(a: { provider: Provider }): void
  connecting(): Connecting | null
  cancel_connect(): void
  disconnect(a: { provider: Provider | 'listening' }): void
  set_api_key(a: { provider: Provider | 'listening'; key: string }): void
  connections(): Connected
  /** `id` and `secret` only for a new client. Goes on in the browser; follow it with `connections`. */
  connect_google(a: { service: 'gmail' | 'calendar'; id: string | null; secret: string | null }): void
  cancel_connection(): void
  connect_whatsapp(a: { token: string; number: string; business: string }): void
  /** Google ends both of its services together. */
  disconnect_service(a: { service: Service }): void
  /** Id and name. */
  openai_models(): [string, string][]
  other_models(a: { provider: Provider }): [string, string][]
  open_page(a: { page: Page }): void
  /** Only on a Mac. */
  permissions(): Record<Permission, boolean>
  ask_permission(a: { which: Permission }): void
  setup_status(): SetupStatus
  download_models(a: { optional: boolean }): void
  cancel_download(): void
  rehearse(a: { on: boolean }): void
  finish_setup(): void
  /** `allowed`: browsers may start Skyjet for its extension. `connected`: program names. */
  /** Null when Claude Code cannot tell. */
  claude_allowance(): Window[] | null
  browser_status(): { allowed: boolean; connected: string[]; folder: string }
  browser_allow(a: { on: boolean }): void
  browser_show(a: { browser: string }): void
}

const mock = import.meta.env.DEV && !('__TAURI_INTERNALS__' in globalThis) ? import('./mock') : null

export async function call<K extends keyof Commands>(cmd: K, ...[args]: Parameters<Commands[K]>): Promise<ReturnType<Commands[K]>> {
  if (import.meta.env.DEV && mock) return (await mock).call(cmd, args)
  return invoke(cmd, args)
}

export async function onUiEvent(fn: (e: UiEvent) => void): Promise<() => void> {
  if (import.meta.env.DEV && mock) return (await mock).listen(fn)
  return listen<UiEvent>('skyfall', (e) => fn(e.payload))
}

export type Point = { x: number; y: number }
/** How far the screen goes on around the middle of the orb, in physical pixels. */
export type Room = { left: number; right: number; top: number; bottom: number }
/** Whether the AI's pointer is out of the orb, which is at `at` in physical virtual-desktop pixels unless it is hidden. */
export type Trip = { trip: number; out: boolean; at: [number, number] | null }
/** `hover`: the mouse is over a drawn part of the bar. */
type Native = { chime: Sound; hover: boolean; room: Room; trip: Trip }

/** What the windows themselves have to say. In a plain browser `dispatchEvent(new CustomEvent('trip', { detail }))` says it. */
export function onNative<K extends keyof Native>(name: K, fn: (x: Native[K]) => void): () => void {
  if (import.meta.env.DEV && mock) {
    const f = (e: Event) => fn((e as CustomEvent).detail)
    addEventListener(name, f)
    return () => removeEventListener(name, f)
  }
  const off = listen<Native[K]>(name, (e) => fn(e.payload))
  return () => { off.then((f) => f()) }
}

/** Physical virtual-desktop position of this window, re-reported when it moves. */
export async function watchOrigin(fn: (p: Point) => void): Promise<() => void> {
  if (import.meta.env.DEV && mock) return fn({ x: 0, y: 0 }), () => {}
  const w = getCurrentWindow()
  const off = await w.onMoved((e) => fn(e.payload))
  fn(await w.innerPosition())
  return off
}
