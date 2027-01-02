/** Lines on a 16 by 16 grid, for a Mac, which does not have the icon font of Windows. Drawn for Skyjet. */
export const LINES = {
  extension: 'M6 3.5a1.5 1.5 0 0 1 3 0V5h3v3h1a1.5 1.5 0 0 1 0 3h-1v3H3V5h3z',
  mic: 'M8 2a2 2 0 0 1 2 2v4a2 2 0 0 1-4 0V4a2 2 0 0 1 2-2zM3.5 7.5a4.5 4.5 0 0 0 9 0M8 12v2.5',
  pause: 'M5.5 3v10M10.5 3v10', play: 'M4.5 3v10l8-5z', down: 'M3.5 6 8 10.5 12.5 6', back: 'M10 3.5 5.5 8l4.5 4.5', next: 'M6 3.5 10.5 8 6 12.5',
  check: 'M3 8.5 6.5 12 13 4.5', close: 'M3.5 3.5l9 9M12.5 3.5l-9 9',
  history: 'M2.5 8a5.5 5.5 0 1 0 1.7-4M2.5 2.5v3h3M8 5v3.5l2.5 1.5',
  info: 'M8 2.2a5.8 5.8 0 1 1 0 11.6A5.8 5.8 0 0 1 8 2.2M8 7.3v3.7M8 4.9v.2',
  keyboard: 'M1.5 4h13v8h-13zM4 6.5h.1M6.7 6.5h.1M9.3 6.5h.1M12 6.5h.1M5 9.5h6',
  lock: 'M3.5 7h9v6.5h-9zM5.5 7V5a2.5 2.5 0 0 1 5 0v2', memory: 'M3 2.5h8a2 2 0 0 1 2 2v9H5a2 2 0 0 1-2-2zM6 5.5h4M6 8h4', pulse: 'M1.5 8.5h3l2-5 3 9 2-4h3',
  warning: 'M8 2.5 14.5 13.5h-13zM8 6.5v3.5M8 11.8v.1',
  settings: 'M8 5.7a2.3 2.3 0 1 1 0 4.6 2.3 2.3 0 0 1 0-4.6M8 1.8v2M8 12.2v2M1.8 8h2M12.2 8h2M3.6 3.6 5 5M11 11l1.4 1.4M12.4 3.6 11 5M5 11l-1.4 1.4',
  remove: 'M2.5 4.5h11M6 4.5v-2h4v2M4 4.5l.7 9h6.6l.7-9M6.7 7v4M9.3 7v4', ai: 'M8 2l1.5 4.5L14 8l-4.5 1.5L8 14l-1.5-4.5L2 8l4.5-1.5z',
  home: 'M2 7.5 8 2.5l6 5M3.8 6.5v7h8.4v-7', usage: 'M3 13.5V8M8 13.5v-11M13 13.5V5.5',
  link: 'M6.5 9.5l3-3M7.5 4.5 9 3a2.8 2.8 0 0 1 4 4l-1.5 1.5M8.5 11.5 7 13a2.8 2.8 0 0 1-4-4l1.5-1.5',
  compose: 'M3 13l.7-3L11 2.7 13.3 5 6 12.3z', send: 'M8 13.5v-11M3.5 7 8 2.5 12.5 7',
}
export const MAC = (globalThis.navigator?.userAgent ?? '').includes('Mac OS X')
if (MAC) document.documentElement.classList.add('mac')
export const KEY_SAVED = MAC ? 'Key saved in the Mac keychain' : 'Key saved in Windows Credential Manager'
