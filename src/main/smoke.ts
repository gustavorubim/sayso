import { spawn } from 'node:child_process'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { type BrowserWindow, app, nativeImage, screen } from 'electron'
import type { ModelInfo, Settings, Status, Transcript, TranscriptSummary } from '../shared/types'
import type { Core } from './core'

// A self-check of the packaged app, run by CI (scripts/smoke-test.mjs).
//
// Unit tests cannot see packaging mistakes: a file left out of the installer, a binary the
// operating system refuses to run, a preload script that fails to load. This starts the
// real app, checks the pieces that have broken before, writes the result to a file and
// exits. It is active only when SAYSO_SMOKE_TEST is set, and it uses a throwaway data
// folder, so it never touches a user's settings or opens the microphone.

export const SMOKE_TEST = Boolean(process.env['SAYSO_SMOKE_TEST'])

interface Context {
  core: Core
  mainWindow: BrowserWindow
  overlay: BrowserWindow
  iconPaths: Record<string, string>
}

type Check = [name: string, run: () => Promise<boolean | string>]

/** Runs `script` in a page, retrying until it returns true or time runs out. */
async function waitFor(win: BrowserWindow, script: string, timeoutMs = 20_000): Promise<boolean> {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    try {
      if (await win.webContents.executeJavaScript(script, true)) return true
    } catch {
      // the page is still loading
    }
    await new Promise((resolve) => setTimeout(resolve, 250))
  }
  return false
}

/** Presses and releases F24 the way a keyboard would, for whichever program is listening. */
function pressF24(): void {
  const script = `
    Add-Type -Name Keys -Namespace Smoke -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);'
    [Smoke.Keys]::keybd_event(0x87, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 100
    [Smoke.Keys]::keybd_event(0x87, 0, 2, [UIntPtr]::Zero)`
  spawn('powershell', ['-NoProfile', '-Command', script], { windowsHide: true, stdio: 'ignore' })
}

export async function runSmokeTest({ core, mainWindow, overlay, iconPaths }: Context): Promise<void> {
  const checks: Check[] = [
    [
      'the speech engine starts and answers',
      async () => {
        const settings = await core.call<Settings>('get_settings')
        return typeof settings.shortcut === 'string' && settings.shortcut.length > 0
      }
    ],
    [
      'the model catalog is available',
      async () => {
        const models = await core.call<ModelInfo[]>('list_models')
        return models.length >= 7 || `only ${models.length} models`
      }
    ],
    ...Object.entries(iconPaths).map(([name, path]): Check => [
      `the ${name} icon is packaged`,
      async () => !nativeImage.createFromPath(path).isEmpty() || `empty image at ${path}`
    ]),
    ['the main window renders', () => waitFor(mainWindow, "document.querySelector('.shell') !== null")],
    ['the listening indicator loads', () => waitFor(overlay, "document.querySelector('#root') !== null")],
    [
      'the interface can reach the engine',
      () => waitFor(mainWindow, "window.stt.call('list_models').then((m) => m.length >= 7, () => false)")
    ],
    [
      'every screen opens',
      () =>
        waitFor(
          mainWindow,
          `(async () => {
            const names = [...document.querySelectorAll('.nav-item')].map((b) => b.textContent)
            if (names.length < 6) return false
            for (const name of names) {
              const item = [...document.querySelectorAll('.nav-item')].find((b) => b.textContent === name)
              if (!item) return false
              item.click()
              await new Promise((resolve) => setTimeout(resolve, 300))
              if (!document.querySelector('.page') || document.querySelector('.page-error')) return false
            }
            return true
          })()`
        )
    ],
    [
      'the dictionary can be saved to a file',
      async () => {
        const settings = await core.call<Settings>('get_settings')
        const replacements = [{ from: 'são paulo', to: 'São Paulo' }]
        await core.call('save_settings', { ...settings, replacements })
        mainWindow.webContents.reload() // so the window sees the new word
        const path = join(app.getPath('userData'), 'dictionary.csv')
        const saved = new Promise<string>((resolve) => {
          setTimeout(() => resolve('no file was offered'), 15_000)
          mainWindow.webContents.session.once('will-download', (_e, item) => {
            item.setSavePath(path) // instead of asking where
            item.once('done', (_done, state) => resolve(state))
          })
        })
        const clicked = await waitFor(
          mainWindow,
          `(() => {
            const button = (text) => [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === text)
            button('Dictionary')?.click()
            const save = button('Save to a file')
            save?.click()
            return save !== undefined
          })()`
        )
        if (!clicked) return 'there was no button to save it'
        const state = await saved
        await core.call('save_settings', settings)
        if (state !== 'completed') return state
        return readFileSync(path, 'utf8').includes('são paulo,São Paulo') || 'the file does not hold the words'
      }
    ],
    [
      // Showing it must not depend on the main window, which is usually closed to the tray.
      'the listening indicator appears while the main window is hidden',
      async () => {
        mainWindow.hide()
        const says = (text: string): Promise<boolean> =>
          waitFor(overlay, `document.querySelector('.pill')?.textContent === '${text}'`, 5_000)
        // Only the announcement is made up, so the microphone stays off.
        core.emit('event', 'status', { phase: 'recording' } satisfies Status)
        if (!overlay.isVisible()) return 'it was not shown when a recording started'
        if (!overlay.isAlwaysOnTop()) return 'other windows can cover it'
        if (!(await says('Listening'))) return 'it was shown, but empty'
        const { x, y, width, height } = overlay.getBounds()
        const area = screen.getDisplayNearestPoint({ x, y }).workArea
        const inside =
          x >= area.x && y >= area.y && x + width <= area.x + area.width && y + height <= area.y + area.height
        if (!inside) return `it was shown outside the screen, at ${x},${y}`
        core.emit('event', 'status', { phase: 'idle' } satisfies Status)
        return !overlay.isVisible() || 'it stayed after the recording ended'
      }
    ],
    [
      'a shortcut works while the main window is hidden',
      async () => {
        if (process.platform !== 'win32') return 'skipped: keys are only simulated on Windows'
        mainWindow.hide()
        const settings = await core.call<Settings>('get_settings')
        // Without a model the engine answers the shortcut with an error instead of recording.
        await core.call('save_settings', { ...settings, model_id: null, shortcut: 'F24' })
        const answered = new Promise<boolean>((resolve) => {
          core.on('event', (event: string, payload: unknown) => {
            if (event === 'status' && (payload as Status).phase === 'error') resolve(true)
          })
          setTimeout(() => resolve(false), 15_000)
        })
        pressF24()
        const arrived = await answered
        await core.call('save_settings', settings)
        if (!arrived) return 'the key press never reached the engine'
        return overlay.isVisible() || 'the engine answered, but the indicator was not shown'
      }
    ],
    [
      'the packaged engine transcribes a recording',
      async () => {
        // Needs a downloaded model, so it only runs when the script provides one.
        const wav = process.env['SAYSO_SMOKE_AUDIO']
        const modelId = process.env['SAYSO_SMOKE_MODEL']
        if (!wav || !modelId) return 'skipped: no speech model was provided'
        if (!existsSync(wav)) return `recording not found: ${wav}`
        const settings = await core.call<Settings>('get_settings')
        await core.call('save_settings', { ...settings, model_id: modelId, language: 'en' })
        const transcript = await core.call<string>('transcribe_file', { path: wav })
        const normalise = (text: string): string[] =>
          text
            .toLowerCase()
            .replace(/[^a-z0-9' ]+/g, ' ')
            .split(/\s+/)
            .filter(Boolean)
        const expected = normalise(readFileSync(wav.replace(/\.wav$/, '.txt'), 'utf8'))
        const got = new Set(normalise(transcript))
        const found = expected.filter((word) => got.has(word)).length
        return found >= expected.length * 0.8 || `expected "${expected.join(' ')}", got "${transcript.trim()}"`
      }
    ],
    [
      'a file becomes a transcript on the screen',
      async () => {
        const wav = process.env['SAYSO_SMOKE_AUDIO']
        if (!wav || !process.env['SAYSO_SMOKE_MODEL']) return 'skipped: no speech model was provided'
        const path = join(dirname(wav), '..', 'formats', 'voice.m4a')
        if (!existsSync(path)) return `recording not found: ${path}`
        const id = await core.call<number>('start_file_transcript', { path })
        const shown = await waitFor(
          mainWindow,
          `(async () => {
            const button = (text) => [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === text)
            const said = document.querySelector('.transcript li p')?.textContent
            if (said) return said.toLowerCase().includes('cutter') || said.toLowerCase().includes('coast')
            const next = button('voice.m4a') ?? button('Transcripts')
            next?.click()
            return false
          })()`,
          60_000
        )
        const transcript = await core.call<Transcript>('get_transcript', { id })
        if (!shown) return `it was not shown; the engine has ${JSON.stringify(transcript)}`
        return transcript.lines.length > 0 || 'the transcript is empty'
      }
    ],
    [
      // The test machines have no microphone, which is the case that must not go wrong.
      'a call is written down, or it says why not',
      async () => {
        const why = await core.call('start_call_transcript').then(
          () => '',
          (err: Error) => err.message
        )
        await new Promise((resolve) => setTimeout(resolve, 1500))
        const listening = async (): Promise<boolean> =>
          (await core.call<TranscriptSummary[]>('list_transcripts')).some((t) => t.running)
        if (why) return !(await listening()) || `it still listens after: ${why}`
        if (!(await listening())) return 'it stopped by itself'
        await core.call('stop_transcript')
        await new Promise((resolve) => setTimeout(resolve, 3000))
        return !(await listening()) || 'it did not stop'
      }
    ],
    [
      'the log file is written',
      async () => {
        const path = join(app.getPath('userData'), 'logs', 'sayso.log')
        return (existsSync(path) && readFileSync(path, 'utf8').includes('started on')) || `nothing useful in ${path}`
      }
    ],
    [
      'the interface cannot start a recording',
      () => waitFor(mainWindow, "window.stt.call('toggle_recording').then(() => false, () => true)", 5_000)
    ],
    [
      // Last, because it kills the engine: the app must bring it back by itself, with the
      // settings it had, and the interface must be able to use it again.
      'the engine comes back after a crash',
      async () => {
        const before = await core.call<Settings>('get_settings')
        const restarted = new Promise<void>((resolve) => core.once('started', () => resolve()))
        // In the middle of a dictation, when it matters that the person is told.
        core.emit('event', 'status', { phase: 'recording' } satisfies Status)
        core.crashForTest()
        const told = await waitFor(
          overlay,
          "document.querySelector('.pill')?.textContent.startsWith('Sayso had to restart')",
          5_000
        )
        if (!told) return 'the indicator did not say that the engine stopped'
        const inTime = await Promise.race([
          restarted.then(() => true),
          new Promise<boolean>((resolve) => setTimeout(() => resolve(false), 15_000))
        ])
        if (!inTime) return 'the engine was not restarted within 15 s'
        const after = await core.call<Settings>('get_settings')
        if (JSON.stringify(after) !== JSON.stringify(before)) return 'settings changed across the restart'
        const reachable = await waitFor(
          mainWindow,
          "window.stt.call('list_models').then((m) => m.length >= 7, () => false)",
          10_000
        )
        return reachable || 'the interface could not reach the restarted engine'
      }
    ]
  ]

  const results: { name: string; ok: boolean; detail?: string }[] = []
  for (const [name, run] of checks) {
    try {
      const outcome = await run()
      if (outcome === true) results.push({ name, ok: true })
      else if (typeof outcome === 'string' && outcome.startsWith('skipped')) {
        results.push({ name, ok: true, detail: outcome })
      } else results.push({ name, ok: false, detail: String(outcome) })
    } catch (err) {
      results.push({ name, ok: false, detail: err instanceof Error ? err.message : String(err) })
    }
  }

  const ok = results.every((r) => r.ok)
  const report = JSON.stringify({ ok, version: app.getVersion(), platform: process.platform, results }, null, 2)
  const out = process.env['SAYSO_SMOKE_RESULT']
  if (out) writeFileSync(out, report)
  console.log(report)
  core.stop()
  app.exit(ok ? 0 : 1)
}
