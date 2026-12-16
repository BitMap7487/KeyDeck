import { StrictMode, type JSX } from 'react'
import { createRoot } from 'react-dom/client'
import { getCurrentWindow } from '@tauri-apps/api/window'
import './index.css'
import App from './App.tsx'
import Toast from './Toast.tsx'
import Settings from './Settings.tsx'
import Panel from './Panel.tsx'
import Welcome from './Welcome.tsx'

// One bundle serves every window: the launcher ("main"), the notification ("toast"), the
// settings ("settings"), the tray panel ("panel") and the first-start tour ("welcome").
const pages: Record<string, () => JSX.Element | null> = { toast: Toast, settings: Settings, panel: Panel, welcome: Welcome }
const Root = pages[getCurrentWindow().label] ?? App

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
)
