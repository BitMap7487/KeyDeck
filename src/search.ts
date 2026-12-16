/** A result returned by the Rust `search` command. */
export type Hit = {
  /** Stable identity, e.g. `plugin:echo` or `app:visual studio code`. */
  id: string
  kind: 'plugin' | 'app' | 'exe' | 'builtin' | 'history' | 'alias' | 'answer' | 'link' | 'file'
  title: string
  description: string
  /** A plugin's trigger; empty for apps and programs. */
  label: string
  /** Declared arguments, e.g. `<text>` and `[count]`. */
  params: string[]
  /** How many arguments are already typed. */
  given: number
}

/** Something else to do with a result, from the Rust `get_actions` command. */
export type Action = {
  id: string
  title: string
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

/** The "Search files for …" row; running it types `f <query>` instead. Keep in sync with files.rs. */
export const FILE_SEARCH_ID = 'files:search'

export function optionId(listId: string, index: number) {
  return `${listId}-${index}`
}

/** One permission a plugin asks for, worded for people. */
export type PermissionLine = {
  name: string
  label: string
  detail: string
}

/** A plugin that must be approved before it runs, from `run_command` or `run_action`. */
export type Approval = {
  /** The plugin's result id, to approve it with. */
  id: string
  title: string
  file: string
  permissions: PermissionLine[]
}
