import { useCallback, useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'

/** One notification, as sent by Rust. The stack holds up to three, oldest first. */
type ToastData = {
  id: number
  kind: 'success' | 'error' | 'warning'
  title: string
  body: string
}

const SUCCESS_MS = 5000
const PROBLEM_MS = 12000

const DOT: Record<ToastData['kind'], string> = {
  success: 'bg-emerald-400',
  warning: 'bg-amber-400',
  error: 'bg-accent',
}

export default function Toast() {
  const stackRef = useRef<HTMLDivElement>(null)
  // Each notification has its own timer. Hovering one pauses only that one.
  const timers = useRef(new Map<number, number>())
  const paused = useRef(new Set<number>())
  const [toasts, setToasts] = useState<ToastData[]>([])
  const [copied, setCopied] = useState<Set<number>>(new Set())

  const clearTimer = useCallback((id: number) => {
    window.clearTimeout(timers.current.get(id))
    timers.current.delete(id)
  }, [])

  const dismiss = useCallback(
    (id: number) => {
      clearTimer(id)
      paused.current.delete(id)
      setToasts((current) => current.filter((t) => t.id !== id))
      void invoke('dismiss_toast', { id })
    },
    [clearTimer],
  )

  const startTimer = useCallback(
    (toast: ToastData) => {
      clearTimer(toast.id)
      const ms = toast.kind === 'success' ? SUCCESS_MS : PROBLEM_MS
      timers.current.set(toast.id, window.setTimeout(() => dismiss(toast.id), ms))
    },
    [clearTimer, dismiss],
  )

  // The stack arrives as events; one sent before this page loaded is fetched on startup.
  useEffect(() => {
    const unlisten = getCurrentWindow().listen<ToastData[]>('keydeck://toasts', (e) =>
      setToasts(e.payload),
    )
    invoke<ToastData[]>('get_toasts').then(setToasts).catch(console.error)
    const running = timers.current
    return () => {
      unlisten.then((fn) => fn())
      running.forEach((timer) => window.clearTimeout(timer))
      running.clear()
    }
  }, [])

  // Start a timer for every new notification, and drop the timers of ones that were pushed out.
  useEffect(() => {
    const ids = new Set(toasts.map((t) => t.id))
    for (const id of [...timers.current.keys()]) {
      if (!ids.has(id)) clearTimer(id)
    }
    for (const toast of toasts) {
      if (!timers.current.has(toast.id) && !paused.current.has(toast.id)) startTimer(toast)
    }
  }, [toasts, startTimer, clearTimer])

  // The window hugs the stack, which grows upward from the bottom-right corner.
  useEffect(() => {
    const stack = stackRef.current
    if (!stack || toasts.length === 0) return
    const sync = () => void invoke('resize_toast', { height: stack.offsetHeight })
    const observer = new ResizeObserver(sync)
    observer.observe(stack)
    sync()
    return () => observer.disconnect()
  }, [toasts.length])

  const copy = (toast: ToastData) => {
    invoke('copy_text', { text: toast.body || toast.title })
      .then(() => setCopied((current) => new Set(current).add(toast.id)))
      .catch(console.error)
  }

  if (toasts.length === 0) return null

  return (
    <div ref={stackRef} className="flex flex-col gap-2 p-2">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          role={toast.kind === 'success' ? 'status' : 'alert'}
          onMouseEnter={() => {
            paused.current.add(toast.id)
            clearTimer(toast.id)
          }}
          onMouseLeave={() => {
            paused.current.delete(toast.id)
            startTimer(toast)
          }}
          className="animate-pop w-full rounded-xl border border-case-edge bg-linear-to-b from-case-hi to-case-lo p-2 shadow-[0_0_0_1px_rgba(0,0,0,0.75),inset_0_1px_0_rgba(255,255,255,0.1),0_8px_20px_-6px_rgba(0,0,0,0.6)]"
        >
          <div className="rounded-lg border border-black/60 bg-well px-3 py-2.5 shadow-[inset_0_2px_6px_rgba(0,0,0,0.65),0_1px_0_rgba(255,255,255,0.07)]">
            <div className="flex items-center gap-2">
              <span className={`h-2 w-2 shrink-0 rounded-full ${DOT[toast.kind]}`} />
              <span className="min-w-0 flex-1 truncate text-sm font-semibold text-ink">
                {toast.title}
              </span>
              <button
                type="button"
                aria-label="Dismiss"
                onClick={() => dismiss(toast.id)}
                className="rounded px-1.5 text-muted hover:bg-white/10 hover:text-ink"
              >
                ✕
              </button>
            </div>
            {toast.body && (
              <p className="mt-1.5 line-clamp-6 font-mono text-xs break-words whitespace-pre-wrap text-muted">
                {toast.body}
              </p>
            )}
          </div>
          {toast.body && (
            <div className="flex justify-end px-1 pt-2 pb-0.5">
              <button
                type="button"
                onClick={() => copy(toast)}
                className="rounded border border-white/10 border-b-2 border-b-key-edge bg-key px-2 py-0.5 text-[11px] text-ink hover:brightness-110 active:translate-y-px"
              >
                {copied.has(toast.id) ? 'Copied' : 'Copy'}
              </button>
            </div>
          )}
        </div>
      ))}
    </div>
  )
}
