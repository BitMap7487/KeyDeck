'use strict'
// The KeyDeck plugin SDK: `const keydeck = require('keydeck')` or `import keydeck from 'keydeck'`.
// Bundled into the app and rewritten on every start: do not edit.

const { execFile } = require('node:child_process')

// Shared with runner.js through a global, so it works however the plugin imports this file.
const RUN = Symbol.for('keydeck.run')

function run() {
  if (!globalThis[RUN]) globalThis[RUN] = { copy: null }
  return globalThis[RUN]
}

function ok(output) {
  return { success: true, output }
}

function fail(error) {
  return { success: false, error: error instanceof Error ? error.message : String(error) }
}

function log(...values) {
  console.log(...values)
}

function warn(...values) {
  console.error(...values)
}

function readCommand() {
  if (process.platform === 'win32') {
    const script = '[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw'
    return ['powershell', ['-NoProfile', '-NonInteractive', '-Command', script]]
  }
  if (process.platform === 'darwin') return ['pbpaste', []]
  return ['xclip', ['-selection', 'clipboard', '-o']]
}

const clipboard = {
  // KeyDeck puts the text on the clipboard as soon as the plugin is done.
  write(text) {
    run().copy = String(text)
  },
  read() {
    const state = run()
    if (typeof state.clipboard === 'string') return Promise.resolve(state.clipboard)
    if (process.permission && !process.permission.has('child')) {
      return Promise.reject(new Error('Add "clipboard" to the permissions of this plugin to read the clipboard.'))
    }
    const [file, args] = readCommand()
    return new Promise((resolve, reject) => {
      execFile(file, args, { windowsHide: true, maxBuffer: 16 * 1024 * 1024 }, (err, stdout) => {
        if (err) reject(new Error(`Could not read the clipboard: ${err.message}`))
        else resolve(stdout.replace(/\r?\n$/, ''))
      })
    })
  },
}

const pluginsDir = process.env.KEYDECK_PLUGINS_DIR || ''

module.exports = { ok, fail, log, warn, clipboard, pluginsDir }
