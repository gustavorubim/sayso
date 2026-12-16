import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { logFile, startLog, writeLog } from './log'

let dir: string
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'sayso-log-'))
})
afterEach(() => rmSync(dir, { recursive: true, force: true }))

describe('log file', () => {
  it('gets everything reported as an error', () => {
    const original = console.error
    console.error = vi.fn()
    try {
      startLog(dir, '1.2.3')
      console.error('[core] %s', 'something broke', new Error('boom'))
    } finally {
      console.error = original
    }
    const text = readFileSync(logFile()!, 'utf8')
    expect(text).toContain('Sayso 1.2.3 started')
    expect(text).toContain('[core] something broke')
    expect(text).toContain('boom')
  })

  it('starts over when it gets too long, and keeps the one before', () => {
    const path = join(dir, 'sayso.log')
    writeFileSync(path, 'x'.repeat(1_000_001))
    writeLog(path, 'fresh')
    expect(readFileSync(path, 'utf8')).toMatch(/^\S+ fresh\n$/)
    expect(readFileSync(join(dir, 'sayso.old.log'), 'utf8')).toHaveLength(1_000_001)
  })

  it('does not throw when it cannot be written', () => {
    expect(() => writeLog(join(dir, 'no', 'such', 'folder.log'), 'lost')).not.toThrow()
  })
})
