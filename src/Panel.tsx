import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { KeyButton, Keycaps, Toggle } from './controls'
import { useSettings } from './useSettings'

/** Transparent room around the card (p-3 on each side). */
const CHROME = 24

const act = (action: string) => invoke('panel_action', { action })

/** The quick settings panel that opens above the tray icon. */
export default function Panel() {
  const { settings, save, setLaunchAtLogin } = useSettings()
  const cardRef = useRef<HTMLDivElement>(null)
  const [error, setError] = useState<string | null>(null)
  const ready = settings !== null

  useEffect(() => {
    const card = cardRef.current
    if (!card) return
    const fit = new ResizeObserver(() => invoke('resize_panel', { height: card.offsetHeight + CHROME }))
    fit.observe(card)
    return () => fit.disconnect()
  }, [ready])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') invoke('hide_panel')
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  if (!settings) return null
  const config = settings.config
  const commit = (next: typeof config) => save(next).then(setError)
  const lists = [
    ['plugins', 'Plugins', settings.plugins.length - config.disabledPlugins.length, 'Switch on or off'],
    ['aliases', 'Aliases', Object.keys(config.aliases).length, 'Edit'],
    ['quicklinks', 'Quicklinks', Object.keys(config.quicklinks).length, 'Edit'],
    ['apps', 'Hidden apps', config.hide.length, 'Edit'],
  ] as const

  return (
    <div className="p-3 font-sans text-ink">
      <div ref={cardRef} className="animate-pop rounded-2xl border border-case-edge bg-linear-to-b from-case-hi to-case-lo p-2 shadow-[0_0_0_1px_rgba(0,0,0,0.75),inset_0_1px_0_rgba(255,255,255,0.1),0_8px_20px_-6px_rgba(0,0,0,0.6)]">
        <div className="flex items-center justify-between px-2 pt-1 pb-3">
          <div className="flex items-center gap-2.5">
            <div className="flex h-[30px] w-[30px] items-center justify-center rounded-md border-b-[3px] border-accent-edge bg-accent font-mono font-bold text-accent-ink">&gt;</div>
            <div>
              <h1 className="text-[15px] font-semibold">KeyDeck</h1>
              <div className="text-[11.5px] text-muted">Version {settings.version}</div>
            </div>
          </div>
          <KeyButton accent onClick={() => act('launcher')}>
            Open launcher
          </KeyButton>
        </div>

        <div className="rounded-xl border border-black/60 bg-well px-3.5 py-1 shadow-[inset_0_2px_6px_rgba(0,0,0,0.65)]">
          <button type="button" onClick={() => act('general')} className="flex min-h-11 w-full items-center justify-between border-b border-white/[0.06] text-left text-[13.5px]">
            <span>Hotkey</span>
            <Keycaps hotkey={config.hotkey} />
          </button>
          {(
            [
              ['Launch at login', settings.launchAtLogin, (on: boolean) => setLaunchAtLogin(on).catch((e) => setError(String(e)))],
              ['Programs on PATH', config.pathPrograms, (on: boolean) => commit({ ...config, pathPrograms: on })],
              ['Check for updates at startup', config.checkUpdates, (on: boolean) => commit({ ...config, checkUpdates: on })],
            ] as const
          ).map(([name, on, change]) => (
            <div key={name} className="flex min-h-11 items-center justify-between border-b border-white/[0.06] text-[13.5px]">
              <span>{name}</span>
              <Toggle label={name} on={on} onChange={change} />
            </div>
          ))}
          {lists.map(([tab, name, count, what]) => (
            <button key={tab} type="button" onClick={() => act(tab)} className="flex min-h-11 w-full items-center justify-between border-b border-white/[0.06] text-left text-[13.5px] last:border-b-0">
              <span>
                {name} <span className="text-muted">{count}</span>
              </span>
              <span className="text-xs text-muted">{what} ›</span>
            </button>
          ))}
        </div>

        {error && (
          <p role="status" className="px-2 pt-2 text-xs text-accent">
            {error}
          </p>
        )}

        <div className="flex gap-2 px-1 pt-2.5">
          <KeyButton className="flex-1" onClick={() => act('update')}>
            Check for updates
          </KeyButton>
          <KeyButton className="flex-1" onClick={() => act('quit')}>
            Quit
          </KeyButton>
        </div>
        <div className="flex justify-center gap-4 pt-1 text-xs">
          {(
            [
              ['plugins-folder', 'Plugins folder'],
              ['logs', 'Logs'],
              ['general', 'All settings'],
            ] as const
          ).map(([id, label]) => (
            <button key={id} type="button" onClick={() => act(id)} className="min-h-9 text-muted hover:text-ink">
              {label}
            </button>
          ))}
        </div>
      </div>
    </div>
  )
}
