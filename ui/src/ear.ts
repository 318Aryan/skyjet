import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

/** The connection over which ChatGPT listens (app/src/ear.rs). It gets only the sound that comes from there, never a microphone, and what it says is not played. */
type Order = { open?: boolean; answer?: string; sound?: string }
/** Chromium only, and not in TypeScript's own list yet. */
declare class MediaStreamTrackGenerator extends MediaStreamTrack { constructor(o: { kind: 'audio' }); writable: WritableStream<AudioData> }

let pc: RTCPeerConnection | null = null
let out: WritableStreamDefaultWriter<AudioData> | null = null
let at = 0

function close() { pc?.close(); out?.close().catch(() => {}); pc = out = null }

async function open() {
  close()
  const track = new MediaStreamTrackGenerator({ kind: 'audio' }), mine = (pc = new RTCPeerConnection())
  out = track.writable.getWriter(); at = 0
  mine.addTrack(track, new MediaStream([track]))
  mine.createDataChannel('oai-events')
  mine.onconnectionstatechange = () => { if (mine === pc && mine.connectionState === 'connected') invoke('ear_page', { sdp: null }) }
  await mine.setLocalDescription(await mine.createOffer())
  await new Promise<void>((done) => {
    const look = () => { if (mine.iceGatheringState === 'complete') done() }
    mine.onicegatheringstatechange = look; look(); setTimeout(done, 2500)
  })
  if (mine === pc) await invoke('ear_page', { sdp: mine.localDescription!.sdp })
}

function play(sound: string) {
  if (!out) return
  const b = Uint8Array.from(atob(sound), (c) => c.charCodeAt(0)), n = b.length / 2
  out.write(new AudioData({ format: 's16', sampleRate: 16000, numberOfFrames: n, numberOfChannels: 1, timestamp: at, data: b })).catch(() => {})
  at += (n / 16000) * 1e6
}

export const hear = () => listen<Order>('ear', ({ payload: o }) => {
  if (o.sound) play(o.sound)
  else if (o.answer) pc?.setRemoteDescription({ type: 'answer', sdp: o.answer }).catch(close)
  else if (o.open) open().catch(close)
  else close()
})
