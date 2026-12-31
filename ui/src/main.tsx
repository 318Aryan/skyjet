import { createRoot } from 'react-dom/client'
import { Bar } from './bar'
import { hear } from './ear'
import { Overlay } from './overlay'
import { HomeWindow } from './home'
import { Setup } from './setup'
import './style.css'

const w = new URLSearchParams(location.search).get('w') ?? 'bar'
document.documentElement.dataset.w = w
if (w === 'bar' && '__TAURI_INTERNALS__' in globalThis) hear()
createRoot(document.getElementById('root')!).render(w === 'settings' ? <HomeWindow /> : w === 'setup' ? <Setup /> : w === 'overlay' ? <Overlay /> : <Bar />)
