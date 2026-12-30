// Passes messages between the page in front and Skyfall on this PC. Chrome keeps this alive while the port is open.
let port = null
let opened = 0
let followed = null

function connect() {
  if (port || Date.now() - opened < 30000) return
  opened = Date.now()
  // Waits, without doing anything, until Skyfall runs. Fails at once where the user has not allowed it in Skyfall's settings.
  port = chrome.runtime.connectNative('app.skyfall.browser')
  port.onMessage.addListener(ask)
  port.onDisconnect.addListener(() => {
    void chrome.runtime.lastError
    port = null
    rest()
    // Skyfall was closed. Something that never worked is only tried again with the next page.
    if (Date.now() - opened > 5000) { opened = 0; connect() }
  })
}

const tell = (tab, m) => chrome.tabs.sendMessage(tab, m).catch(() => {})
function rest() {
  if (followed !== null) tell(followed, { op: 'rest' })
  followed = null
}

async function ask(m) {
  if (m.op === 'rest') return rest()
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
    } else answer = await chrome.tabs.sendMessage(m.tab, m, { frameId: m.frame })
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
