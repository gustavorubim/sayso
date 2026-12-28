// The dictionary as a file: two columns, "When I say" and "Write", that any spreadsheet can open.
import type { Replacement } from '../../shared/types'

/** More than anyone needs, and few enough to stay fast. */
const MOST = 2000
/** The longest spoken phrase and replacement to accept, in characters. */
const LONGEST_FROM = 200
const LONGEST_TO = 5000

const HEADER = ['When I say', 'Write']

const quote = (cell: string): string => (/[",;\r\n]|^\s|\s$/.test(cell) ? `"${cell.replaceAll('"', '""')}"` : cell)

export function toCsv(list: readonly Replacement[]): string {
  const rows = [HEADER, ...list.map((r) => [r.from, r.to])]
  // The mark at the start tells spreadsheets that accents are UTF-8.
  return '\uFEFF' + rows.map((row) => row.map(quote).join(',')).join('\r\n') + '\r\n'
}

/** Splits a table into cells. In many countries spreadsheets put `;` between them instead of `,`. */
function cells(text: string, separator: string): string[][] {
  const rows: string[][] = []
  let row: string[] = []
  let cell = ''
  let quoted = false
  const endCell = (): void => {
    row.push(cell)
    cell = ''
  }
  const endRow = (): void => {
    endCell()
    rows.push(row)
    row = []
  }
  for (let i = 0; i < text.length; i++) {
    const c = text[i]
    if (quoted) {
      if (c !== '"') cell += c
      else if (text[i + 1] === '"') cell += text[++i]
      else quoted = false
    } else if (c === '"' && cell.trim() === '') {
      quoted = true
      cell = ''
    } else if (c === separator) endCell()
    else if (c === '\n') endRow()
    else if (c !== '\r') cell += c
  }
  if (cell || row.length > 0) endRow()
  return rows
}

export function fromCsv(text: string): Replacement[] {
  const clean = text.replace(/^\uFEFF/, '')
  const firstLine = clean.slice(0, clean.search(/[\r\n]|$/))
  const separator = ['\t', ';', ','].find((s) => firstLine.includes(s))
  if (!separator) throw new Error('This file does not have two columns: what you say, and what to write.')
  return cells(clean, separator)
    .map(([from = '', to = '']) => ({ from: from.trim(), to: to.trim() }))
    .filter((r, i) => r.from && !(i === 0 && r.from.toLowerCase() === HEADER[0].toLowerCase()))
}

/** Adds `added` to `list`. The same spoken phrase again replaces what was there. */
export function merge(
  list: readonly Replacement[],
  added: readonly Replacement[]
): { list: Replacement[]; news: number; changed: number; refused: number } {
  const merged = new Map(list.map((r) => [r.from.toLowerCase(), r]))
  let [news, changed, refused] = [0, 0, 0]
  for (const r of added) {
    const key = r.from.toLowerCase()
    const old = merged.get(key)
    if (r.from.length > LONGEST_FROM || r.to.length > LONGEST_TO || (!old && merged.size >= MOST)) {
      refused += 1
      continue
    }
    if (!old) news += 1
    else if (old.to === r.to) continue
    else changed += 1
    // Taken out first, so that the newest is at the end, as when typed in by hand.
    merged.delete(key)
    merged.set(key, { from: r.from, to: r.to })
  }
  return { list: [...merged.values()], news, changed, refused }
}
