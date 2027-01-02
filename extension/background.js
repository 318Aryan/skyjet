// Passes messages between the page in front and Skyjet on this PC. Chrome keeps this alive while the port is open.
let port = null
let opened = 0
let followed = null

function connect() {
  if (port || Date.now() - opened < 30000) return
  opened = Date.now()
  // Waits, without doing anything, until Skyjet runs. Fails at once where the user has not allowed it in Skyjet's settings.
  port = chrome.runtime.connectNative('app.skyfall.browser')
  port.onMessage.addListener(ask)
  port.onDisconnect.addListener(() => {
    void chrome.runtime.lastError
    port = null
    rest()
    // Skyjet was closed. Something that never worked is only tried again with the next page.
    if (Date.now() - opened > 5000) { opened = 0; connect() }
  })
}

const tell = (tab, m) => chrome.tabs.sendMessage(tab, m).catch(() => {})
function rest() {
  if (followed !== null) tell(followed, { op: 'rest' })
  followed = null
}

/** The tabs that are open, as their pages name themselves: an extension without the right "tabs" is not told. Sleeping tabs do not answer. */
async function tabs() {
  const all = (await chrome.tabs.query({ windowType: 'normal' })).filter((t) => !t.incognito && !t.discarded && !t.frozen)
  const told = await Promise.all(all.map((t) => Promise.race([chrome.tabs.sendMessage(t.id, { op: 'who' }, { frameId: 0 }).catch(() => null), new Promise((r) => setTimeout(r, 200))])))
  return all.flatMap((t, i) => told[i] ? [{ tab: t.id, window: t.windowId, index: t.index, active: t.active, used: t.lastAccessed ?? 0, ...told[i] }] : [])
}
/** Shows a tab, if it still has the page that was meant. */
async function go(m) {
  const now = await chrome.tabs.sendMessage(m.tab, { op: 'who' }, { frameId: 0 })
  if (now.url !== m.url || Date.now() > m.by) return { error: 'it shows something else by now' }
  const t = await chrome.tabs.update(m.tab, { active: true })
  await chrome.windows.update(t.windowId, { focused: true })
  return now
}

/** Skyjet may have brought newer files. The version on the disk decides, so this ends after one reload. A store renews its copies itself. */
async function renew() {
  if ((await chrome.management.getSelf()).installType !== 'development') return
  const { version } = await (await fetch(chrome.runtime.getURL('manifest.json'))).json()
  if (version.localeCompare(chrome.runtime.getManifest().version, 'en', { numeric: true }) > 0) chrome.runtime.reload()
}

async function ask(m) {
  if (m.op === 'rest') return rest()
  if (m.op === 'hello') return renew().catch(() => {})
  let answer
  try {
    if (m.op === 'look') {
      const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true })
      if (tab.incognito) throw 0
      if (followed !== tab.id) rest()
      followed = tab.id
      // The frames send what they have by themselves.
      tell(tab.id, { op: 'follow' })
      answer = { page: await chrome.tabs.sendMessage(tab.id, { op: 'look' }, { frameId: 0 }), tab: tab.id, frame: 0 }
    } else if (m.op === 'tabs') answer = { tabs: await tabs() }
    else if (m.op === 'go') answer = await go(m)
    else answer = await chrome.tabs.sendMessage(m.tab, m, { frameId: m.frame })
  } catch { /* no page of ours, or it is gone */ }
  port?.postMessage({ id: m.id, ...(answer ?? { gone: true }) })
}

chrome.runtime.onMessage.addListener((m, from, reply) => {
  connect()
  if (m === 'hello') reply(from.tab?.id === followed)
  else if (from.tab?.id === followed) port?.postMessage({ page: m, tab: from.tab.id, frame: from.frameId })
})
chrome.runtime.onStartup.addListener(connect)
chrome.runtime.onInstalled.addListener(connect)
connect()
