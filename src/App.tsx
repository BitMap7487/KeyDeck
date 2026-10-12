import { useEffect, useRef, type ReactNode } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'

function Key({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-flex h-[18px] min-w-[18px] items-center justify-center rounded border border-white/10 border-b-2 border-b-key-edge bg-key px-1 font-mono text-[10px] leading-none text-muted shadow-[inset_0_1px_0_rgba(255,255,255,0.08)]">
      {children}
    </kbd>
  )
}

function Hint({ keys, label }: { keys: string[]; label: string }) {
  return (
    <span className="flex items-center gap-1.5">
      {keys.map((k) => (
        <Key key={k}>{k}</Key>
      ))}
      <span>{label}</span>
    </span>
  )
}

export default function App() {
  const inputRef = useRef<HTMLInputElement>(null)
  const cardRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const win = getCurrentWindow()

    const onShown = () => {
      const input = inputRef.current
      if (input) {
        input.focus()
        input.select()
      }
      // Replay the pop-in animation each time the window appears.
      const card = cardRef.current
      if (card) {
        card.classList.remove('animate-pop')
        void card.offsetWidth
        card.classList.add('animate-pop')
      }
    }

    onShown()

    // Rust emits this right after show() + set_focus().
    const unlistenShown = win.listen('keydeck://shown', onShown)
    // Fallback: any time the window regains focus.
    const unlistenFocus = win.onFocusChanged(({ payload: focused }) => {
      if (focused) inputRef.current?.focus()
    })

    return () => {
      unlistenShown.then((fn) => fn())
      unlistenFocus.then((fn) => fn())
    }
  }, [])

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Escape') {
      e.preventDefault()
      void getCurrentWindow().hide()
    }
  }

  return (
    <div className="flex h-full w-full items-center justify-center p-4">
      {/* Case */}
      <div
        ref={cardRef}
        className="animate-pop w-full rounded-2xl border border-case-edge bg-linear-to-b from-case-hi to-case-lo p-2 shadow-[0_0_0_1px_rgba(0,0,0,0.75),inset_0_1px_0_rgba(255,255,255,0.1),0_8px_20px_-6px_rgba(0,0,0,0.6)]"
      >
        {/* Well */}
        <div className="flex items-center gap-2.5 rounded-xl border border-black/60 bg-well py-1.5 pr-3 pl-1.5 shadow-[inset_0_2px_6px_rgba(0,0,0,0.65),0_1px_0_rgba(255,255,255,0.07)] transition-colors duration-200 focus-within:border-accent">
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
            spellCheck={false}
            autoComplete="off"
            placeholder="Type a command or search"
            onKeyDown={onKeyDown}
            className="h-8 w-full bg-transparent font-mono text-base text-ink caret-accent outline-none placeholder:text-muted/60"
          />
        </div>

        {/* Hints */}
        <div className="flex items-center justify-between px-1.5 pt-2 pb-0.5 text-[11px] text-muted">
          <span className="flex items-center gap-1.5 font-semibold tracking-[0.14em] text-ink/70 uppercase">
            <span className="h-1.5 w-1.5 rounded-full bg-accent" />
            KeyDeck
          </span>
          <span className="flex items-center gap-4">
            <Hint keys={['↑', '↓']} label="navigate" />
            <Hint keys={['↵']} label="run" />
            <Hint keys={['Esc']} label="close" />
          </span>
        </div>
      </div>
    </div>
  )
}
