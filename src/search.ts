/** A command returned by the Rust `search` command. */
export type Hit = {
  trigger: string
  title: string
  description: string
}

/** Plugin loading state from the Rust `get_status` command. */
export type Status = {
  pluginCount: number
  problems: string[]
}

export function optionId(listId: string, index: number) {
  return `${listId}-${index}`
}
