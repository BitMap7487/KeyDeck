import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { KeyButton, Keycaps } from './controls'
import { hotkeyFrom, useSettings } from './useSettings'
import slinky from './slinky.svg'

const LAST = 3
/** How far Slinky walks along the track per step, in pixels. */
const STRIDE = 144

const close = () => invoke('close_welcome')

const SETTINGS = [
  ['Aliases', 'dr can mean docker restart'],
  ['Quicklinks', 'g cats searches Google'],
  ['Hidden apps', 'Keep apps you never use out of the list'],
  ['Launch at login', 'Start in the tray when you sign in'],
] as const

/** The tour shown on the first start, and again from the tray menu. */
export default function Welcome() {
  const { settings, save } = useSettings()
  const [step, setStep] = useState(0)
  const [capturing, setCapturing] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!capturing || !settings) return
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault()
      if (e.key === 'Escape') return setCapturing(false)
      const hotkey = hotkeyFrom(e)
      if (!hotkey) return
      setCapturing(false)
      if (!hotkey.includes('+')) return setError('Hold Ctrl, Alt or Shift with the key.')
      save({ ...settings.config, hotkey }).then(setError)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  if (!settings) return <div className="h-full bg-case-lo" />
  const go = (next: number) => {
    setCapturing(false)
    setStep(next)
  }

  return (
    <div className="flex h-full flex-col gap-[18px] bg-linear-to-b from-case-hi to-case-lo px-7 py-6 font-sans text-ink">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2.5">
          <div className="flex h-[26px] w-[26px] items-center justify-center rounded-md border-b-[3px] border-accent-edge bg-accent font-mono text-sm font-bold text-accent-ink">&gt;</div>
          <span className="text-sm font-semibold">Welcome to KeyDeck</span>
        </div>
        <span className="text-xs text-muted">
          Step {step + 1} of {LAST + 1}
        </span>
      </div>

      <main aria-live="polite" className="flex flex-1 flex-col gap-3 rounded-xl border border-black/60 bg-well px-6 py-5 shadow-[inset_0_2px_6px_rgba(0,0,0,0.65)]">
        {step === 0 && (
          <>
            <h1 className="text-[21px] font-semibold">Open it from anywhere</h1>
            <p className="text-[13.5px] leading-normal text-muted">
              KeyDeck runs quietly in the background. Press the hotkey in any app and the launcher appears. Type to find apps, run commands or use a plugin.
            </p>
            <div className="mt-1.5 flex items-center justify-between gap-4">
              <Keycaps hotkey={settings.config.hotkey} />
              <KeyButton onClick={() => setCapturing(!capturing)}>{capturing ? 'Cancel' : 'Change'}</KeyButton>
            </div>
            <p role="status" className={`text-[12.5px] ${error ? 'text-accent' : 'text-muted'}`}>
              {error ?? (capturing ? 'Press the new keys now, or Esc to cancel' : '')}
            </p>
          </>
        )}

        {step === 1 && (
          <>
            <h1 className="text-[21px] font-semibold">Find it in the tray</h1>
            <p className="text-[13.5px] leading-normal text-muted">
              There is no window to keep open. Click the KeyDeck icon next to the clock for quick settings, or right-click it for the full menu.
            </p>
            <div aria-hidden="true" className="mt-1.5 flex items-center gap-3.5 self-center rounded-lg border border-case-edge bg-case-lo px-4 py-2.5">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" className="text-muted">
                <path d="M8 14l4-4 4 4" />
              </svg>
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" className="text-muted">
                <path d="M5 9v6h4l5 4V5L9 9z" />
              </svg>
              <div className="flex h-[22px] w-[22px] items-center justify-center rounded-[5px] bg-accent font-mono text-xs font-bold text-accent-ink shadow-[0_0_0_3px_rgba(240,84,111,0.35)]">&gt;</div>
            </div>
          </>
        )}

        {step === 2 && (
          <>
            <h1 className="text-[21px] font-semibold">Plugins add commands</h1>
            <p className="text-[13px] leading-normal text-muted">
              A plugin is one .js file in the plugins folder. Type its trigger word to run it; whatever you type after the word is passed along.
            </p>
            {settings.plugins.length > 0 && (
              <div className="flex flex-col gap-2">
                <div className="text-[11px] font-semibold tracking-[0.14em] text-muted uppercase">In your plugins folder</div>
                <div className="flex flex-wrap gap-1.5">
                  {settings.plugins.map((p) => (
                    <span key={p.trigger} className="rounded-md border border-case-edge bg-case-lo px-2 py-0.5 font-mono text-[12.5px]">
                      {p.trigger}
                    </span>
                  ))}
                </div>
              </div>
            )}
            <p className="text-[13px] leading-normal text-muted">
              Each plugin says what it needs, such as the clipboard or the shell, and asks you before its first run. Switch plugins on or off in Settings.
            </p>
            <div>
              <KeyButton onClick={() => invoke('open_plugins_folder')}>Open plugins folder</KeyButton>
            </div>
          </>
        )}

        {step === 3 && (
          <>
            <h1 className="text-[21px] font-semibold">Make it yours</h1>
            <p className="text-[13px] leading-normal text-muted">Open Settings from the tray, or type settings in the launcher. Changes are saved right away.</p>
            <div className="grid grid-cols-2 gap-2">
              {SETTINGS.map(([name, help]) => (
                <div key={name} className="rounded-lg border border-white/[0.06] bg-case-lo px-3 py-2">
                  <div className="text-[13px]">{name}</div>
                  <div className="mt-0.5 text-xs text-muted">{help}</div>
                </div>
              ))}
            </div>
            <div className="flex items-center justify-between gap-3">
              <span className="text-xs text-muted">See this again from the tray menu.</span>
              <KeyButton onClick={() => invoke('open_settings', { tab: 'general' })}>Open settings</KeyButton>
            </div>
          </>
        )}
      </main>

      <div aria-hidden="true" className="relative h-11 shrink-0">
        <div className="absolute inset-x-0 bottom-1 h-[3px] rounded-sm bg-key-edge" />
        <div className="absolute bottom-1 left-0 h-[3px] rounded-sm bg-accent transition-[width] duration-300" style={{ width: step * STRIDE + 36 }} />
        <img src={slinky} alt="" className="absolute bottom-1.5 h-10 w-[72px] transition-[left] duration-300" style={{ left: step * STRIDE }} />
      </div>

      <div className="flex items-center justify-between">
        <button type="button" onClick={() => (step === 0 ? close() : go(step - 1))} className="min-h-9 text-[13px] text-muted hover:text-ink focus-visible:outline-2 focus-visible:outline-accent">
          {step === 0 ? 'Skip' : 'Back'}
        </button>
        <KeyButton accent onClick={() => (step === LAST ? close() : go(step + 1))}>
          {step === LAST ? 'Done' : 'Next'}
        </KeyButton>
      </div>
    </div>
  )
}
