import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

/** config.json, as Rust reads and saves it. */
export type Config = {
  hotkey: string
  aliases: Record<string, string>
  pathPrograms: boolean
  hide: string[]
  quicklinks: Record<string, string>
  disabledPlugins: string[]
  checkUpdates: boolean
  fileSearch: boolean
}

/** A plugin as the settings show it, with what it asks for and whether that is allowed. */
export type PluginRow = {
  trigger: string
  title: string
  file: string
  permissions: { name: string; label: string; detail: string }[]
  /** `approved`, `starter` (KeyDeck's own), `none` (asks for nothing) or `ask` (asks on next run). */
  access: 'approved' | 'starter' | 'none' | 'ask'
}

export type Settings = {
  config: Config
  plugins: PluginRow[]
  launchAtLogin: boolean
  version: string
  tab: string
  problem: string | null
}

/**
 * The settings, loaded again when another window saved them. `save` stores a new config and
 * applies it; it resolves to an error message, or null when it worked.
 */
export function useSettings() {
  const [settings, setSettings] = useState<Settings | null>(null)
  // Goes up on every load, but not when this window saves.
  const [revision, setRevision] = useState(0)

  useEffect(() => {
    const load = () =>
      invoke<Settings>('get_settings')
        .then((s) => {
          setSettings(s)
          setRevision((r) => r + 1)
        })
        .catch(console.error)
    load()
    const label = getCurrentWindow().label
    const off = listen<string>('keydeck://settings-changed', (e) => {
      if (e.payload !== label) load()
    })
    // Approving or revoking a plugin changes only the plugin list, so edits in progress stay.
    const offApprovals = listen('keydeck://approvals-changed', () => {
      invoke<Settings>('get_settings')
        .then((fresh) => setSettings((s) => (s ? { ...s, plugins: fresh.plugins } : fresh)))
        .catch(console.error)
    })
    return () => {
      off.then((f) => f())
      offApprovals.then((f) => f())
    }
  }, [])

  const save = async (config: Config): Promise<string | null> => {
    setSettings((s) => (s ? { ...s, config } : s))
    try {
      await invoke('save_settings', { config })
      return null
    } catch (e) {
      return String(e)
    }
  }

  const setLaunchAtLogin = async (enabled: boolean) => {
    const on = await invoke<boolean>('set_launch_at_login', { enabled })
    setSettings((s) => (s ? { ...s, launchAtLogin: on } : s))
  }

  return { settings, revision, save, setLaunchAtLogin }
}

/** Turn a key press into a hotkey such as `Ctrl+Shift+K`, or null for a lone modifier. */
export function hotkeyFrom(e: KeyboardEvent): string | null {
  if (['Control', 'Alt', 'Shift', 'Meta'].includes(e.key)) return null
  const mods = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super'].filter(Boolean)
  const code = e.code.startsWith('Key') ? e.code.slice(3) : e.code.startsWith('Digit') ? e.code.slice(5) : e.code
  return [...mods, code].join('+')
}
