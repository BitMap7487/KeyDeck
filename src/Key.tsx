import type { ReactNode } from 'react'

export function Key({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-flex h-[18px] min-w-[18px] items-center justify-center rounded border border-white/10 border-b-2 border-b-key-edge bg-key px-1 font-mono text-[10px] leading-none text-muted shadow-[inset_0_1px_0_rgba(255,255,255,0.08)]">
      {children}
    </kbd>
  )
}

export function Hint({ keys, label }: { keys: string[]; label: string }) {
  return (
    <span className="flex items-center gap-1.5">
      {keys.map((k) => (
        <Key key={k}>{k}</Key>
      ))}
      <span>{label}</span>
    </span>
  )
}
