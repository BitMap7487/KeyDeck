import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { getCurrentWindow } from '@tauri-apps/api/window'
import './index.css'
import App from './App.tsx'
import Toast from './Toast.tsx'

// One bundle serves both windows: the launcher ("main") and the notification ("toast").
const Root = getCurrentWindow().label === 'toast' ? Toast : App

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
)
