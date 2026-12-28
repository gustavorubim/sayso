import { describe, expect, it } from 'vitest'
import { clock, fileName, toSubtitles, toText, toTimedText } from './transcript'

const lines = [
  { at: 0.5, until: 2, text: 'Hello there.' },
  { at: 2.4, until: 3, text: 'How are you?' },
  { at: 3661.0456, until: 3662, text: 'Much later.' }
]

describe('transcripts as text', () => {
  it('reads like a clock', () => {
    expect([0, 9.9, 75, 3600, 3675, -1].map(clock)).toEqual(['0:00', '0:09', '1:15', '1:00:00', '1:01:15', '0:00'])
  })

  it('joins phrases, with a new paragraph after a long pause', () => {
    expect(toText(lines)).toBe('Hello there. How are you?\n\nMuch later.')
    expect(toText([])).toBe('')
  })

  it('puts the time in front of each phrase', () => {
    expect(toTimedText(lines)).toBe('[0:00] Hello there.\n[0:02] How are you?\n[1:01:01] Much later.\n')
  })

  it('says who spoke in a call', () => {
    const call = [
      { at: 0, until: 2, text: 'Hello?', who: 'others' as const },
      { at: 2, until: 3, text: 'Hi.', who: 'you' as const },
      { at: 3, until: 4, text: 'It is me.', who: 'you' as const },
      { at: 9, until: 10, text: 'Still there?', who: 'you' as const }
    ]
    expect(toText(call)).toBe('Others: Hello?\n\nYou: Hi. It is me.\n\nStill there?')
    expect(toTimedText(call.slice(0, 2))).toBe('[0:00] Others: Hello?\n[0:02] You: Hi.\n')
    expect(toSubtitles(call.slice(1, 2))).toContain('\nYou: Hi.\n')
  })

  it('makes subtitles that players understand', () => {
    expect(toSubtitles(lines)).toBe(
      '1\n00:00:00,500 --> 00:00:02,000\nHello there.\n\n' +
        '2\n00:00:02,400 --> 00:00:03,000\nHow are you?\n\n' +
        '3\n01:01:01,046 --> 01:01:02,000\nMuch later.\n\n'
    )
    // An empty line would end the subtitle early.
    expect(toSubtitles([{ at: 0, until: 1, text: 'a\n\nb' }])).toContain('a\nb\n\n')
    expect(toSubtitles([{ at: 59.9996, until: 61, text: 'a' }])).toContain('00:01:00,000 -->')
  })

  it('names the file after the recording', () => {
    expect(fileName({ title: 'Interview 3.mp3' }, 'txt')).toBe('Interview 3.txt')
    expect(fileName({ title: 'Call, 28 December 2026 14:30' }, 'srt')).toBe('Call, 28 December 2026 14 30.srt')
    expect(fileName({ title: 'a/b\\c:d?.wav' }, 'txt')).toBe('a b c d.txt')
    expect(fileName({ title: '...' }, 'txt')).toBe('Transcript.txt')
  })
})
