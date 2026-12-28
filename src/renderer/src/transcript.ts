import type { Transcript, TranscriptLine } from '../../shared/types'

/** `75` → `1:15`, `3675` → `1:01:15` */
export function clock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds))
  const [h, m, s] = [Math.floor(whole / 3600), Math.floor(whole / 60) % 60, whole % 60]
  const two = (n: number): string => String(n).padStart(2, '0')
  return h > 0 ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`
}

export const speakers = { you: 'You', others: 'Others' }

const label = (line: TranscriptLine): string => (line.who ? `${speakers[line.who]}: ` : '')

/** Only the words, one phrase after another. A pause of two seconds, or somebody else, starts a new paragraph. */
export function toText(lines: TranscriptLine[]): string {
  return lines
    .map((line, i) => {
      const before = lines[i - 1]
      if (!before) return label(line) + line.text
      if (line.who !== before.who) return `\n\n${label(line)}${line.text}`
      return (line.at - before.until >= 2 ? '\n\n' : ' ') + line.text
    })
    .join('')
}

/** Every phrase on a line of its own, with the time it was said. */
export function toTimedText(lines: TranscriptLine[]): string {
  return lines.map((line) => `[${clock(line.at)}] ${label(line)}${line.text}\n`).join('')
}

/** Subtitles, in the format every video player reads. */
export function toSubtitles(lines: TranscriptLine[]): string {
  const time = (seconds: number): string => {
    const ms = Math.max(0, Math.round(seconds * 1000))
    const pad = (n: number, digits = 2): string => String(n).padStart(digits, '0')
    const [h, m, s] = [Math.floor(ms / 3_600_000), Math.floor(ms / 60_000) % 60, Math.floor(ms / 1000) % 60]
    return `${pad(h)}:${pad(m)}:${pad(s)},${pad(ms % 1000, 3)}`
  }
  return lines
    .map(
      (line, i) =>
        `${i + 1}\n${time(line.at)} --> ${time(line.until)}\n${label(line)}${line.text.replace(/\n+/g, '\n')}\n\n`
    )
    .join('')
}

/** A name for a file, from a title that may hold characters no file name can. */
export function fileName(transcript: Pick<Transcript, 'title'>, extension: string): string {
  const base = transcript.title
    .replace(/\.[a-z0-9]{2,4}$/i, '')
    // eslint-disable-next-line no-control-regex
    .replace(/[<>:"/\\|?*\u0000-\u001f]+/g, ' ')
    .replace(/[\s.]+$/, '')
    .trim()
  return `${base || 'Transcript'}.${extension}`
}
