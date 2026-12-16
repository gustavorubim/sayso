import { type ChildProcessWithoutNullStreams, spawn } from 'node:child_process'
import { EventEmitter } from 'node:events'
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { app } from 'electron'

const BINARY = process.platform === 'win32' ? 'sayso-core.exe' : 'sayso-core'

function corePath(): string {
  if (app.isPackaged) return join(process.resourcesPath, 'bin', BINARY)
  const root = app.getAppPath()
  const release = join(root, 'core', 'target', 'release', BINARY)
  const debug = join(root, 'core', 'target', 'debug', BINARY)
  return existsSync(debug) ? debug : release
}

// Longer than the slowest legitimate call (a rewrite request allows 45 s).
const CALL_TIMEOUT_MS = 90_000
// Transcribing up to 15 minutes of audio again takes a while on a slow computer.
const RETRY_TIMEOUT_MS = 20 * 60_000

// An engine that stops within this long of starting counts as a failed start.
const STABLE_AFTER_MS = 60_000
const MAX_QUICK_RESTARTS = 3

interface Pending {
  resolve: (value: unknown) => void
  reject: (reason: Error) => void
}

/**
 * The Rust core, running as a child process. Requests and events are JSON
 * lines over stdio (see core/src/rpc.rs).
 *
 * Emits `event` (name, payload) for every core event, and `started` each time the process starts.
 */
export class Core extends EventEmitter {
  private child: ChildProcessWithoutNullStreams | null = null
  private nextId = 1
  private pending = new Map<number, Pending>()
  private stopping = false
  private restarts = 0
  private startedAt = 0

  start(): void {
    this.startedAt = Date.now()
    const path = corePath()
    if (!existsSync(path)) {
      this.emit('event', 'core-exit', `Core binary not found at ${path}. Run "npm run core:build".`)
      return
    }
    const child = spawn(path, ['--data-dir', app.getPath('userData')], {
      windowsHide: true,
      stdio: ['pipe', 'pipe', 'pipe']
    })
    this.child = child
    // Lets the shell hand over state the core keeps only in memory.
    setImmediate(() => this.emit('started'))

    createInterface({ input: child.stdout }).on('line', (line) => this.onLine(line))
    createInterface({ input: child.stderr }).on('line', (line) => console.error(`[core] ${line}`))

    child.on('error', (err) => console.error('[core] failed to start:', err))
    child.on('exit', (code) => {
      this.child = null
      for (const p of this.pending.values()) p.reject(new Error('The speech engine stopped.'))
      this.pending.clear()
      if (this.stopping) return
      console.error(`[core] stopped with code ${code}`)
      this.emit('event', 'core-exit', `The speech engine stopped unexpectedly (code ${code}).`)
      // Give up only on an engine that keeps dying straight away. One that ran for a while
      // before stopping gets a fresh set of attempts, so a crash a day never adds up to
      // an app that has to be restarted by hand.
      if (Date.now() - this.startedAt > STABLE_AFTER_MS) this.restarts = 0
      if (this.restarts++ < MAX_QUICK_RESTARTS) setTimeout(() => this.start(), 1000)
    })
  }

  /** Kills the engine as a crash would, without telling the rest of the app. For the self-check. */
  crashForTest(): void {
    this.child?.kill('SIGKILL')
  }

  private onLine(line: string): void {
    let msg: { id?: number; result?: unknown; error?: string; event?: string; payload?: unknown }
    try {
      msg = JSON.parse(line)
    } catch {
      // Not the line itself: it could hold what somebody dictated, and this goes to the log file.
      console.error(`[core] unparseable line of ${line.length} characters`)
      return
    }
    if (msg.event) {
      this.emit('event', msg.event, msg.payload)
      return
    }
    if (typeof msg.id !== 'number') return
    const p = this.pending.get(msg.id)
    if (!p) return
    this.pending.delete(msg.id)
    if (msg.error !== undefined) p.reject(new Error(msg.error))
    else p.resolve(msg.result)
  }

  call<T = unknown>(method: string, params?: unknown): Promise<T> {
    const child = this.child
    if (!child) return Promise.reject(new Error('The speech engine is not running.'))
    const id = this.nextId++
    const timeout = method === 'retry_unwritten' ? RETRY_TIMEOUT_MS : CALL_TIMEOUT_MS
    return new Promise<T>((resolve, reject) => {
      // Never wait forever: if the core stops answering, say so instead of hanging the UI.
      const timer = setTimeout(() => {
        if (this.pending.delete(id)) reject(new Error('The speech engine did not answer in time.'))
      }, timeout)
      this.pending.set(id, {
        resolve: (value) => {
          clearTimeout(timer)
          ;(resolve as (v: unknown) => void)(value)
        },
        reject: (reason) => {
          clearTimeout(timer)
          reject(reason)
        }
      })
      child.stdin.write(`${JSON.stringify({ id, method, params: params ?? null })}\n`)
    })
  }

  stop(): void {
    this.stopping = true
    this.child?.stdin.end()
    this.child?.kill()
  }
}
