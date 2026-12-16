import { appendFileSync, existsSync, mkdirSync, renameSync, statSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { format } from 'node:util'

// What went wrong, in a file, so a problem in the installed app can be looked into later. It
// holds errors only: never put dictated text or keys in an error message.

const MAX_BYTES = 1_000_000

let file: string | null = null

export function logFile(): string | null {
  return file
}

/** Adds one line. The file starts over at 1 MB; the one before it is kept. */
export function writeLog(path: string, message: string, now = new Date()): void {
  try {
    if (existsSync(path) && statSync(path).size > MAX_BYTES) renameSync(path, path.replace(/\.log$/, '.old.log'))
    appendFileSync(path, `${now.toISOString()} ${message}\n`)
  } catch {
    // Not being able to write the log must never get in the way of the app.
  }
}

/** Copies everything reported through `console.error` to `logs/sayso.log` in the data folder. */
export function startLog(dataDir: string, version: string): void {
  file = join(dataDir, 'logs', 'sayso.log')
  try {
    mkdirSync(dirname(file), { recursive: true })
  } catch {
    // writeLog copes without the folder
  }
  const path = file
  const toConsole = console.error.bind(console)
  console.error = (...args: unknown[]): void => {
    toConsole(...args)
    writeLog(path, format(...args))
  }
  writeLog(path, `Sayso ${version} started on ${process.platform}`)
}
