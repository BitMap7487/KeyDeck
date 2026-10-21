/** A result returned by the Rust `search` command. */
export type Hit = {
  /** Stable identity, e.g. `plugin:echo` or `app:visual studio code`. */
  id: string
  kind: 'plugin' | 'app' | 'exe' | 'builtin' | 'history' | 'alias'
  title: string
  description: string
  /** A plugin's trigger; empty for apps and programs. */
  label: string
}

/** Plugin loading state from the Rust `get_status` command. */
export type Status = {
  pluginCount: number
  problems: string[]
  /** Node.js is not installed (or not on PATH), so no plugin can load. */
  nodeMissing: boolean
  /** The plugins folder was just created and nothing has been run yet. */
  firstRun: boolean
}

export function optionId(listId: string, index: number) {
  return `${listId}-${index}`
}
