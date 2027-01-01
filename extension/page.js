// Runs in every page and frame, and does nothing until Skyjet asks about the page in front.
// Values of password fields never leave this file.
(() => {
  const MAX = 400
  const LONG = 500
  const BUDGET = 150
  const doc = crypto.getRandomValues(new Uint32Array(1))[0] >>> 1
  const ids = new WeakMap()
  const nodes = new Map()
  const secrets = new WeakSet()
  let next = 0

  function idOf(n) {
    let id = ids.get(n)
    if (!id) { ids.set(n, id = ++next); nodes.set(id, new WeakRef(n)) }
    if (nodes.size > 20000) for (const [i, r] of nodes) if (!r.deref()?.isConnected) nodes.delete(i)
    return id
  }

  // ---- What things are called

  const ROLES = {
    button: 'button', link: 'hyperlink', checkbox: 'checkbox', switch: 'checkbox', menuitemcheckbox: 'menuitem', menuitemradio: 'menuitem', menuitem: 'menuitem', radio: 'radiobutton',
    textbox: 'edit', searchbox: 'edit', combobox: 'combobox', option: 'listitem', tab: 'tabitem', treeitem: 'treeitem', slider: 'slider', spinbutton: 'spinner', gridcell: 'dataitem',
    heading: 'text', img: 'image',
  }
  const INPUTS = { button: 'button', submit: 'button', reset: 'button', image: 'button', file: 'button', color: 'button', checkbox: 'checkbox', radio: 'radiobutton', range: 'slider', number: 'spinner' }
  // Pressing anything inside one of these presses it.
  const PRESSED = new Set(['button', 'hyperlink', 'checkbox', 'radiobutton', 'menuitem', 'listitem', 'tabitem', 'treeitem'])
  const NAMED_BY_CONTENT = new Set([...PRESSED, 'dataitem', 'text'])

  function roleOf(e) {
    const said = ROLES[e.getAttribute('role')?.trim().split(/\s+/)[0].toLowerCase()]
    if (said) return said
    switch (e.localName) {
      case 'a': case 'area': return e.hasAttribute('href') ? 'hyperlink' : null
      case 'button': case 'summary': return 'button'
      case 'input': return e.type === 'hidden' ? null : INPUTS[e.type] ?? (e.list ? 'combobox' : 'edit')
      case 'textarea': return 'edit'
      case 'select': return e.multiple || e.size > 1 ? 'list' : 'combobox'
      case 'option': return 'listitem'
      case 'img': case 'svg': return 'image'
      case 'h1': case 'h2': case 'h3': case 'h4': case 'h5': case 'h6': return 'text'
    }
    if (e.isContentEditable && !e.parentElement?.isContentEditable) return 'edit'
    return e.hasAttribute('aria-label') || e.hasAttribute('aria-labelledby') ? 'group' : null
  }

  function secret(e) {
    if (e.localName !== 'input' && e.localName !== 'textarea') return false
    // One that was made readable with "show password" is still one.
    if (e.type === 'password' || /\b(current|new)-password\b/.test(e.autocomplete) || getComputedStyle(e).webkitTextSecurity !== 'none') secrets.add(e)
    return secrets.has(e)
  }
  // Also one that is made readable before Skyjet first asks.
  for (const type of ['focusin', 'input']) addEventListener(type, (ev) => { const e = ev.composedPath()[0]; if (e.type === 'password') secrets.add(e) }, { capture: true, passive: true })

  const clean = (s) => { s = (s ?? '').replace(/\s+/g, ' ').trim(); return s.length > LONG ? s.slice(0, LONG) + '…' : s }
  const hidden = (e) => e.getAttribute('aria-hidden') === 'true' || e.inert || !e.checkVisibility({ visibilityProperty: true }) && getComputedStyle(e).display !== 'contents'

  /** Asking for a closed one takes long, so only elements with a name of their own making are asked. */
  const shadow = (e) => e.shadowRoot ?? (e.localName?.includes('-') ? chrome.dom.openOrClosedShadowRoot(e) : null)

  /** Children as they are drawn: through shadow roots, and with what is put into slots. */
  function kids(n) {
    if (n.localName === 'slot') { const put = n.assignedNodes(); if (put.length) return put }
    return (shadow(n) ?? n).childNodes
  }

  /** Text as it reads. Parts of one word stay together, or "D" and "elete" would hide what a button does.
      shortcut: words that only the style sheet adds are not seen; a control with nothing else has no name, and Skyjet asks about those. */
  function words(n, depth = 0) {
    let out = ''
    for (const c of kids(n)) {
      if (out.length > LONG || depth > 30) break
      if (c.nodeType === 3) out += c.data
      else if (c.nodeType === 1 && !['script', 'style', 'noscript', 'template', 'input', 'textarea', 'select'].includes(c.localName) && !hidden(c)) {
        const t = c.getAttribute('aria-label') || c.alt || words(c, depth + 1)
        out += getComputedStyle(c).display.startsWith('inline') && c.localName !== 'img' && c.localName !== 'svg' ? t : ` ${t} `
      }
    }
    return out
  }

  function nameOf(e, role) {
    const by = e.getAttribute('aria-labelledby')?.trim().split(/\s+/).map((id) => e.getRootNode().getElementById?.(id)).filter(Boolean).map((x) => x.getAttribute('aria-label') || words(x)).join(' ')
    let own = clean(by) || clean(e.getAttribute('aria-label'))
    if (!own && e.localName === 'input' && role === 'button') own = clean({ submit: e.value || 'Submit', reset: e.value || 'Reset', button: e.value, image: e.alt || e.value || 'Submit' }[e.type])
    if (!own && e.labels?.length) own = clean([...e.labels].map((l) => words(l)).join(' '))
    if (!own && role === 'image') own = clean(e.alt || e.querySelector?.(':scope > title')?.textContent)
    if (!own && NAMED_BY_CONTENT.has(role)) own = clean(words(e))
    return own || clean(e.getAttribute('title')) || clean(e.getAttribute('placeholder') || e.getAttribute('aria-placeholder'))
  }

  function valueOf(e, role) {
    if (role === 'checkbox') return (e.checked ?? e.getAttribute('aria-checked') === 'true') ? 'on' : 'off'
    if (role === 'hyperlink') return clean(e.href)
    if (e.localName === 'select') return clean([...e.selectedOptions].map((o) => o.label).join(', '))
    if (e.localName === 'input' && role !== 'button' && role !== 'radiobutton') return clean(e.value)
    if (e.localName === 'textarea') return clip(e.value)
    if (role === 'edit') return clip(e.innerText)
    return clean(e.getAttribute('aria-valuetext') || e.getAttribute('aria-valuenow'))
  }
  const clip = (s) => s.length > LONG ? s.slice(0, LONG) + '…' : s

  const able = (e) => !e.matches(':disabled') && e.getAttribute('aria-disabled') !== 'true'

  function active() {
    let e = document.activeElement
    for (let r; e && (r = shadow(e)) && r.activeElement;) e = r.activeElement
    return e
  }
  const under = (x, y) => {
    let e = document.elementFromPoint(x, y)
    for (let r, i; e && (r = shadow(e)) && (i = r.elementFromPoint(x, y)) && i !== e;) e = i
    return e
  }
  const parent = (n) => n.assignedSlot ?? n.parentNode ?? n.host
  function within(n, e) { for (; n; n = parent(n)) if (n === e) return true; return false }

  // ---- Reading what is in view

  const cut = (r, c) => {
    const x = Math.max(r.left, c.left), y = Math.max(r.top, c.top), right = Math.min(r.right, c.right), bottom = Math.min(r.bottom, c.bottom)
    return right - x >= 1 && bottom - y >= 1 ? { left: x, top: y, right, bottom } : null
  }

  /** Where this frame is in its page: its number among its siblings, from the top down. A page cannot fake it. */
  function path() {
    const p = []
    for (let w = window; w !== top; w = w.parent) {
      let i = 0
      while (i < w.parent.length && w.parent[i] !== w) i++
      // shortcut: a frame inside a shadow root has no number and is left out; ask for "webNavigation" if one is missed.
      if (i === w.parent.length) return null
      p.unshift(i)
    }
    return p
  }

  function read() {
    let end = performance.now() + BUDGET
    const view = { left: 0, top: 0, right: innerWidth, bottom: innerHeight }
    const items = [], range = document.createRange(), focus = document.hasFocus() ? active() : null
    const add = (n, depth, role, name, value, r, flags) => items.push([idOf(n), depth, role, name, value, Math.round(r.left * 10) / 10, Math.round(r.top * 10) / 10, Math.round((r.right - r.left) * 10) / 10, Math.round((r.bottom - r.top) * 10) / 10, flags])

    const met = new WeakSet()
    let skipped = false

    /** `said`: the name of the control around, which its own text would only repeat. */
    function walk(n, depth, clipped, said) {
      for (const c of kids(n)) {
        if (items.length >= MAX || performance.now() > end) return
        one(c, depth, clipped, said)
      }
    }
    function one(c, depth, clipped, said) {
      if (c.nodeType === 3) {
        const t = clean(c.data)
        if (!t || said?.includes(t)) return
        const e = c.parentElement ?? c.getRootNode().host
        range.selectNodeContents(c)
        const r = cut(range.getBoundingClientRect(), clipped)
        if (r && e?.checkVisibility({ visibilityProperty: true, opacityProperty: true })) add(c, depth, 'text', t, '', r, 1)
        return
      }
      if (c.nodeType !== 1 || c.localName === 'script' || c.localName === 'style') return
      const box = c.getBoundingClientRect()
      if (!box.width && !box.height && !c.checkVisibility() && getComputedStyle(c).display !== 'contents' || c.inert || c.getAttribute('aria-hidden') === 'true') return
      // What is fixed or placed freely may leave the box that cuts off its surroundings.
      let seen = cut(box, clipped), around = clipped
      if (!seen && clipped !== view && (seen = cut(box, view))) {
        if (within(under((seen.left + seen.right) / 2, (seen.top + seen.bottom) / 2), c)) around = view
        else seen = null
      }
      met.add(c)
      // A long page is mostly out of view. What leaves its place, and so escapes this, is looked for below.
      if (!seen && box.width && box.height && !cut(box, view) && c.scrollHeight <= c.clientHeight + 1 && c.scrollWidth <= c.clientWidth + 1) { skipped = true; return }
      let d = depth, name = said
      if (seen) {
        if (c.localName === 'iframe' || c.localName === 'frame') {
          const s = getComputedStyle(c), i = [...Array(window.length).keys()].find((i) => window[i] === c.contentWindow)
          const left = box.left + c.clientLeft + parseFloat(s.paddingLeft), up = box.top + c.clientTop + parseFloat(s.paddingTop)
          if (i !== undefined && s.visibility === 'visible') add(c, depth, 'frame', String(i), '', { left, top: up, right: left + c.clientWidth - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight), bottom: up + c.clientHeight - parseFloat(s.paddingTop) - parseFloat(s.paddingBottom) }, 1)
          return
        }
        const role = roleOf(c)
        if (role && c.checkVisibility({ visibilityProperty: true })) {
          const own = nameOf(c, role), hide = secret(c)
          if (own || !['group', 'image', 'text', 'dataitem', 'listitem', 'list'].includes(role)) {
            if (role !== 'text' && role !== 'image' || own !== said) {
              add(c, depth, role, own, hide ? '' : valueOf(c, role), seen, (able(c) ? 1 : 0) | (c === focus ? 2 : 0) | (hide ? 4 : 0))
              d = depth + 1
            }
            if (NAMED_BY_CONTENT.has(role)) name = own
            // The value says it already.
            if (role === 'edit' || c.localName === 'select' && role === 'combobox' || role === 'image') return
          }
        }
        if ((c.scrollHeight > c.clientHeight || c.scrollWidth > c.clientWidth) && c !== document.body && c !== document.documentElement && getComputedStyle(c).overflow !== 'visible') around = cut(box, around) ?? around
      }
      const root = shadow(c)
      if (root) watch(root)
      walk(c, d, around, name)
    }
    if (document.documentElement) walk(document.documentElement, 1, view, '')
    // Also when the time was up before the part in view came.
    if (performance.now() > end) { skipped = true; end += BUDGET / 3 }
    if (skipped) for (let y = 0.05; y < 1; y += 0.1) for (let x = 0.05; x < 1 && performance.now() < end; x += 0.1) {
      let e = under(x * innerWidth, y * innerHeight), first = null
      for (; e && !met.has(e); e = parent(e)) if (e.nodeType === 1 && cut(e.getBoundingClientRect(), view)) first = e
      if (first) one(first, 1, view, '')
    }
    const s = document.scrollingElement
    return { doc, n: ++count, path: path(), url: location.href, title: clean(document.title), w: innerWidth, h: innerHeight, dpr: devicePixelRatio, zoom: visualViewport?.scale ?? 1,
      more: !!s && s.scrollHeight > s.clientHeight && s.scrollTop < 0.99 * (s.scrollHeight - s.clientHeight), items }
  }

  // ---- Reading the whole page

  const WHOLE = 100000
  const LISTED = 'li,article,tr,[role=listitem],[role=article],[role=row],[role=option]'
  const GAPS = ['', ' ', ' | ', '\n']

  /** Whether this is one entry of a list, such as a product with its name, price and link, and not several.
      shortcut: entries that share neither a class nor a role, or hold several long links of their own, stay on lines of their own. */
  function entry(c) {
    const key = (x) => x && `${x.localName} ${x.classList[0] ?? ''}`
    const listed = c.matches(LISTED), before = c.previousElementSibling, after = c.nextElementSibling
    // One of three in a row.
    const alike = [[before, after], [after, after?.nextElementSibling], [before, before?.previousElementSibling]].some((two) => two.every((x) => key(x) === key(c)))
    if (!listed && !alike || c.textContent.length > 1500) return false
    const links = [...c.querySelectorAll('a[href]')]
    if (!links.length) return c.matches('a[href]') || listed && !c.querySelector(LISTED)
    const leads = (x) => x.textContent.length >= 30 ? (x.matches('a[href]') ? x : x.querySelector('a[href]'))?.href : undefined
    return !links.some((a) => {
      for (let x = a; x !== c; x = x.parentNode) {
        const y = x.nextElementSibling
        if (y && key(x) === key(y) && leads(x) && leads(y) && leads(x) !== leads(y)) return true
      }
    })
  }

  /** Puts everything the page says into `out`, also what is out of view: text, and between it links, fields and frames. A row of a
      table is one line with | between its cells, and so is an entry of a list. Stops now and then, so that the page can go on. */
  function* telling(out) {
    const range = document.createRange(), spans = new WeakMap()
    let gap = 0, size = 0, weight = 0, turn = performance.now() + 12

    const text = (t) => { if (typeof out.at(-1) === 'string') out[out.length - 1] += t; else out.push(t); size += t.length }
    const apart = (g) => { gap = Math.max(gap, g) }
    const close = () => { if (gap && size) text(GAPS[gap]); gap = 0 }
    const say = (t) => {
      const s = t.replace(/\s+/g, ' '), w = s.trim()
      if (s[0] === ' ') apart(1)
      if (!w) return
      close()
      text(w.slice(0, WHOLE))
      if (s.at(-1) === ' ') apart(1)
    }
    const put = (x, n) => { close(); out.push(x); size += n + 1 }

    function spoken(c, sep) {
      if (!c.data.trim()) return say(c.data)
      let e = c.parentElement ?? c.getRootNode().host
      while (e && getComputedStyle(e).display === 'contents') e = e.parentElement
      if (!e?.checkVisibility({ visibilityProperty: true, opacityProperty: true })) return
      range.selectNodeContents(c)
      const r = range.getBoundingClientRect()
      if (r.width < 1 || r.height < 1) return
      if (c.data.includes('\n') && /^(pre|break)/.test(getComputedStyle(e).whiteSpace)) c.data.split('\n').forEach((l, i) => { if (i) apart(sep); say(l) })
      else say(c.data)
    }
    function field(e) {
      const role = roleOf(e)
      if (!role || role === 'checkbox' || role === 'radiobutton' || !e.checkVisibility({ visibilityProperty: true })) return
      if (role === 'button') return say(` ${nameOf(e, role)} `)
      const hide = secret(e), value = e.localName === 'select' ? valueOf(e, role) : (e.value ?? e.innerText).slice(0, WHOLE)
      if (!value.trim()) return
      apart(1)
      put({ field: nameOf(e, role), value: hide ? '' : value, secret: hide }, hide ? 0 : value.length)
      apart(1)
    }

    /** `sep`: what stands for a new line here; within an entry and a cell it is less than one. */
    function* walk(n, sep) {
      for (const c of [...kids(n)]) {
        if (size > WHOLE) return
        if (performance.now() > turn) { yield; turn = performance.now() + 12 }
        if (c.nodeType === 3) { spoken(c, sep); continue }
        if (c.nodeType !== 1 || c.localName === 'script' || c.localName === 'style' || c.inert || c.getAttribute('aria-hidden') === 'true') continue
        const { display, visibility } = getComputedStyle(c)
        if (display !== 'contents' && !c.checkVisibility()) continue
        if (c.localName === 'br') { apart(sep); continue }
        if (['input', 'textarea', 'select'].includes(c.localName)) { field(c); continue }
        const around = display === 'table-cell' ? Math.min(sep, 2) : display.startsWith('inline-') ? 1 : /^(inline|contents|ruby)/.test(display) ? 0 : sep
        apart(around)
        if (c.localName === 'iframe' || c.localName === 'frame') {
          const i = [...Array(window.length).keys()].find((i) => window[i] === c.contentWindow)
          if (i !== undefined && visibility === 'visible' && c.clientWidth >= 30 && c.clientHeight >= 30) { apart(sep); put({ frame: i }, 0); apart(sep) }
        // What is short may be a code or a card number, which Skyjet judges by the field's name.
        } else if (c.isContentEditable && !c.parentElement?.isContentEditable && c.innerText.trim().length <= 100) field(c)
        else if (c.localName === 'tr' && sep === 3 && c.textContent.length <= 2000 && !c.querySelector('table')) yield* row(c)
        else {
          const before = size
          yield* walk(c, sep === 3 && around === 3 && entry(c) ? 2 : sep)
          if ((c.localName === 'a' || c.localName === 'area') && visibility === 'visible' && /^https?:/.test(c.href) && c.href.length < 4000 && weight < 2e6) {
            const name = nameOf(c, 'hyperlink')
            if (size === before) say(name)
            if (name) { const g = gap; gap = 0; put({ link: name, to: c.href }, 0); gap = g; weight += c.href.length + name.length }
          }
        }
        apart(around)
      }
    }
    function* row(tr) {
      // What reaches down from the rows above is said again, or the columns would shift.
      const down = spans.get(tr.parentNode) ?? []
      spans.set(tr.parentNode, down)
      let n = 0
      const cell = () => { if (n++) { gap = 0; text(' | ') } else { apart(3); close() } }
      const above = () => { for (let d; (d = down[n])?.rows > 0;) { d.rows--; cell(); say(d.text) } }
      for (const c of [...kids(tr)]) {
        if (c.localName !== 'td' && c.localName !== 'th' || !c.checkVisibility()) continue
        above()
        const at = n
        cell()
        if (c.getAttribute('aria-hidden') !== 'true') yield* walk(c, 1)
        for (let k = 1; k < Math.min(c.colSpan, 20); k++) cell()
        if (c.rowSpan !== 1) for (let k = at; k < n; k++) down[k] = { rows: (c.rowSpan || 1000) - 1, text: k === at ? clean(words(c)) : '' }
      }
      above()
    }
    if (document.documentElement) yield* walk(document, 3)
  }

  // ---- Telling Skyjet at once, but not more than a tenth of the time

  let following = false, last = '', timer = 0, sent = 0, cost = 0, count = 0, changed = 0
  const visible = () => window === top || innerWidth >= 30 && innerHeight >= 30

  function look() {
    const t = performance.now()
    const page = read()
    sent = performance.now()
    cost = sent - t
    last = JSON.stringify([page.items, page.url, page.title, page.more, page.path])
    return page
  }
  function send() {
    timer = 0
    if (!following || !visible()) return
    const before = last
    const page = look()
    if (last !== before) chrome.runtime.sendMessage(page).catch(rest)
  }
  function poke() { changed = performance.now(); if (following && !timer) timer = setTimeout(send, Math.max(0, sent + Math.max(100, 9 * cost) - performance.now())) }

  const observer = new MutationObserver(poke)
  let watched = new WeakSet()
  const SIGNS = ['scroll', 'input', 'change', 'focusin', 'focusout', 'load', 'toggle', 'transitionend', 'animationend']
  /** Neither changes nor scrolling inside a shadow root are told to the document around it. */
  function watch(root) {
    if (!following || watched.has(root)) return
    watched.add(root)
    observer.observe(root, { subtree: true, childList: true, attributes: true, characterData: true })
    for (const s of SIGNS) root.addEventListener(s, poke, { capture: true, passive: true })
  }
  function follow() {
    if (following) return
    following = true
    watch(document)
    addEventListener('resize', poke)
    poke()
  }
  function rest() {
    following = false
    clearTimeout(timer)
    timer = 0
    last = ''
    observer.disconnect()
    watched = new WeakSet()
  }

  // ---- The search field of the site

  const SEARCH = /(?<!\p{L})(search(?!\p{L})|searchb|such(e|en|feld|begriff)(?!\p{L})|(re)?cherche[rz]?(?!\p{L})|busca|búsqueda|buscar|pesquis|cerca(?!\p{L})|ricerca|zoek|szukaj|wyszukaj|sök(?!\p{L})|søk(?!\p{L})|søg(?!\p{L})|hae(?!\p{L})|hledat|keres|caută|ara(?!\p{L})|cari(?!\p{L})|tìm|поиск|найти|искать|пошук|αναζήτηση|חיפוש|بحث|खोज|सर्च|ढूंढ|ढूँढ)|검색|検索|搜索|搜尋|搜寻|ค้นหา/iu
  /** Looks through a list, a table or the results, not through the site; or asks for a place. */
  const PART = /(?<!\p{L})(filter|refine|narrow|find in|within|in (this|these|the) |this (page|list|table|folder|chat|channel|conversation)|by brand|brands|pin ?code|postcode|zip|city|locality|location|address|filtern|filtrar|filtrer)(?!\p{L})/iu
  /** What a button that only brings out the field says besides "search". */
  const AROUND = /(?<!\p{L})(open|toggle|show|expand|the|this|site|website|button|icon|menu|bar|box|field|form|input|here|for|(ctrl|cmd|command)k?|k|s)(?!\p{L})|[^\p{L}\p{M}]/giu
  const split = (s) => (s ?? '').replace(/([a-z])([A-Z])/g, '$1 $2').replace(/[-_.:/]+/g, ' ')
  /** What an element says of itself, and what its makers called it. */
  const said = (e) => `${nameOf(e, roleOf(e))} ${e.getAttribute('placeholder') ?? ''} ${e.getAttribute('aria-placeholder') ?? ''} ${e.getAttribute('title') ?? ''}`
  const called = (e) => split(`${e.getAttribute('name') ?? ''} ${e.id} ${e.getAttribute('data-testid') ?? ''}`)

  function* everything(root) {
    for (const e of root.querySelectorAll('*')) { yield e; const s = shadow(e); if (s) yield* everything(s) }
  }
  function around(e, css) { for (; e; e = parent(e)) if (e.matches?.(css)) return e; return null }

  /** False if something covers it. What is out of view is not known yet, and counts as reachable. */
  function reachable(e) {
    const r = e.getBoundingClientRect()
    if (r.bottom <= 0 || r.top >= innerHeight) return true
    return [.5, .2, .8].some((f) => within(under(r.left + r.width * f, r.top + r.height / 2), e))
  }

  /** The one field that searches this whole site, or else the one button that brings it out. Null if it is not clear which. */
  function searcher() {
    const fields = [], buttons = [], top = scrollY
    for (const e of everything(document)) {
      const input = e.localName === 'input', role = e.getAttribute('role')
      const types = input ? ['text', 'search'].includes(e.type) : e.localName === 'textarea' || e.isContentEditable && !e.parentElement?.isContentEditable && ['textbox', 'searchbox', 'combobox'].includes(role)
      const presses = !types && (e.localName === 'button' || e.localName === 'summary' || role === 'button' || e.localName === 'a' && e.hasAttribute('href') && e.origin === location.origin)
      if (!types && !presses || !able(e) || e.closest('[aria-hidden=true], [inert]') || !e.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue
      const r = e.getBoundingClientRect()
      if (r.height < 10 || r.width < (types ? 40 : 10) || r.right <= 0 || r.left >= innerWidth || r.bottom + top <= 0) continue
      const name = nameOf(e, roleOf(e))
      if (presses || e.readOnly) {
        // In the middle of a page such a button sends what was filled in around it, such as the dates of a flight.
        const head = around(e, 'header, [role=banner], nav, [role=search], search')
        if (presses && !head && r.top + top > 120 && !e.matches('[aria-haspopup], [aria-expanded], [aria-controls], [aria-keyshortcuts]')) continue
        if (presses && e.type === 'submit' && e.form && [...e.form.elements].some((x) => !['hidden', 'submit', 'button', 'fieldset'].includes(x.type) && x.checkVisibility())) continue
        // "Search" and "Open search Ctrl K", not "Search history". A picture alone goes by what its makers called it.
        const only = name ? SEARCH.test(name) && !name.replace(SEARCH, '').replace(AROUND, '') : presses && SEARCH.test(split(`${e.id} ${e.getAttribute('class') ?? ''} ${e.getAttribute('data-testid') ?? ''}`))
        if ((only || e.readOnly && SEARCH.test(said(e))) && reachable(e)) buttons.push({ e, name, opens: true, score: head ? 2 : 0 })
        continue
      }
      if (secret(e)) continue
      const form = e.form ?? around(e, 'form'), words = said(e), own = called(e)
      const place = around(e, '[role=search], search'), action = form?.getAttribute('action') ?? ''
      let score = (place ? 4 : 0) + (e.type === 'search' || role === 'searchbox' ? 3 : 0) + (SEARCH.test(words) ? 3 : 0) + (SEARCH.test(own) ? 2 : 0) + (SEARCH.test(split(action)) ? 2 : 0)
        + (/^(q|s|k|query|keywords?|term|kw|wd|search_query|_nkw)$/i.test(e.getAttribute('name') ?? '') && form?.method !== 'post' ? 1 : 0)
      if (!score) continue
      if (around(e, 'header, [role=banner]')) score += 2
      if (e === active()) score += 3
      if (PART.test(`${words} ${own}`) || around(e, 'table, [role=table], [role=grid], [role=listbox], [role=menu], [role=tree], aside, [role=complementary], fieldset')) score -= 5
      if (score >= 3 && reachable(e)) fields.push({ e, name, opens: false, score, form })
    }
    for (const all of [fields, buttons]) {
      const [a, b] = all.sort((a, b) => b.score - a.score)
      // The same one twice, in the head and in the middle of the page, is as good as one.
      if (a) return !b || a.score - b.score >= 2 || a.name && a.name === b.name || !a.opens && a.form?.getAttribute('action') && a.form.action === b.form?.action ? a : null
    }
    return null
  }

  // ---- Doing something with exactly one element

  /** The element as Skyjet was told of it, only if it is still the same one. */
  function find(m) {
    const n = nodes.get(m.el)?.deref()
    if (m.doc !== doc || !n?.isConnected) throw 'it is gone'
    if (Date.now() > m.by) throw 'too late'
    const e = n.nodeType === 3 ? n.parentElement : n
    if (!e) throw 'it is gone'
    if ((n.nodeType === 3 ? clean(n.data) : nameOf(e, roleOf(e))) !== m.name) throw 'it has changed'
    if (secret(e)) throw 'it is a password field'
    if (!able(e)) throw 'it is disabled'
    // What is judged by its own words must not press something with another name.
    if (!PRESSED.has(roleOf(e))) for (let c = n === e ? parent(e) : e; c; c = parent(c)) if (c.nodeType === 1 && PRESSED.has(roleOf(c)) && nameOf(c, roleOf(c)) !== m.name) throw `it is a part of "${nameOf(c, roleOf(c))}"; use that`
    return e
  }

  // The first listener of the page: a press that would land on anything but this element does not happen.
  let armed = null, hit = null
  for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) {
    addEventListener(type, (ev) => {
      if (!armed || !ev.isTrusted) return
      if (Date.now() > armed.until) { armed = null; return }
      const on = ev.composedPath().includes(armed.e) || ev.composedPath().some((x) => x.localName === 'label' && x.control === armed.e)
      if (!on) { ev.preventDefault(); ev.stopImmediatePropagation() }
      if (type === 'click') { hit = on; armed = null }
    }, true)
  }

  const soon = (ms = 0) => new Promise((r) => setTimeout(r, ms))
  /** After the next picture, when what comes into view has been told so. */
  const drawn = () => Promise.race([new Promise((r) => requestAnimationFrame(() => setTimeout(r))), soon(60)])

  const DO = {
    look,
    who: () => ({ url: location.href, title: clean(document.title) }),
    /** The search field of the site. With `show` it is brought into view. */
    async searcher(m) {
      if (Date.now() > m.by) throw 'too late'
      const s = searcher()
      if (!s) return {}
      const r = s.e.getBoundingClientRect()
      if (m.show && (r.top < 0 || r.bottom > innerHeight)) {
        s.e.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' })
        await drawn()
        if (!reachable(s.e)) return {}
      }
      return { doc, el: idOf(s.e), opens: s.opens, url: location.href }
    },
    /** The whole page; not at all rather than in part, when it takes too long. */
    async whole(m) {
      if (m.doc !== doc) throw 'it is gone'
      const whole = [], work = telling(whole)
      while (!work.next().done) { if (Date.now() > m.by) throw 'it takes too long'; await soon() }
      return { whole }
    },
    /** Whether the page is there and has come to rest, and how old it is.
        shortcut: what a page still fetches after that is not seen, unless it says that it is busy. */
    loaded() {
      const now = performance.now(), busy = [...document.querySelectorAll('[aria-busy=true],[role=progressbar]')].some((e) => e.checkVisibility({ visibilityProperty: true }))
      return { doc, age: now, loaded: following && !busy && document.readyState === 'complete' && now - Math.max(changed, performance.getEntriesByType('navigation')[0]?.loadEventEnd ?? 0) > 500 }
    },
    /** Gets ready for a press that Windows makes, because pages trust only those. */
    press(m) {
      const e = find(m)
      const inside = (r) => r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight
      let point = null
      // Of a text only its own lines, not the whole paragraph's box.
      const n = nodes.get(m.el).deref(), range = document.createRange()
      if (n !== e) range.selectNodeContents(n)
      const spots = () => {
        for (const r of (n === e ? e : range).getClientRects()) for (const [fx, fy] of [[.5, .5], [.2, .5], [.8, .5], [.5, .2], [.5, .8]]) {
          const x = r.left + r.width * fx, y = r.top + r.height * fy, at = under(x, y)
          if (at && (within(at, e) || at.closest('label')?.control === e)) return [x, y]
        }
        return null
      }
      if (!inside(e.getBoundingClientRect()) || !(point = spots())) { e.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' }); point = spots() }
      e.focus({ preventScroll: true })
      // A shop opens each product in a tab of its own. Links within the site stay in this one.
      for (let a = e; a; a = parent(a)) if (a.localName === 'a' && a.origin === location.origin && a.target === '_blank') a.target = '_self'
      hit = null
      armed = { e, until: Date.now() + 1000 }
      return { focused: active() === e, point }
    },
    /** What came of it. */
    async pressed() {
      for (let i = 0; i < 20 && hit === null && armed; i++) await soon(10)
      const was = hit
      armed = null
      await soon()
      return { hit: was }
    },
    async text(m) {
      const e = find(m)
      if (e.readOnly) throw 'it is read-only'
      e.focus({ preventScroll: true })
      const tell = () => { for (const [K, t] of [[InputEvent, 'input'], [Event, 'change']]) e.dispatchEvent(new K(t, { bubbles: true, composed: true, inputType: 'insertReplacementText' })) }
      if (e.localName === 'select') {
        const same = (a) => clean(a).toLowerCase() === clean(m.text).toLowerCase()
        const o = [...e.options].find((o) => same(o.label) || same(o.value))
        if (!o) throw `it has no such choice; there are: ${clean([...e.options].map((o) => o.label).join(', '))}`
        if (o.disabled) throw 'that choice is disabled'
        e.value = o.value
        o.selected = true
        tell()
        await soon()
        return { done: o.selected, focused: active() === e }
      }
      const plain = (s) => s.replace(/\r\n?/g, '\n').replace(/\n+$/, '')
      const now = () => plain('value' in e ? e.value : e.innerText)
      if ('value' in e) { e.value = m.text; tell() } else if (e.isContentEditable) {
        getSelection().selectAllChildren(e)
        document.execCommand(m.text ? 'insertText' : 'delete', false, m.text)
      } else throw 'it is not a text field'
      await soon()
      return { done: now() === plain(m.text), focused: active() === e }
    },
    async holds(m) {
      const e = find(m), same = (s) => s.replace(/\s+/g, ' ').trim()
      return { done: same('value' in e ? e.value : e.innerText) === same(m.text) }
    },
    async scroll(m) {
      if (Date.now() > m.by) throw 'too late'
      let e = under(m.x, m.y)
      if (e?.localName === 'iframe') {
        const r = e.getBoundingClientRect()
        return { into: [...Array(window.length).keys()].find((i) => window[i] === e.contentWindow), x: m.x - r.left - e.clientLeft, y: m.y - r.top - e.clientTop }
      }
      const root = document.scrollingElement
      const room = (at, size, view, by) => by > 0 ? size - view - at >= 1 : by < 0 && at >= 1
      const free = (e) => {
        if (e !== root) { const s = getComputedStyle(e); if (!/auto|scroll/.test(m.dy ? s.overflowY : s.overflowX)) return false }
        return m.dy ? room(e.scrollTop, e.scrollHeight, e.clientHeight, m.dy) : room(e.scrollLeft, e.scrollWidth, e.clientWidth, m.dx)
      }
      let any = root && root.scrollHeight > root.clientHeight
      for (; e; e = parent(e)) if (e.nodeType === 1 && (any ||= e.scrollHeight > e.clientHeight && /auto|scroll/.test(getComputedStyle(e).overflowY), free(e))) break
      // Something that draws itself, such as a map, wants the real wheel; so does a page that is at its end for good.
      if (!e) return any ? { moved: false } : {}
      const was = [e.scrollLeft, e.scrollTop]
      e.scrollBy({ left: m.dx, top: m.dy, behavior: 'instant' })
      await drawn()
      return { moved: e.scrollLeft !== was[0] || e.scrollTop !== was[1] }
    },
  }

  chrome.runtime.onMessage.addListener((m, _, reply) => {
    if (m.op === 'rest') return rest()
    if (m.op === 'follow') { follow(); if (window !== top) { clearTimeout(timer); send() } return }
    if (!DO[m.op]) return
    if (m.op === 'look') { follow(); return reply(look()) }
    Promise.resolve().then(() => DO[m.op](m)).then((r) => reply(r), (why) => reply({ error: String(why) }))
    return true
  })

  const hello = () => chrome.runtime.sendMessage('hello').then((yes) => { if (yes) follow() }, () => {})
  // Also a page that comes back when the user goes back.
  addEventListener('pageshow', (e) => { if (e.persisted) hello() })
  hello()
})()
