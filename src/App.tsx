import { useEffect, useRef } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'

export default function App() {
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    const win = getCurrentWindow()

    const focusInput = () => {
      const input = inputRef.current
      if (!input) return
      input.focus()
      input.select()
    }

    focusInput()

    // Rust emits this right after show() + set_focus().
    const unlistenShown = win.listen('keydeck://shown', focusInput)
    // Fallback: any time the window regains focus.
    const unlistenFocus = win.onFocusChanged(({ payload: focused }) => {
      if (focused) focusInput()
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
    <div className="flex h-full w-full items-center justify-center p-6">
      <div className="w-full rounded-2xl bg-white/90 shadow-2xl ring-1 ring-black/5 backdrop-blur-xl">
        <input
          ref={inputRef}
          autoFocus
          type="text"
          spellCheck={false}
          autoComplete="off"
          placeholder="Search KeyDeck…"
          onKeyDown={onKeyDown}
          className="w-full rounded-2xl bg-transparent px-6 py-5 text-2xl text-neutral-900 placeholder-neutral-400 outline-none"
        />
      </div>
    </div>
  )
}
