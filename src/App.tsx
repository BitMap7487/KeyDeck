import { useEffect, useId, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { LogicalSize } from '@tauri-apps/api/dpi'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { Hint } from './Key'
import { ResultList } from './ResultList'
import { FILE_SEARCH_ID, optionId, type Action, type Approval, type Hit, type Status } from './search'

/** Window width. Keep in sync with tauri.conf.json and WIDTH in lib.rs. */
const WINDOW_WIDTH = 560
/** How long Enter is ignored after the permission question appears. */
const APPROVAL_DELAY_MS = 800
/** Transparent breathing room around the card (p-4 on each side). */
const WINDOW_CHROME = 32

export default function App() {
  const inputRef = useRef<HTMLInputElement>(null)
  const cardRef = useRef<HTMLDivElement>(null)
  const listId = useId()

  const [query, setQuery] = useState('')
  const [result, setResult] = useState<{ query: string; hits: Hit[] }>({ query: '', hits: [] })
  const [selected, setSelected] = useState(0)
  const [status, setStatus] = useState<Status>({
    pluginCount: 0,
    problems: [],
    nodeMissing: false,
    firstRun: false,
  })
  const [checking, setChecking] = useState(false)
  // Command history: `Up` in the empty input recalls the last command, then `Up`/`Down` walk
  // through older and newer ones. Typing leaves history.
  const [history, setHistory] = useState<{ queries: string[]; index: number } | null>(null)
  // Bumped when the plugins folder changed, to re-run the current search.
  const [pluginsVersion, setPluginsVersion] = useState(0)
  // The action menu that `Tab` opens for the selected result.
  const [menu, setMenu] = useState<{ hit: Hit; actions: Action[]; selected: number } | null>(null)
  // A plugin that asks for permissions before its first run, and how to run it once allowed.
  const [approval, setApproval] = useState<{ request: Approval; retry: () => void; shownAt: number } | null>(null)

  // A lone ">" (command mode marker) is not a search.
  const active = query.replace(/^\s*>/, '').trim().length > 0
  // With an empty input Rust returns your most used results.
  const hits = result.hits
  const showEmpty = active && result.query === query && hits.length === 0
  const hasList = hits.length > 0
  // The arguments still to type for the selected command, shown after the text.
  const current = active && result.query === query ? hits[selected] : undefined
  const pending = current ? current.params.slice(current.given) : []
  // The menu is shown with the same rows as the results.
  const menuRows: Hit[] = menu
    ? menu.actions.map((a) => ({ ...menu.hit, id: a.id, title: a.title, description: '', label: '', params: [] }))
    : []

  // Fuzzy search runs in Rust. Stale responses are dropped; the previous list stays visible
  // until the new one arrives, so the list doesn't flicker while typing.
  useEffect(() => {
    let stale = false
    invoke<Hit[]>('search', { query })
      .then((found) => {
        if (stale) return
        setResult({ query, hits: found })
        setSelected(0)
      })
      .catch(console.error)
    return () => {
      stale = true
    }
  }, [query, pluginsVersion])

  // Window focus, pop-in animation, and reset-on-hide.
  useEffect(() => {
    const win = getCurrentWindow()

    const onShown = () => {
      inputRef.current?.focus()
      // Replay the pop-in animation each time the window appears.
      const card = cardRef.current
      if (card) {
        card.classList.remove('animate-pop')
        void card.offsetWidth
        card.classList.add('animate-pop')
      }
    }

    const onHidden = () => {
      setMenu(null)
      setApproval(null)
      setHistory(null)
      setQuery('')
      setResult({ query: '', hits: [] })
      setSelected(0)
    }

    const loadStatus = () => {
      invoke<Status>('get_status').then(setStatus).catch(console.error)
    }

    const onPluginsChanged = () => {
      loadStatus()
      setPluginsVersion((v) => v + 1)
    }

    onShown()
    loadStatus()

    // Rust emits these right after show()+set_focus(), hide(), and a plugins folder reload.
    // The status also changes without a reload (the first-run tip goes away after a run).
    const unlistenShown = win.listen('keydeck://shown', () => {
      onShown()
      loadStatus()
      // Re-run the search: with an empty input it lists the top picks, which change with use.
      setPluginsVersion((v) => v + 1)
    })
    const unlistenHidden = win.listen('keydeck://hidden', onHidden)
    const unlistenPlugins = win.listen('keydeck://plugins-changed', onPluginsChanged)
    // Fallback: any time the window regains focus.
    const unlistenFocus = win.onFocusChanged(({ payload: focused }) => {
      if (focused) inputRef.current?.focus()
    })

    return () => {
      unlistenShown.then((fn) => fn())
      unlistenHidden.then((fn) => fn())
      unlistenPlugins.then((fn) => fn())
      unlistenFocus.then((fn) => fn())
    }
  }, [])

  // The window is transparent and exactly as tall as the card, so it grows downward with the list.
  useEffect(() => {
    const card = cardRef.current
    if (!card) return
    const win = getCurrentWindow()
    const sync = () => {
      const height = Math.ceil(card.offsetHeight) + WINDOW_CHROME
      void win.setSize(new LogicalSize(WINDOW_WIDTH, height))
    }
    const observer = new ResizeObserver(sync)
    observer.observe(card)
    sync()
    // Rust shrinks the window to the compact size on hide, and content that stays (the Node.js
    // panel, plugin problems) would not resize again, so fit the window every time it is shown.
    const unlistenShown = win.listen('keydeck://shown', sync)
    return () => {
      observer.disconnect()
      unlistenShown.then((fn) => fn())
    }
  }, [])

  // After installing Node.js: look for it again and reload the plugins, without a restart.
  const recheck = () => {
    setChecking(true)
    invoke<Status>('recheck_plugins')
      .then(setStatus)
      .catch(console.error)
      .finally(() => {
        setChecking(false)
        inputRef.current?.focus()
      })
  }

  // Rust hides the window immediately, then runs the plugin in the background. The full query
  // goes along so the plugin receives the arguments typed after its trigger. A plugin that is not
  // approved yet does not run: Rust keeps the window open and says what it asks for.
  const ask = (call: () => Promise<Approval | null>) => {
    call()
      .then((request) => {
        if (request) setApproval({ request, retry: () => ask(call), shownAt: Date.now() })
      })
      .catch(console.error)
  }

  const run = (hit: Hit | undefined) => {
    if (hit?.id === FILE_SEARCH_ID) {
      setMenu(null)
      setHistory(null)
      setQuery(`f ${query.replace(/^\s*>/, '').trim()}`)
      inputRef.current?.focus()
    } else if (hit) {
      ask(() => invoke<Approval | null>('run_command', { id: hit.id, query }))
    }
  }

  // Remember the approval, then run what asked for it again.
  const allow = () => {
    if (!approval) return
    const { request, retry } = approval
    setApproval(null)
    invoke('approve_plugin', { id: request.id }).then(retry).catch(console.error)
  }

  const openMenu = (hit: Hit | undefined) => {
    if (!hit) return
    invoke<Action[]>('get_actions', { id: hit.id })
      .then((actions) => setMenu({ hit, actions, selected: 0 }))
      .catch(console.error)
  }

  const runAction = (hit: Hit, action: Action | undefined) => {
    if (!action) return
    if (action.id === 'run') run(hit)
    else ask(() => invoke<Approval | null>('run_action', { id: hit.id, action: action.id, query }))
  }

  const walkHistory = (queries: string[], index: number) => {
    setHistory({ queries, index })
    setQuery(queries[index])
  }

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.nativeEvent.isComposing) return
    if (approval) {
      if (e.key === 'Enter') {
        e.preventDefault()
        // The Enter that ran the plugin, held or pressed twice, must not also allow it.
        if (e.repeat || Date.now() - approval.shownAt < APPROVAL_DELAY_MS) return
        allow()
      } else if (e.key === 'Escape') {
        e.preventDefault()
        setApproval(null)
      }
      return
    }
    if (menu) {
      const count = menu.actions.length
      switch (e.key) {
        case 'Escape':
        case 'Tab':
          e.preventDefault()
          setMenu(null)
          break
        case 'ArrowDown':
          e.preventDefault()
          setMenu({ ...menu, selected: (menu.selected + 1) % count })
          break
        case 'ArrowUp':
          e.preventDefault()
          setMenu({ ...menu, selected: (menu.selected - 1 + count) % count })
          break
        case 'Enter':
          e.preventDefault()
          runAction(menu.hit, menu.actions[menu.selected])
          break
      }
      return
    }
    if (e.key === 'Tab' || (e.key === 'k' && e.ctrlKey)) {
      e.preventDefault()
      openMenu(hits[selected])
      return
    }
    switch (e.key) {
      case 'Escape':
        e.preventDefault()
        void invoke('hide')
        break
      case 'ArrowDown':
        e.preventDefault()
        if (history) {
          if (history.index === 0) {
            setHistory(null)
            setQuery('')
          } else {
            walkHistory(history.queries, history.index - 1)
          }
        } else if (hasList) {
          setSelected((s) => (s + 1) % hits.length)
        }
        break
      case 'ArrowUp':
        e.preventDefault()
        if (history) {
          if (history.index < history.queries.length - 1) {
            walkHistory(history.queries, history.index + 1)
          }
        } else if (!active && selected === 0) {
          invoke<string[]>('get_history')
            .then((queries) => queries.length > 0 && walkHistory(queries, 0))
            .catch(console.error)
        } else if (hasList) {
          setSelected((s) => (s - 1 + hits.length) % hits.length)
        }
        break
      case 'Enter':
        e.preventDefault()
        run(hits[selected])
        break
    }
  }

  return (
    <div className="flex h-full w-full items-start justify-center p-4">
      {/* Case */}
      <div
        ref={cardRef}
        className="animate-pop w-full rounded-2xl border border-case-edge bg-linear-to-b from-case-hi to-case-lo p-2 shadow-[0_0_0_1px_rgba(0,0,0,0.75),inset_0_1px_0_rgba(255,255,255,0.1),0_8px_20px_-6px_rgba(0,0,0,0.6)]"
      >
        {/* Well */}
        <div className="relative flex items-center gap-2.5 rounded-xl border border-black/60 bg-well py-1.5 pr-3 pl-1.5 shadow-[inset_0_2px_6px_rgba(0,0,0,0.65),0_1px_0_rgba(255,255,255,0.07)] transition-colors duration-200 focus-within:border-accent">
          <span
            aria-hidden="true"
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md border-b-[3px] border-accent-edge bg-accent font-mono text-base font-bold text-accent-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.35)]"
          >
            &gt;
          </span>
          <input
            ref={inputRef}
            autoFocus
            type="text"
            role="combobox"
            aria-expanded={hasList || menu !== null}
            aria-controls={listId}
            aria-activedescendant={
              menu ? optionId(listId, menu.selected) : hasList ? optionId(listId, selected) : undefined
            }
            aria-label="Search commands"
            spellCheck={false}
            autoComplete="off"
            placeholder="Type a command or search"
            value={query}
            onChange={(e) => {
              setMenu(null)
              setApproval(null)
              setHistory(null)
              setQuery(e.target.value)
            }}
            onKeyDown={onKeyDown}
            className="h-8 w-full bg-transparent font-mono text-base text-ink caret-accent outline-none placeholder:text-muted/60"
          />
          {pending.length > 0 && (
            <div
              aria-hidden="true"
              className="pointer-events-none absolute inset-y-0 right-3 left-12 flex items-center overflow-hidden font-mono text-base whitespace-pre"
            >
              <span className="invisible">{query}</span>
              <span className="text-muted/60">
                {(query.endsWith(' ') ? '' : ' ') + pending.join(' ')}
              </span>
            </div>
          )}
        </div>

        {/* A plugin asks for permissions before its first run */}
        {approval && (
          <div
            role="alertdialog"
            aria-label={`${approval.request.title} asks for permission`}
            className="mt-2 rounded-xl border border-black/60 bg-well px-3 py-2.5 text-xs text-muted shadow-[inset_0_2px_6px_rgba(0,0,0,0.65)]"
          >
            <p className="text-sm font-semibold text-ink">{approval.request.title} asks for permission</p>
            <p className="mt-0.5">
              {approval.request.file} wants to do this when it runs. You are only asked once, and again
              if it asks for more.
            </p>
            <ul className="mt-2 space-y-1.5">
              {approval.request.permissions.map((p) => (
                <li key={p.name} className="flex gap-2">
                  <span className="mt-[5px] h-1.5 w-1.5 shrink-0 rounded-full bg-accent" />
                  <span>
                    <span className="text-ink">{p.label}.</span> {p.detail}
                  </span>
                </li>
              ))}
            </ul>
            <div className="mt-2.5 flex gap-2">
              <button
                type="button"
                onClick={allow}
                className="rounded-md border-b-[3px] border-accent-edge bg-accent px-2.5 py-1 font-semibold text-accent-ink hover:brightness-110 active:translate-y-px active:border-b-2"
              >
                Allow and run
              </button>
              <button
                type="button"
                onClick={() => {
                  setApproval(null)
                  inputRef.current?.focus()
                }}
                className="rounded-md border border-white/10 border-b-[3px] border-b-key-edge bg-key px-2.5 py-1 text-ink hover:brightness-110 active:translate-y-px"
              >
                Not now
              </button>
            </div>
          </div>
        )}

        {/* Action menu (Tab) */}
        {!approval && menu && (
          <>
            <p className="mt-2 truncate px-3 text-[11px] font-semibold tracking-[0.14em] text-muted uppercase">
              Actions · {menu.hit.title}
            </p>
            <ResultList
              id={listId}
              hits={menuRows}
              selected={menu.selected}
              onSelect={(i) => setMenu({ ...menu, selected: i })}
              onRun={(row) => runAction(menu.hit, menu.actions.find((a) => a.id === row.id))}
            />
          </>
        )}

        {/* Results */}
        {!approval && !menu && hasList && !active && result.query === query && (
          <p className="mt-2 px-3 text-[11px] font-semibold tracking-[0.14em] text-muted uppercase">
            Frequently used
          </p>
        )}
        {!approval && !menu && hasList && (
          <ResultList
            id={listId}
            hits={hits}
            selected={selected}
            onSelect={setSelected}
            onRun={run}
          />
        )}
        {showEmpty && (
          <p className="mt-2 px-3 py-2.5 text-xs text-muted">
            No commands match “{query.replace(/^\s*>/, '').trim()}”. Try fewer letters.
          </p>
        )}

        {/* Node.js missing: plugins cannot load until it is installed */}
        {!active && status.nodeMissing && (
          <div
            role="alert"
            className="mt-2 rounded-xl border border-black/60 bg-well px-3 py-2.5 text-xs text-muted shadow-[inset_0_2px_6px_rgba(0,0,0,0.65)]"
          >
            <p className="text-sm font-semibold text-ink">Node.js is required for plugins</p>
            <p className="mt-1">
              KeyDeck runs plugins with Node.js, and it was not found on this PC. Install the LTS
              version, then press “Check again”. No restart needed.
            </p>
            <div className="mt-2 flex gap-2">
              <button
                type="button"
                onClick={() => void invoke('open_node_download')}
                className="rounded-md border-b-[3px] border-accent-edge bg-accent px-2.5 py-1 font-semibold text-accent-ink hover:brightness-110 active:translate-y-px active:border-b-2"
              >
                Get Node.js
              </button>
              <button
                type="button"
                onClick={recheck}
                disabled={checking}
                className="rounded-md border border-white/10 border-b-[3px] border-b-key-edge bg-key px-2.5 py-1 text-ink hover:brightness-110 active:translate-y-px disabled:opacity-60"
              >
                {checking ? 'Checking…' : 'Check again'}
              </button>
            </div>
          </div>
        )}

        {/* First run: say what to try */}
        {!active && status.firstRun && !status.nodeMissing && status.pluginCount > 0 && (
          <p className="mt-2 px-3 py-2 text-xs text-muted">
            Welcome to KeyDeck. Try typing <span className="font-mono text-ink">echo hello</span>{' '}
            and press <span className="font-mono text-ink">Enter</span>. Your plugins live in
            the folder you can open from the tray icon.
          </p>
        )}

        {/* Plugin problems (broken plugin, empty folder) */}
        {!active && status.problems.length > 0 && (
          <ul className="mt-2 space-y-1 px-3 py-1 text-xs text-muted" aria-label="Plugin problems">
            {status.problems.map((problem) => (
              <li key={problem} className="flex gap-2">
                <span className="mt-[5px] h-1.5 w-1.5 shrink-0 rounded-full bg-accent" />
                <span className="break-words">{problem}</span>
              </li>
            ))}
          </ul>
        )}

        {/* Hints */}
        <div className="flex items-center justify-between px-1.5 pt-2 pb-0.5 text-[11px] text-muted">
          <span className="flex items-center gap-1.5 font-semibold tracking-[0.14em] text-ink/70 uppercase">
            <span className="h-1.5 w-1.5 rounded-full bg-accent" />
            KeyDeck
          </span>
          <span className="flex items-center gap-4">
            {!approval && <Hint keys={['↑', '↓']} label="navigate" />}
            {approval ? (
              <>
                <Hint keys={['↵']} label="allow" />
                <Hint keys={['Esc']} label="not now" />
              </>
            ) : (
              <>
                <Hint keys={['↵']} label="run" />
                <Hint keys={['Tab']} label={menu ? 'back' : 'actions'} />
                <Hint keys={['Esc']} label="close" />
              </>
            )}
          </span>
        </div>
      </div>
    </div>
  )
}
