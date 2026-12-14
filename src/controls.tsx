import type { ReactNode } from 'react'

export function Toggle({ label, on, onChange }: { label: string; on: boolean; onChange: (on: boolean) => void }) {
  return (
    <button
      type="button"
      aria-pressed={on}
      aria-label={label}
      onClick={() => onChange(!on)}
      className={`flex h-[26px] w-[46px] shrink-0 rounded-full p-[3px] transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent ${on ? 'justify-end bg-accent' : 'justify-start bg-key'}`}
    >
      <span className="h-5 w-5 rounded-full bg-ink" />
    </button>
  )
}

/** A raised key-like button; `accent` makes it the main action. */
export function KeyButton({
  children,
  onClick,
  accent = false,
  className = '',
}: {
  children: ReactNode
  onClick: () => void
  accent?: boolean
  className?: string
}) {
  const look = accent
    ? 'border-b-[3px] border-accent-edge bg-accent font-semibold text-accent-ink'
    : 'border border-white/10 border-b-[3px] border-b-key-edge bg-key text-ink'
  return (
    <button
      type="button"
      onClick={onClick}
      className={`min-h-9 rounded-md px-3.5 text-[13px] hover:brightness-110 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent active:translate-y-px ${look} ${className}`}
    >
      {children}
    </button>
  )
}

export function Keycaps({ hotkey }: { hotkey: string }) {
  return (
    <span className="flex items-center gap-1.5 font-mono text-[13px] text-muted">
      {hotkey.split('+').map((part, i) => (
        <span key={i} className="flex items-center gap-1.5">
          {i > 0 && '+'}
          <span className="rounded-md border-b-[3px] border-key-edge bg-key px-2.5 py-1 text-ink">{part}</span>
        </span>
      ))}
    </span>
  )
}

/** One setting: its name and help on the left, the control on the right. */
export function Row({ title, help, children }: { title: string; help?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 border-b border-white/[0.06] py-3.5 last:border-b-0">
      <div className="min-w-0">
        <div className="text-sm text-ink">{title}</div>
        {help && <div className="mt-0.5 text-[12.5px] text-muted">{help}</div>}
      </div>
      {children}
    </div>
  )
}
