import { useCallback, useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'

/** What the Rust side sends for each notification. */
type ToastData = {
  kind: 'success' | 'error' | 'warning'
  title: string
  body: string
}

/** Window padding around the card (p-2 on each side). Keep in sync with WIDTH in toast.rs. */
const WINDOW_CHROME = 16
const SUCCESS_MS = 5000
const PROBLEM_MS = 12000

const DOT: Record<ToastData['kind'], string> = {
  success: 'bg-emerald-400',
  warning: 'bg-amber-400',
  error: 'bg-accent',
}

export default function Toast() {
  const cardRef = useRef<HTMLDivElement>(null)
  const timer = useRef<number | undefined>(undefined)
  const [toast, setToast] = useState<ToastData | null>(null)
  const [copied, setCopied] = useState(false)

  const dismiss = useCallback(() => {
    window.clearTimeout(timer.current)
    setToast(null)
    void invoke('dismiss_toast')
  }, [])

  const startTimer = useCallback(
    (data: ToastData) => {
      window.clearTimeout(timer.current)
      timer.current = window.setTimeout(dismiss, data.kind === 'success' ? SUCCESS_MS : PROBLEM_MS)
    },
    [dismiss],
  )

  // New toasts arrive as events; one sent before this page loaded is fetched on startup.
  useEffect(() => {
    const show = (data: ToastData) => {
      setCopied(false)
      setToast(data)
      startTimer(data)
    }
    const unlisten = getCurrentWindow().listen<ToastData>('keydeck://toast', (e) => show(e.payload))
    invoke<ToastData | null>('get_toast')
      .then((pending) => pending && show(pending))
      .catch(console.error)
    return () => {
      unlisten.then((fn) => fn())
      window.clearTimeout(timer.current)
    }
  }, [startTimer])

  // The window hugs the card.
  useEffect(() => {
    const card = cardRef.current
    if (!card || !toast) return
    const sync = () => void invoke('resize_toast', { height: card.offsetHeight + WINDOW_CHROME })
    const observer = new ResizeObserver(sync)
    observer.observe(card)
    sync()
    return () => observer.disconnect()
  }, [toast])

  const copy = () => {
    if (!toast) return
    invoke('copy_text', { text: toast.body || toast.title })
      .then(() => setCopied(true))
      .catch(console.error)
  }

  if (!toast) return null

  return (
    <div className="p-2">
      <div
        ref={cardRef}
        role={toast.kind === 'success' ? 'status' : 'alert'}
        onMouseEnter={() => window.clearTimeout(timer.current)}
        onMouseLeave={() => startTimer(toast)}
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
              onClick={dismiss}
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
              onClick={copy}
              className="rounded border border-white/10 border-b-2 border-b-key-edge bg-key px-2 py-0.5 text-[11px] text-ink hover:brightness-110 active:translate-y-px"
            >
              {copied ? 'Copied' : 'Copy'}
            </button>
          </div>
        )}
      </div>
    </div>
  )
}
