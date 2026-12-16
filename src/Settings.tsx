import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { KeyButton, Keycaps, Row, Toggle } from './controls'
import { hotkeyFrom, useSettings, type Config, type PluginRow, type Settings as Loaded } from './useSettings'

const TABS = [
  ['general', 'General'],
  ['plugins', 'Plugins'],
  ['aliases', 'Aliases'],
  ['quicklinks', 'Quicklinks'],
  ['apps', 'Hidden apps'],
] as const

type Pair = [string, string]

const pairsOf = (map: Record<string, string>): Pair[] => Object.entries(map)
const mapOf = (pairs: Pair[]) =>
  Object.fromEntries(pairs.map(([k, v]) => [k.trim(), v.trim()] as Pair).filter(([k, v]) => k && v))

export default function Settings() {
  const { settings, revision, save, setLaunchAtLogin } = useSettings()
  // The tab you picked; until then the one the window was opened on.
  const [tab, setTab] = useState<string | null>(null)

  useEffect(() => {
    const off = listen<string>('keydeck://settings-tab', (e) => setTab(e.payload))
    return () => {
      off.then((f) => f())
    }
  }, [])

  if (!settings) return <div className="h-full bg-case-lo" />
  // A new key on every load starts the editor over with the saved lists.
  return (
    <Editor
      key={revision}
      settings={settings}
      save={save}
      setLaunchAtLogin={setLaunchAtLogin}
      tab={tab ?? settings.tab}
      setTab={setTab}
    />
  )
}

function Editor({
  settings,
  save,
  setLaunchAtLogin,
  tab,
  setTab,
}: {
  settings: Loaded
  save: (config: Config) => Promise<string | null>
  setLaunchAtLogin: (enabled: boolean) => Promise<void>
  tab: string
  setTab: (tab: string) => void
}) {
  const [error, setError] = useState<string | null>(null)
  const [capturing, setCapturing] = useState(false)
  // The lists are edited as rows, so a half-typed row is kept until it is complete.
  const [aliases, setAliases] = useState<Pair[]>(() => pairsOf(settings.config.aliases))
  const [links, setLinks] = useState<Pair[]>(() => pairsOf(settings.config.quicklinks))
  const [hidden, setHidden] = useState<string[]>(settings.config.hide)
  const commit = (next: Config) => save(next).then(setError)

  useEffect(() => {
    if (!capturing) return
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault()
      if (e.key === 'Escape') return setCapturing(false)
      const hotkey = hotkeyFrom(e)
      if (!hotkey) return
      setCapturing(false)
      if (!hotkey.includes('+')) return setError('Hold Ctrl, Alt or Shift with the key.')
      commit({ ...settings.config, hotkey })
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  const config = settings.config

  return (
    <div className="flex h-full bg-linear-to-b from-case-hi to-case-lo font-sans text-ink">
      <nav className="flex w-48 shrink-0 flex-col gap-0.5 p-2.5" aria-label="Settings">
        {TABS.map(([id, name]) => {
          const count =
            id === 'plugins' ? settings.plugins.length : id === 'aliases' ? aliases.length : id === 'quicklinks' ? links.length : id === 'apps' ? hidden.length : null
          return (
            <button
              key={id}
              type="button"
              aria-current={tab === id ? 'page' : undefined}
              onClick={() => setTab(id)}
              className={`flex min-h-11 items-center justify-between rounded-lg px-3 text-left text-sm focus-visible:outline-2 focus-visible:outline-accent ${tab === id ? 'bg-key text-ink shadow-[inset_3px_0_0_var(--color-accent)]' : 'text-ink/80 hover:bg-white/5'}`}
            >
              <span>{name}</span>
              {count !== null && <span className="text-[11px] text-muted">{count}</span>}
            </button>
          )
        })}
      </nav>

      <main className="scroll-thin mr-2.5 mb-2.5 mt-2.5 flex min-w-0 flex-1 flex-col overflow-y-auto rounded-xl border border-black/60 bg-well px-7 py-6 shadow-[inset_0_2px_6px_rgba(0,0,0,0.65)]">
        {settings.problem && (
          <p className="mb-4 rounded-lg border border-accent/50 px-3 py-2 text-[13px] text-ink">
            {settings.problem} Fix config.json before changing settings here.
          </p>
        )}

        {tab === 'general' && (
          <>
            <h1 className="mb-2 text-[22px] font-semibold">General</h1>
            <Row title="Open KeyDeck with" help={capturing ? 'Press the new keys now, or Esc to cancel' : 'The keys that open the launcher from anywhere'}>
              <div className="flex shrink-0 items-center gap-3">
                <Keycaps hotkey={config.hotkey} />
                <KeyButton onClick={() => setCapturing(!capturing)}>{capturing ? 'Cancel' : 'Change'}</KeyButton>
              </div>
            </Row>
            <Row title="Launch at login" help="Start KeyDeck in the tray when you sign in">
              <Toggle label="Launch at login" on={settings.launchAtLogin} onChange={(on) => setLaunchAtLogin(on).catch((e) => setError(String(e)))} />
            </Row>
            <Row title="Programs on PATH" help="Also find command-line programs such as docker and git">
              <Toggle label="Programs on PATH" on={config.pathPrograms} onChange={(on) => commit({ ...config, pathPrograms: on })} />
            </Row>
            <Row title="File search" help="Find files and folders with f and a name, using Everything if it runs, else Windows Search">
              <Toggle label="File search" on={config.fileSearch} onChange={(on) => commit({ ...config, fileSearch: on })} />
            </Row>
            <Row title="Check for updates at startup" help="Tell me when a newer version is out">
              <Toggle label="Check for updates at startup" on={config.checkUpdates} onChange={(on) => commit({ ...config, checkUpdates: on })} />
            </Row>
            <Row title={`Version ${settings.version}`} help="Installs a newer version if there is one">
              <KeyButton accent onClick={() => invoke('check_for_updates')}>
                Check for updates
              </KeyButton>
            </Row>
          </>
        )}

        {tab === 'plugins' && (
          <>
            <h1 className="mb-1 text-[22px] font-semibold">Plugins</h1>
            <p className="mb-2 text-[13px] text-muted">
              A plugin that is switched off stays in the folder but never shows up in the launcher. A plugin can only do what it asks for, and
              asks you before its first run.
            </p>
            {settings.plugins.length === 0 && <p className="py-4 text-sm text-muted">No plugins yet. Put a .js file in the plugins folder.</p>}
            {settings.plugins.map((p) => {
              const off = config.disabledPlugins.includes(p.trigger)
              return (
                <Row key={p.trigger} title={p.title} help={<PluginHelp plugin={p} />}>
                  <Toggle
                    label={p.title}
                    on={!off}
                    onChange={(on) =>
                      commit({
                        ...config,
                        disabledPlugins: on ? config.disabledPlugins.filter((t) => t !== p.trigger) : [...config.disabledPlugins, p.trigger],
                      })
                    }
                  />
                </Row>
              )
            })}
            <div className="mt-4">
              <KeyButton onClick={() => invoke('open_plugins_folder')}>Open plugins folder</KeyButton>
            </div>
          </>
        )}

        {tab === 'aliases' && (
          <Pairs
            title="Aliases"
            help="A short word for a longer command. With dr for docker restart, typing dr web runs docker restart web."
            keyLabel="Alias"
            valueLabel="Command"
            placeholder={['dr', 'docker restart']}
            rows={aliases}
            setRows={setAliases}
            commit={(rows) => commit({ ...config, aliases: mapOf(rows) })}
          />
        )}

        {tab === 'quicklinks' && (
          <Pairs
            title="Quicklinks"
            help="A keyword that opens a website. {query} is replaced by what you type after the keyword."
            keyLabel="Keyword"
            valueLabel="Address"
            placeholder={['g', 'https://www.google.com/search?q={query}']}
            rows={links}
            setRows={setLinks}
            commit={(rows) => commit({ ...config, quicklinks: mapOf(rows) })}
          />
        )}

        {tab === 'apps' && (
          <>
            <h1 className="mb-1 text-[22px] font-semibold">Hidden apps</h1>
            <p className="mb-3 text-[13px] text-muted">Apps and programs that never show up. * matches anything, so git-* hides every program that starts with git-.</p>
            {hidden.map((name, i) => (
              <div key={i} className="mb-2 flex gap-2">
                <label className="sr-only" htmlFor={`hide-${i}`}>
                  Hidden app {i + 1}
                </label>
                <input
                  id={`hide-${i}`}
                  value={name}
                  placeholder="Name of the app"
                  onChange={(e) => setHidden(hidden.map((h, j) => (j === i ? e.target.value : h)))}
                  onBlur={() => commit({ ...config, hide: hidden.map((h) => h.trim()).filter(Boolean) })}
                  className="h-10 min-w-0 flex-1 rounded-md border border-white/10 bg-case-lo px-3 text-base text-ink outline-none focus:border-accent"
                />
                <KeyButton
                  onClick={() => {
                    const next = hidden.filter((_, j) => j !== i)
                    setHidden(next)
                    commit({ ...config, hide: next.map((h) => h.trim()).filter(Boolean) })
                  }}
                >
                  Remove
                </KeyButton>
              </div>
            ))}
            <div className="mt-2">
              <KeyButton onClick={() => setHidden([...hidden, ''])}>Add an app</KeyButton>
            </div>
          </>
        )}

        <div className="mt-auto flex items-center justify-between gap-4 pt-6 text-xs text-muted">
          <span role="status">{error ?? 'Changes are saved right away.'}</span>
          <button type="button" onClick={() => invoke('open_config_file')} className="min-h-9 text-accent hover:underline">
            Open config.json
          </button>
        </div>
      </main>
    </div>
  )
}

function Pairs({
  title,
  help,
  keyLabel,
  valueLabel,
  placeholder,
  rows,
  setRows,
  commit,
}: {
  title: string
  help: string
  keyLabel: string
  valueLabel: string
  placeholder: Pair
  rows: Pair[]
  setRows: (rows: Pair[]) => void
  commit: (rows: Pair[]) => void
}) {
  const input = 'h-10 min-w-0 rounded-md border border-white/10 bg-case-lo px-3 text-base text-ink outline-none focus:border-accent'
  const change = (i: number, side: 0 | 1, value: string) =>
    setRows(rows.map((row, j) => (j === i ? ((side === 0 ? [value, row[1]] : [row[0], value]) as Pair) : row)))
  return (
    <>
      <h1 className="mb-1 text-[22px] font-semibold">{title}</h1>
      <p className="mb-3 text-[13px] text-muted">{help}</p>
      {rows.length > 0 && (
        <div className="mb-1 grid grid-cols-[8rem_minmax(0,1fr)_auto] gap-2 text-[11px] font-semibold tracking-[0.14em] text-muted uppercase">
          <span>{keyLabel}</span>
          <span>{valueLabel}</span>
          <span className="w-[74px]" />
        </div>
      )}
      {rows.map(([key, value], i) => (
        <div key={i} className="mb-2 grid grid-cols-[8rem_minmax(0,1fr)_auto] gap-2">
          <input aria-label={`${keyLabel} ${i + 1}`} value={key} placeholder={placeholder[0]} onChange={(e) => change(i, 0, e.target.value)} onBlur={() => commit(rows)} className={`${input} font-mono`} />
          <input aria-label={`${valueLabel} ${i + 1}`} value={value} placeholder={placeholder[1]} onChange={(e) => change(i, 1, e.target.value)} onBlur={() => commit(rows)} className={input} />
          <KeyButton
            onClick={() => {
              const next = rows.filter((_, j) => j !== i)
              setRows(next)
              commit(next)
            }}
          >
            Remove
          </KeyButton>
        </div>
      ))}
      <div className="mt-2">
        <KeyButton onClick={() => setRows([...rows, ['', '']])}>Add</KeyButton>
      </div>
    </>
  )
}

const ACCESS: Record<PluginRow['access'], string> = {
  approved: 'Allowed',
  starter: 'Comes with KeyDeck',
  none: 'Needs no permissions',
  ask: 'Asks before its next run',
}

/** The trigger and file of a plugin, what it asks for, and whether that is allowed. */
function PluginHelp({ plugin }: { plugin: PluginRow }) {
  return (
    <>
      <div>
        {plugin.trigger} · {plugin.file}
      </div>
      <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-1">
        {plugin.permissions.length > 0 && (
          <span>
            {plugin.permissions.map((p) => p.label).join(', ')}
            {' · '}
          </span>
        )}
        <span className={plugin.access === 'ask' ? 'text-accent' : ''}>{ACCESS[plugin.access]}</span>
        {plugin.access === 'approved' && (
          <button
            type="button"
            onClick={() => void invoke('revoke_plugin', { trigger: plugin.trigger })}
            className="rounded text-ink underline decoration-white/30 underline-offset-2 hover:decoration-accent focus-visible:outline-2 focus-visible:outline-accent"
          >
            Revoke
          </button>
        )}
      </div>
    </>
  )
}
