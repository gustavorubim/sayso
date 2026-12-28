import { describe, expect, it } from 'vitest'
import { fromCsv, merge, toCsv } from './dictionary'

describe('the dictionary as a file', () => {
  it('comes back exactly as it was saved', () => {
    const list = [
      { from: 'my address', to: '221B Baker Street, London' },
      { from: 'sign off', to: 'Kind regards,\n"Sherlock"; detective' },
      { from: 'são paulo', to: 'São Paulo' },
      { from: 'basically', to: '' }
    ]
    expect(fromCsv(toCsv(list))).toEqual(list)
    expect(fromCsv(toCsv([]))).toEqual([])
  })

  it('reads what spreadsheets make of it', () => {
    const expected = [
      { from: 'acme', to: 'ACME Corp' },
      { from: 'a, b', to: 'c; d' }
    ]
    // With semicolons, as in much of Europe and in Brazil; with tabs; without the first line.
    expect(fromCsv('\uFEFFWhen I say;Write\r\nacme;ACME Corp\r\n"a, b";"c; d"\r\n')).toEqual(expected)
    expect(fromCsv('acme\tACME Corp\na, b\tc; d')).toEqual(expected)
    expect(fromCsv('acme,ACME Corp\n\n"a, b", "c; d"\n,\n')).toEqual(expected)
  })

  it('refuses a file that is something else', () => {
    expect(() => fromCsv('Dear diary')).toThrow(/two columns/)
    expect(() => fromCsv('')).toThrow(/two columns/)
  })
})

describe('adding to the dictionary', () => {
  const list = [
    { from: 'one', to: '1' },
    { from: 'two', to: '2' }
  ]

  it('adds, changes and leaves alone', () => {
    const added = [
      { from: 'TWO', to: 'II' },
      { from: 'one', to: '1' },
      { from: 'three', to: '3' }
    ]
    expect(merge(list, added)).toEqual({
      list: [list[0], added[0], added[2]],
      news: 1,
      changed: 1,
      refused: 0
    })
    expect(list).toHaveLength(2)
  })

  it('has limits, so a wrong file cannot slow everything down', () => {
    const many = Array.from({ length: 2500 }, (_, i) => ({ from: `word ${i}`, to: 'x' }))
    const result = merge(list, many)
    expect(result.list).toHaveLength(2000)
    expect(result.refused).toBe(502)
    expect(merge(list, [{ from: 'x'.repeat(201), to: '' }]).refused).toBe(1)
    expect(merge(list, [{ from: 'x', to: 'y'.repeat(5001) }]).refused).toBe(1)
  })
})
