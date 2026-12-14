import { StrictMode, type JSX } from 'react'
import { createRoot } from 'react-dom/client'
import { getCurrentWindow } from '@tauri-apps/api/window'
import './index.css'
import App from './App.tsx'
import Toast from './Toast.tsx'
import Settings from './Settings.tsx'
import Panel from './Panel.tsx'

// One bundle serves every window: the launcher ("main"), the notification ("toast"), the
// settings ("settings") and the tray panel ("panel").
const pages: Record<string, () => JSX.Element | null> = { toast: Toast, settings: Settings, panel: Panel }
const Root = pages[getCurrentWindow().label] ?? App

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
)
