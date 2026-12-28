import { readFileSync, readdirSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { DEFAULT_SETTINGS } from '../renderer/src/test/fake-core'

// The engine (Rust) and the interface (TypeScript) each have their own definition of the
// settings. tests/contract/settings-keys.json is the list both must match: the Rust side
// checks it in core/src/settings.rs, this file checks the TypeScript side. Add a setting
// to one side only and one of the two tests fails.

const contract: string[] = JSON.parse(readFileSync('tests/contract/settings-keys.json', 'utf8'))

function interfaceKeys(name: string): string[] {
  const source = readFileSync('src/shared/types.ts', 'utf8')
  const body = source.match(new RegExp(`export interface ${name} \\{([\\s\\S]*?)\\n\\}`))?.[1]
  if (!body) throw new Error(`interface ${name} not found in src/shared/types.ts`)
  return [...body.matchAll(/^ {2}(\w+)\??:/gm)].map((m) => m[1]).sort()
}

describe('settings contract', () => {
  it('the Settings type has exactly the fields the engine sends', () => {
    expect(interfaceKeys('Settings')).toEqual(contract)
  })

  it('the test double has them too', () => {
    expect(Object.keys(DEFAULT_SETTINGS).sort()).toEqual(contract)
  })

  it('the contract is sorted and has no duplicates', () => {
    expect([...new Set(contract)].sort()).toEqual(contract)
  })
})

/** The names in the first column of a block of Rust or TypeScript. */
const names = (text: string, pattern: RegExp): string[] =>
  [...new Set([...text.matchAll(pattern)].map((m) => m[1]))].sort()

describe('engine and interface speak the same language', () => {
  const engine = readdirSync('core/src', { recursive: true })
    .map(String)
    .filter((file) => file.endsWith('.rs') && !file.includes('test'))
    .map((file) => readFileSync(`core/src/${file}`, 'utf8'))
    .join('\n')
  const types = readFileSync('src/shared/types.ts', 'utf8')
  const typed = (name: string): string[] =>
    names(types.match(new RegExp(`export interface ${name} \\{([\\s\\S]*?)\\n\\}`))![1], /^ {2}'?([\w-]+)'?\??:/gm)

  it('every event the engine sends is typed, and every typed event is sent', () => {
    const sent = names(engine, /emit\(\s*"([a-z-]+)"/g)
    expect(sent.length).toBeGreaterThan(5)
    // These two come from the Electron side.
    expect(typed('CoreEvents').filter((name) => !['core-exit', 'update'].includes(name))).toEqual(sent)
  })

  it('every typed method exists in the engine', () => {
    const answered = names(engine.match(/fn dispatch\([\s\S]*?\n\}/)![0], /^ {8}"(\w+)" =>/gm)
    expect(answered.length).toBeGreaterThan(15)
    for (const method of typed('CoreMethods')) expect(answered, method).toContain(method)
  })
})

describe('protocol types', () => {
  it('every engine method the interface may call is typed', () => {
    const main = readFileSync('src/main/index.ts', 'utf8')
    const allowed = [
      ...(main.match(/const RENDERER_METHODS = new Set\(\[([\s\S]*?)\]\)/)?.[1] ?? '').matchAll(/'(\w+)'/g)
    ]
      .map((m) => m[1])
      .sort()
    expect(allowed.length).toBeGreaterThan(10)
    const typed = interfaceKeys('CoreMethods')
    for (const method of allowed) expect(typed, `${method} is allowed but not typed`).toContain(method)
  })

  it('methods that start a recording or read files stay out of reach of the interface', () => {
    const main = readFileSync('src/main/index.ts', 'utf8')
    const allowed = main.match(/const RENDERER_METHODS = new Set\(\[([\s\S]*?)\]\)/)?.[1] ?? ''
    for (const method of [
      'toggle_recording',
      'toggle_capture',
      'transcribe_file',
      'start_file_transcript',
      'start_call_transcript',
      'set_api_key'
    ]) {
      expect(allowed, `${method} must not be callable from the interface`).not.toContain(`'${method}'`)
    }
  })
})
