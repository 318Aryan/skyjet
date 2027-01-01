import { expect, test, vi } from 'vitest'
import source from '../../extension/background.js?raw'

/** The extension's background script, told by Skyjet that it runs. */
async function greeted(own: string, disk: string, installType = 'development') {
  let heard: (m: { op: string }) => Promise<void> = async () => {}
  const on = { addListener() {} }, reload = vi.fn()
  const chrome = {
    management: { getSelf: async () => ({ installType }) },
    runtime: {
      connectNative: () => ({ onMessage: { addListener: (f: typeof heard) => { heard = f } }, onDisconnect: on }),
      getManifest: () => ({ version: own }), getURL: (f: string) => f, reload, onMessage: on, onStartup: on, onInstalled: on,
    },
  }
  new Function('chrome', 'fetch', source)(chrome, async () => ({ json: async () => ({ version: disk }) }))
  await heard({ op: 'hello' })
  return reload.mock.calls.length
}

test('only a copy loaded by hand reloads itself, and only for newer files', async () => {
  expect(await greeted('0.2.0', '0.10.0')).toBe(1)
  expect(await greeted('0.2.0', '0.2.0')).toBe(0)
  expect(await greeted('0.2.0', '0.1.9')).toBe(0)
  expect(await greeted('0.2.0', '0.10.0', 'normal')).toBe(0)
})
