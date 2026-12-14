import { useEffect, useRef } from 'react'
import { Key } from './Key'
import { optionId, type Hit } from './search'

type Props = {
  id: string
  hits: Hit[]
  selected: number
  onSelect: (index: number) => void
  onRun: (hit: Hit) => void
}

export function ResultList({ id, hits, selected, onSelect, onRun }: Props) {
  const listRef = useRef<HTMLUListElement>(null)

  // Keep the keyboard selection visible when the list scrolls.
  useEffect(() => {
    listRef.current?.children[selected]?.scrollIntoView({ block: 'nearest' })
  }, [selected, hits])

  return (
    <ul
      ref={listRef}
      id={id}
      role="listbox"
      className="scroll-thin mt-2 max-h-[260px] overflow-y-auto"
    >
      {hits.map((hit, i) => {
        const isSelected = i === selected
        return (
          <li
            key={hit.id}
            id={optionId(id, i)}
            role="option"
            aria-selected={isSelected}
            // mousemove (not mouseenter) so keyboard scrolling under a still cursor doesn't steal selection.
            onMouseMove={() => !isSelected && onSelect(i)}
            onClick={() => onRun(hit)}
            className={`flex cursor-default items-center gap-3 rounded-lg px-3 py-2 ${
              isSelected ? 'bg-accent/15 shadow-[inset_2px_0_0_var(--color-accent)]' : ''
            }`}
          >
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm leading-5 text-ink">{hit.title}</div>
              {hit.description && (
                <div className="truncate text-xs leading-4 text-muted">{hit.description}</div>
              )}
            </div>
            {isSelected ? (
              <Key>↵</Key>
            ) : (
              <span className="shrink-0 font-mono text-[11px] text-muted/70">
                {[hit.label, ...hit.params].filter(Boolean).join(' ') || hit.kind}
              </span>
            )}
          </li>
        )
      })}
    </ul>
  )
}
