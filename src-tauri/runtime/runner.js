'use strict'
// KeyDeck plugin runner. Bundled into the app and rewritten on every start: do not edit.
//
//   node runner.js list <pluginsDir>      print the metadata of every plugin
//   node runner.js run <file> [args...]   execute one plugin
//
// The result is printed as one line prefixed with SENTINEL, so anything a plugin logs
// can never be mistaken for it.

const fs = require('node:fs')
const path = require('node:path')
const { pathToFileURL } = require('node:url')

const SENTINEL = '@@KEYDECK@@'
const EXTENSIONS = new Set(['.js', '.cjs', '.mjs'])
const INDEX_FILES = ['index.js', 'index.mjs', 'index.cjs']

function emit(payload) {
  process.stdout.write('\n' + SENTINEL + JSON.stringify(payload) + '\n')
}

function describeError(err) {
  return err && err.message ? `${err.name || 'Error'}: ${err.message}` : String(err)
}

// Works for CommonJS (module.exports = {...}) and ES modules (export default / named exports).
async function load(file) {
  const mod = await import(pathToFileURL(path.resolve(file)).href)
  return mod.default && typeof mod.default === 'object' ? mod.default : mod
}

function validate(def) {
  if (!def || typeof def.trigger !== 'string' || !def.trigger.trim()) {
    return 'missing a string "trigger"'
  }
  if (typeof def.execute !== 'function') return 'missing an "execute" function'
  return null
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
      })
    } catch (err) {
      errors.push({ file, error: describeError(err) })
    }
  }
  emit({ plugins, errors })
}

async function run(file, args) {
  try {
    const def = await load(file)
    const problem = validate(def)
    if (problem) throw new Error(problem)
    const returned = await def.execute(args)
    const result =
      returned && typeof returned === 'object' ? returned : { success: true, output: returned }
    const success = result.success !== false
    emit({
      success,
      output: result.output === undefined ? null : result.output,
      error: result.error === undefined || result.error === null ? null : String(result.error),
    })
    process.exitCode = success ? 0 : 1
  } catch (err) {
    emit({ success: false, output: null, error: (err && err.stack) || String(err) })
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
