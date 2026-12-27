import { createRoot } from 'react-dom/client'
import { Bar } from './bar'
import { Overlay } from './overlay'
import { SettingsWindow } from './settings'
import './style.css'

const w = new URLSearchParams(location.search).get('w') ?? 'bar'
document.documentElement.dataset.w = w
createRoot(document.getElementById('root')!).render(w === 'settings' ? <SettingsWindow /> : w === 'overlay' ? <Overlay /> : <Bar />)
