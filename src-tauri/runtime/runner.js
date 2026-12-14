'use strict'
// KeyDeck plugin runner. Bundled into the app and rewritten on every start: do not edit.
//
//   node runner.js list <pluginsDir>      print the metadata of every plugin
//   node runner.js run <file> [args...]   execute one plugin
//
// The result is printed as one line prefixed with SENTINEL, so anything a plugin logs
// can never be mistaken for it. The SDK (keydeck.js) shares the run state through RUN.

const fs = require('node:fs')
const path = require('node:path')
const { pathToFileURL } = require('node:url')

const SENTINEL = '@@KEYDECK@@'
const EXTENSIONS = new Set(['.js', '.cjs', '.mjs'])
const INDEX_FILES = ['index.js', 'index.mjs', 'index.cjs']
const RUN = Symbol.for('keydeck.run')
const TYPES = new Set(['string', 'number'])
const PERMISSIONS = new Set(['shell', 'files', 'network', 'clipboard'])

function emit(payload) {
  process.stdout.write('\n' + SENTINEL + JSON.stringify(payload) + '\n')
}

// Which permission a plugin lacked, from the `permission` of Node's ERR_ACCESS_DENIED: the
// permission, the verb, and what it was done to when Node does not name it.
const NEEDS = {
  ChildProcess: ['shell', 'start', 'a program'],
  WorkerThreads: ['shell', 'start', 'a worker thread'],
  Addon: ['shell', 'load', 'a native addon'],
  WASI: ['shell', 'run', 'WASI code'],
  FileSystemRead: ['files', 'read', 'a file'],
  FileSystemWrite: ['files', 'write', 'a file'],
  Net: ['network', 'connect to', 'the network'],
}

function denied(err, loading) {
  const [needs, verb, thing] = NEEDS[err.permission] || [null, 'do', 'something']
  // Windows paths come as \\?\C:\..., which reads badly.
  const resource = String(err.resource || '').replace(/^\\\\\?\\/, '')
  const what = `${verb} ${resource || thing}`
  if (loading) return `Tried to ${what} while KeyDeck was loading the plugin list. Do that inside execute instead.`
  if (!needs) return `Not allowed: tried to ${what}. ${err.message}`
  return `Not allowed: tried to ${what}. Add "${needs}" to the permissions of this plugin.`
}

function describeError(err, loading = false) {
  if (err && err.code === 'ERR_ACCESS_DENIED') return denied(err, loading)
  return err && err.message ? `${err.name || 'Error'}: ${err.message}` : String(err)
}

// Works for CommonJS (module.exports = {...}) and ES modules (export default / named exports).
async function load(file) {
  const mod = await import(pathToFileURL(path.resolve(file)).href)
  return mod.default && typeof mod.default === 'object' ? mod.default : mod
}

// `args: ['text', { name: 'count', type: 'number', optional: true }, { name: 'words', rest: true }]`
function params(def) {
  if (def.args === undefined) return []
  if (!Array.isArray(def.args)) throw new Error('"args" must be a list')
  return def.args.map((arg, i) => {
    const spec = typeof arg === 'string' ? { name: arg } : arg
    if (!spec || typeof spec.name !== 'string' || !spec.name.trim()) {
      throw new Error(`argument ${i + 1} needs a "name"`)
    }
    const type = spec.type === undefined ? 'string' : spec.type
    if (!TYPES.has(type)) throw new Error(`argument "${spec.name}" has unknown type "${type}"`)
    if (spec.rest && i !== def.args.length - 1) {
      throw new Error(`only the last argument can be "rest", not "${spec.name}"`)
    }
    return { name: spec.name.trim(), type, optional: Boolean(spec.optional), rest: Boolean(spec.rest) }
  })
}

function usage(param) {
  const name = param.rest ? `${param.name}...` : param.name
  return param.optional ? `[${name}]` : `<${name}>`
}

// `permissions: ['shell', 'network']`. No list at all means the plugin predates permissions and
// asks for full access (null).
function permissions(def) {
  if (def.permissions === undefined || def.permissions === null) return null
  if (!Array.isArray(def.permissions)) throw new Error('"permissions" must be a list')
  for (const name of def.permissions) {
    if (!PERMISSIONS.has(name)) {
      throw new Error(`unknown permission "${name}" (use ${[...PERMISSIONS].join(', ')})`)
    }
  }
  return [...new Set(def.permissions)]
}

function validate(def) {
  if (!def || typeof def.trigger !== 'string' || !def.trigger.trim()) {
    return 'missing a string "trigger"'
  }
  if (typeof def.execute !== 'function') return 'missing an "execute" function'
  try {
    params(def)
    permissions(def)
  } catch (err) {
    return err.message
  }
  return null
}

// The typed arguments by name, with numbers converted. Throws a usage message if they do not fit.
function named(def, args) {
  const list = params(def)
  const input = {}
  const usageLine = () => `Usage: ${[def.trigger.trim(), ...list.map(usage)].join(' ')}`
  const convert = (param, value) => {
    if (param.type !== 'number') return value
    const number = Number(value)
    if (value.trim() === '' || !Number.isFinite(number)) {
      throw new Error(`"${value}" is not a number (${param.name}). ${usageLine()}`)
    }
    return number
  }
  list.forEach((param, i) => {
    const values = param.rest ? args.slice(i) : args.slice(i, i + 1)
    if (values.length === 0 && !param.optional) throw new Error(`Missing ${usage(param)}. ${usageLine()}`)
    const converted = values.map((value) => convert(param, value))
    input[param.name] = param.rest ? converted : converted[0]
  })
  return input
}

// A plugin is a .js/.cjs/.mjs file, or a folder containing an index file.
function candidates(dir) {
  const found = []
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name.startsWith('.') || entry.name.startsWith('_') || entry.name === 'node_modules') {
      continue
    }
    const full = path.join(dir, entry.name)
    if (entry.isFile() && EXTENSIONS.has(path.extname(entry.name))) {
      found.push(full)
    } else if (entry.isDirectory()) {
      const index = INDEX_FILES.map((name) => path.join(full, name)).find((p) => fs.existsSync(p))
      if (index) found.push(index)
    }
  }
  return found.sort()
}

async function list(dir) {
  const plugins = []
  const errors = []
  let files = []
  try {
    files = candidates(dir)
  } catch (err) {
    errors.push({ file: dir, error: describeError(err) })
  }
  for (const file of files) {
    try {
      const def = await load(file)
      const problem = validate(def)
      if (problem) {
        errors.push({ file, error: problem })
        continue
      }
      plugins.push({
        file,
        trigger: def.trigger.trim(),
        title: String(def.title || def.trigger),
        description: String(def.description || ''),
        usage: params(def).map(usage),
        permissions: permissions(def),
      })
    } catch (err) {
      errors.push({ file, error: describeError(err, true) })
    }
  }
  emit({ plugins, errors })
}

async function run(file, args) {
  try {
    const def = await load(file)
    const problem = validate(def)
    if (problem) throw new Error(problem)
    let input
    try {
      input = named(def, args)
    } catch (err) {
      emit({ success: false, output: null, error: err.message, copy: null })
      process.exitCode = 1
      return
    }
    const state = (globalThis[RUN] = globalThis[RUN] || { copy: null })
    // KeyDeck hands over the clipboard on stdin to plugins that asked for it.
    if (process.env.KEYDECK_CLIPBOARD === '1') state.clipboard = fs.readFileSync(0, 'utf8')
    const returned = await def.execute(args, input)
    const result =
      returned && typeof returned === 'object' ? returned : { success: true, output: returned }
    const success = result.success !== false
    const copy = result.copy !== undefined && result.copy !== null ? result.copy : state.copy
    emit({
      success,
      output: result.output === undefined ? null : result.output,
      error: result.error === undefined || result.error === null ? null : String(result.error),
      copy: success && copy !== null && copy !== undefined ? String(copy) : null,
    })
    process.exitCode = success ? 0 : 1
  } catch (err) {
    const error = err && err.code === 'ERR_ACCESS_DENIED' ? describeError(err) : (err && err.stack) || String(err)
    emit({ success: false, output: null, error, copy: null })
    process.exitCode = 1
  }
}

const [mode, ...rest] = process.argv.slice(2)
if (mode === 'list') {
  list(rest[0])
} else if (mode === 'run') {
  run(rest[0], rest.slice(1))
} else {
  console.error(`unknown mode: ${mode}`)
  process.exitCode = 2
}
