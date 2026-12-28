// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Settings, Transcript } from '../../shared/types'
import { App } from './App'
import { PageBoundary } from './components'
import { type FakeCore, type Initial, cloudModel, fakeCore, finishDownload, model } from './test/fake-core'

afterEach(cleanup)

/** Renders the app against a simulated engine and waits until it has loaded. */
async function start(initial: Initial = {}): Promise<FakeCore> {
  const core = fakeCore(initial)
  window.stt = core.api
  render(<App />)
  await screen.findByRole('navigation')
  return core
}

async function open(name: string): Promise<void> {
  fireEvent.click(screen.getByRole('button', { name }))
  await screen.findByRole('heading', { level: 1 })
}

const lastSave = (core: FakeCore): Settings => core.callsTo('save_settings').at(-1) as Settings

const withModel: Initial = {
  settings: { model_id: 'fast' },
  models: [model('fast', 'Fast Model', { installed: true, recommended: true }), model('big', 'Big Model')]
}

describe('first run', () => {
  it('shows the shortcut and asks for a model', async () => {
    await start()
    expect(screen.getByText('Ctrl')).toBeTruthy()
    expect(screen.getByText('Space')).toBeTruthy()
    expect(screen.getByText('One step left: choose a speech model.')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Choose a speech model' }))
    expect(await screen.findByRole('heading', { name: 'Speech models' })).toBeTruthy()
  })

  it('shows the version', async () => {
    await start()
    expect(await screen.findByText('Version 9.9.9')).toBeTruthy()
  })
})

describe('navigation', () => {
  it('opens every screen', async () => {
    await start(withModel)
    for (const [item, heading] of [
      ['Speech models', 'Speech models'],
      ['Rewrite', 'Rewrite'],
      ['Dictionary', 'Dictionary'],
      ['History', 'History'],
      ['Settings', 'Settings']
    ]) {
      await open(item)
      expect(screen.getByRole('heading', { level: 1, name: heading })).toBeTruthy()
    }
    await open('Dictate')
    expect(screen.getByText('Ready with Fast Model.')).toBeTruthy()
  })
})

describe('dictate screen', () => {
  it('follows the recording state', async () => {
    const core = await start(withModel)
    act(() => core.emit('status', { phase: 'recording' }))
    expect(screen.getByText('Listening…')).toBeTruthy()
    act(() => core.emit('status', { phase: 'recording', waiting: 2 }))
    expect(screen.getByText('Listening… (2 still to write)')).toBeTruthy()
    act(() => core.emit('status', { phase: 'transcribing', waiting: 1 }))
    expect(screen.getByText('Writing…')).toBeTruthy()
    act(() => core.emit('status', { phase: 'rewriting' }))
    expect(screen.getByText('Polishing the wording…')).toBeTruthy()
    act(() => core.emit('status', { phase: 'idle' }))
    expect(screen.getByText('Ready with Fast Model.')).toBeTruthy()
  })

  it('shows an error from the engine as a notice', async () => {
    const core = await start(withModel)
    act(() => core.emit('status', { phase: 'error', message: 'Heard only silence.' }))
    expect(screen.getByRole('alert').textContent).toContain('Heard only silence.')
    fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }))
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('explains each mode in its own words', async () => {
    await start({ ...withModel, settings: { model_id: 'fast', mode: 'toggle' } })
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('Press it again')
    cleanup()
    await start({ ...withModel, settings: { model_id: 'fast', timing: 'live' } })
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('at each pause')
  })

  it('lists recent dictations and the optional shortcuts', async () => {
    await start({
      ...withModel,
      settings: {
        model_id: 'fast',
        rewrite_enabled: true,
        capture_enabled: true,
        typing_shortcut: 'MouseBack',
        typing_rewrite_shortcut: 'F14',
        cancel_shortcut: 'F16',
        again_shortcut: 'F17'
      },
      history: [{ id: Date.now(), text: 'Buy milk.', model: 'fast', duration_ms: 1200, words: 2, rewritten: false }]
    })
    expect(screen.getByText('Buy milk.')).toBeTruthy()
    expect(screen.getByText(/tidies the wording before/)).toBeTruthy()
    expect(screen.getByText(/types your words key by key/)).toBeTruthy()
    expect(screen.getByText(/tidies the wording, then types/)).toBeTruthy()
    expect(screen.getByText(/what the computer is playing/)).toBeTruthy()
    expect(screen.getByText(/throws away what you are saying/)).toBeTruthy()
    expect(screen.getByText(/writes your last dictation again/)).toBeTruthy()
  })
})

describe('what needs attention', () => {
  const taken = { 'shortcut-0': 'Could not register Ctrl+Shift+Space. Another app may be using it.' }

  it('shows a shortcut that failed before the window was open, until it works', async () => {
    const core = await start({ ...withModel, problems: taken })
    const alert = await screen.findByRole('alert')
    expect(alert.textContent).toContain('A shortcut does not work. Could not register')
    fireEvent.click(within(alert).getByRole('button', { name: 'Change shortcuts' }))
    expect(await screen.findByRole('heading', { level: 1, name: 'Settings' })).toBeTruthy()
    act(() => core.emit('problems-changed', {}))
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('can be hidden, and comes back for something new', async () => {
    const core = await start({ ...withModel, problems: { settings: 'The settings file was damaged.' } })
    fireEvent.click(await screen.findByRole('button', { name: 'Hide' }))
    expect(screen.queryByRole('alert')).toBeNull()
    act(() => core.emit('problems-changed', { settings: 'The settings file was damaged.', ...taken }))
    expect(screen.getByRole('alert').textContent).toContain('Could not register')
  })

  it('gives back words that could not be written', async () => {
    const core = await start({ ...withModel, unwritten: { text: 'Do not lose me.', seconds: 0 } })
    expect(await screen.findByText('Do not lose me.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Done' }))
    await waitFor(() => expect(screen.queryByText('Do not lose me.')).toBeNull())
    expect(core.callsTo('copy_text')).toEqual([{ text: 'Do not lose me.' }])
    expect(core.callsTo('discard_unwritten')).toHaveLength(1)
  })

  it('tries a recording again, as often as it takes', async () => {
    const core = await start(withModel)
    core.unwritten = { text: '', seconds: 42 }
    act(() => core.emit('unwritten-changed', null))
    expect(await screen.findByText(/42 s of speech could not be turned into text/)).toBeTruthy()

    core.retry = 'No connection.'
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect((await screen.findByRole('alert')).textContent).toContain('No connection.')

    // Throwing a recording away cannot be undone, so it takes two clicks.
    fireEvent.click(screen.getByRole('button', { name: 'Throw away' }))
    expect(core.callsTo('discard_unwritten')).toHaveLength(0)
    fireEvent.click(screen.getByRole('button', { name: 'Keep' }))

    core.retry = { text: 'Here I am.', seconds: 0 }
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('Here I am.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
  })

  it('leads to the log file', async () => {
    const core = await start(withModel)
    await open('Settings')
    fireEvent.click(screen.getByRole('button', { name: 'Show the file' }))
    expect(core.shownLog).toBe(1)
  })
})

describe('speech models', () => {
  it('downloads a model picked in the dropdown, then switches to it', async () => {
    const core = await start()
    await open('Speech models')
    fireEvent.change(screen.getByLabelText('Model in use'), { target: { value: 'big' } })
    await waitFor(() => expect(core.callsTo('download_model')).toEqual([{ id: 'big' }]))
    expect(await screen.findByText(/becomes active as soon as its download finishes/)).toBeTruthy()
    // Not selected until it has actually arrived.
    expect(core.callsTo('save_settings')).toEqual([])

    act(() => finishDownload(core, 'big'))
    await waitFor(() => expect(lastSave(core)?.model_id).toBe('big'))
  })

  it('shows progress while downloading and offers to cancel', async () => {
    const core = await start()
    await open('Speech models')
    fireEvent.click(screen.getAllByRole('button', { name: 'Download' })[0])
    await waitFor(() => expect(core.callsTo('download_model')).toEqual([{ id: 'fast' }]))
    act(() =>
      core.emit('download-progress', {
        id: 'fast',
        downloaded: 150_000_000,
        total: 300_000_000,
        done: false,
        error: null
      })
    )
    expect(screen.getByText('150 MB of 300 MB')).toBeTruthy()
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('50')
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(core.callsTo('cancel_download')).toEqual([{ id: 'fast' }]))
  })

  it('reports a failed download', async () => {
    const core = await start()
    await open('Speech models')
    act(() =>
      core.emit('download-progress', {
        id: 'fast',
        downloaded: 0,
        total: 1,
        done: true,
        error: 'The downloaded file did not match its checksum.'
      })
    )
    expect((await screen.findByRole('alert')).textContent).toContain('checksum')
  })

  it('switches to a downloaded model without downloading again', async () => {
    const core = await start({
      settings: { model_id: 'fast' },
      models: [model('fast', 'Fast Model', { installed: true }), model('big', 'Big Model', { installed: true })]
    })
    await open('Speech models')
    fireEvent.click(screen.getByRole('button', { name: 'Use' }))
    await waitFor(() => expect(lastSave(core)?.model_id).toBe('big'))
    expect(core.callsTo('download_model')).toEqual([])
  })

  it('deletes a model', async () => {
    const core = await start(withModel)
    await open('Speech models')
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(core.callsTo('delete_model')).toEqual([{ id: 'fast' }]))
  })

  it('offers only the languages the model in use supports', async () => {
    const core = await start({
      settings: { model_id: 'big' },
      models: [model('big', 'Big Model', { installed: true, language_choices: ['en', 'pt'], auto_language: true })]
    })
    await open('Speech models')
    const language = screen.getByLabelText('Spoken language') as HTMLSelectElement
    expect([...language.options].map((o) => o.value)).toEqual(['auto', 'en', 'pt'])
    fireEvent.change(language, { target: { value: 'pt' } })
    await waitFor(() => expect(lastSave(core)?.language).toBe('pt'))
  })

  it('marks the model in use and the recommended one, and links to the model card', async () => {
    const core = await start({
      settings: { model_id: 'big' },
      models: [model('fast', 'Fast Model', { recommended: true }), model('big', 'Big Model', { installed: true })]
    })
    await open('Speech models')
    expect(screen.getByText('In use')).toBeTruthy()
    expect(screen.getByText('Good first choice')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'source/fast on Hugging Face' }))
    expect(core.opened).toEqual(['https://huggingface.co/source/fast'])
  })
})

describe('cloud models', () => {
  const models = [
    model('fast', 'Fast Model', { installed: true, recommended: true }),
    cloudModel('maker/best', 'Best Cloud', {
      recommended: true,
      maker: 'Acme',
      error_rate: 1.95,
      dollars_per_hour: 0.1
    }),
    cloudModel('maker/other', 'Other Cloud')
  ]
  const hour = Math.floor(Date.now() / 3_600_000)
  const spending = {
    session: { hour: 0, transcribe: 0.02, rewrite: 0.004, seconds: 150, requests: 4 },
    hours: [
      { hour: hour - 24 * 60, transcribe: 9, rewrite: 0, seconds: 6000, requests: 50 },
      { hour, transcribe: 0.25, rewrite: 0.05, seconds: 1200, requests: 30 }
    ]
  }

  it('lists the cloud models with their accuracy and price, and asks for a key first', async () => {
    const core = await start({
      settings: { model_id: 'fast' },
      models: models.map((m) => ({ ...m, installed: !m.cloud }))
    })
    await open('Speech models')
    expect(screen.getByRole('heading', { name: 'In the cloud' })).toBeTruthy()
    expect(screen.getByText('1.95% of words wrong')).toBeTruthy()
    expect(screen.getByText('About $0.10 an hour')).toBeTruthy()
    expect(screen.getByText('Most accurate')).toBeTruthy()

    fireEvent.change(screen.getByLabelText('Model in use'), { target: { value: 'maker/best' } })
    expect(await screen.findByText(/Add your OpenRouter API key under Rewrite/)).toBeTruthy()
    expect(core.callsTo('save_settings')).toEqual([])

    fireEvent.click(screen.getAllByRole('button', { name: 'Add key' })[0])
    expect(await screen.findByRole('heading', { level: 1, name: 'Rewrite' })).toBeTruthy()
  })

  it('becomes usable once a key is saved, and says where the audio goes', async () => {
    const core = await start({
      settings: { model_id: 'fast' },
      models: models.map((m) => ({ ...m, installed: !m.cloud }))
    })
    expect(screen.getByText('Your audio never leaves this computer.')).toBeTruthy()
    await open('Rewrite')
    fireEvent.change(screen.getByPlaceholderText('sk-or-…'), { target: { value: 'sk-or-test' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save key' }))
    await screen.findByRole('button', { name: 'Remove key' })

    await open('Speech models')
    fireEvent.click(await screen.findByRole('button', { name: 'Use Best Cloud' }))
    await waitFor(() => expect(lastSave(core)?.model_id).toBe('maker/best'))
    expect(await screen.findByText(/sent to OpenRouter and on to Acme/)).toBeTruthy()
    expect(screen.getByText('Your audio is sent to OpenRouter to be written down.')).toBeTruthy()
  })

  it('adds up what the cloud cost by session, day, week and month', async () => {
    await start({ settings: { model_id: 'maker/best' }, models, hasKey: true, spending })
    expect(screen.getByText('Ready with Best Cloud.')).toBeTruthy()
    const totals = within(await screen.findByLabelText('Cloud spending'))
    expect(totals.getByText('$0.02')).toBeTruthy() // since Sayso started: 0.02 + 0.004
    expect(totals.getByText('3 min of speech')).toBeTruthy()
    // Today, and (with a two-month-old hour left out) this week and this month.
    expect(totals.getAllByText('$0.30')).toHaveLength(3)
    expect(totals.getAllByText('20 min of speech')).toHaveLength(3)
  })

  it('updates the totals when the engine reports a new cost', async () => {
    const core = await start({ settings: { model_id: 'maker/best' }, models, hasKey: true })
    const totals = within(await screen.findByLabelText('Cloud spending'))
    expect(totals.getAllByText('$0.00')).toHaveLength(4)
    core.spending = spending
    act(() => core.emit('spending-changed', null))
    expect(await totals.findByText('$0.02')).toBeTruthy()
  })

  it('reads what the whole OpenRouter account has spent, or says why it could not', async () => {
    const core = await start({ settings: { model_id: 'maker/best' }, models, hasKey: true })
    fireEvent.click(await screen.findByRole('button', { name: 'Check' }))
    expect(await screen.findByText(/Today \$0.50, this week \$1.25, this month \$3.00/)).toBeTruthy()
    core.account = 'OpenRouter rejected the API key.'
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }))
    expect(await screen.findByText('OpenRouter rejected the API key.')).toBeTruthy()
  })

  it('shows what each dictation cost in the history', async () => {
    await start({
      settings: { model_id: 'maker/best' },
      models,
      hasKey: true,
      history: [
        {
          id: Date.now(),
          text: 'From the cloud.',
          model: 'maker/best',
          duration_ms: 3000,
          words: 3,
          rewritten: false,
          cost: 0.0003
        }
      ]
    })
    await open('History')
    expect(screen.getByText('$0.0003')).toBeTruthy()
    expect(screen.getByText('Best Cloud')).toBeTruthy()
  })
})

describe('dictionary', () => {
  it('adds, replaces and removes a replacement', async () => {
    const core = await start(withModel)
    await open('Dictionary')
    const add = screen.getByRole('button', { name: 'Add replacement' }) as HTMLButtonElement
    expect(add.disabled).toBe(true)

    fireEvent.change(screen.getByLabelText('When I say'), { target: { value: '  my address ' } })
    fireEvent.change(screen.getByLabelText('Write'), { target: { value: '221B Baker Street' } })
    fireEvent.click(add)
    await waitFor(() => expect(lastSave(core)?.replacements).toEqual([{ from: 'my address', to: '221B Baker Street' }]))
    expect(await screen.findByText('221B Baker Street')).toBeTruthy()

    // The same phrase again replaces the old entry; it does not add a second one.
    fireEvent.change(screen.getByLabelText('When I say'), { target: { value: 'My Address' } })
    fireEvent.change(screen.getByLabelText('Write'), { target: { value: '10 Downing Street' } })
    fireEvent.click(add)
    await waitFor(() => expect(lastSave(core)?.replacements).toEqual([{ from: 'My Address', to: '10 Downing Street' }]))

    fireEvent.click(await screen.findByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(lastSave(core)?.replacements).toEqual([]))
  })

  const chooseFile = (text: string): void => {
    const input = screen.getByLabelText('Dictionary file')
    fireEvent.change(input, { target: { files: [new File([text], 'words.csv', { type: 'text/csv' })] } })
  }

  it('adds words from a file, and says what it did', async () => {
    const replacements = [{ from: 'one', to: '1' }]
    const core = await start({ ...withModel, settings: { model_id: 'fast', replacements } })
    await open('Dictionary')
    chooseFile('When I say;Write\nOne;I\nacme;ACME Corp\n')
    expect(await screen.findByText('Added 1, changed 1.')).toBeTruthy()
    expect(lastSave(core)?.replacements).toEqual([
      { from: 'One', to: 'I' },
      { from: 'acme', to: 'ACME Corp' }
    ])
    // Nothing new: nothing to save.
    chooseFile('acme,ACME Corp')
    expect(await screen.findByText('Added 0, changed 0.')).toBeTruthy()
    expect(core.callsTo('save_settings')).toHaveLength(1)
  })

  it('explains a file it cannot use and changes nothing', async () => {
    const core = await start(withModel)
    await open('Dictionary')
    chooseFile('Dear diary')
    expect((await screen.findByRole('alert')).textContent).toContain('two columns')
    expect(core.callsTo('save_settings')).toEqual([])
  })

  it('saves the words to a file', async () => {
    await start({ ...withModel, settings: { model_id: 'fast', replacements: [{ from: 'acme', to: 'ACME Corp' }] } })
    await open('Dictionary')
    let saved: Blob | undefined
    const names: string[] = []
    URL.createObjectURL = (blob) => {
      saved = blob as Blob
      return 'blob:dictionary'
    }
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      names.push(this.download)
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save to a file' }))
    click.mockRestore()
    expect(names).toEqual(['Sayso dictionary.csv'])
    expect(await saved!.text()).toContain('acme,ACME Corp')
  })

  it('switches spoken line breaks and filler removal', async () => {
    const core = await start(withModel)
    await open('Dictionary')
    fireEvent.click(screen.getByRole('switch', { name: /Spoken line breaks/ }))
    await waitFor(() => expect(lastSave(core)?.voice_commands).toBe(false))
    fireEvent.click(screen.getByRole('switch', { name: /Remove filler sounds/ }))
    await waitFor(() => expect(lastSave(core)?.remove_fillers).toBe(true))
  })
})

describe('history', () => {
  const history = [
    { id: 3, text: 'Send the report today.', model: 'fast', duration_ms: 2000, words: 4, rewritten: true },
    { id: 2, text: 'Call the dentist.', model: 'fast', duration_ms: 1500, words: 3, rewritten: false },
    { id: 1, text: 'Report the outage.', model: 'fast', duration_ms: 1500, words: 3, rewritten: false }
  ]

  it('searches, copies and deletes', async () => {
    const core = await start({ ...withModel, history })
    await open('History')
    expect(screen.getByText('Rewritten')).toBeTruthy()

    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: 'REPORT' } })
    expect(screen.queryByText('Call the dentist.')).toBeNull()
    expect(screen.getByText('Send the report today.')).toBeTruthy()
    expect(screen.getByText('Report the outage.')).toBeTruthy()

    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: 'zebra' } })
    expect(screen.getByText(/No dictation contains/)).toBeTruthy()
    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: '' } })

    const first = screen.getByText('Send the report today.').closest('li')!
    fireEvent.click(within(first).getByRole('button', { name: 'Copy' }))
    await waitFor(() => expect(core.callsTo('copy_text')).toEqual([{ text: 'Send the report today.' }]))
    expect(await within(first).findByRole('button', { name: 'Copied' })).toBeTruthy()

    fireEvent.click(within(first).getByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(screen.queryByText('Send the report today.')).toBeNull())
    expect(core.callsTo('delete_history_item')).toEqual([{ id: 3 }])
  })

  it('teaches the dictionary a word that came out wrong', async () => {
    const core = await start({ ...withModel, history })
    await open('History')
    const text = screen.getByText(history[0].text)
    window.getSelection()!.setBaseAndExtent(text.firstChild!, 0, text.firstChild!, history[0].text.indexOf(' '))
    fireEvent.click(screen.getAllByRole('button', { name: 'Fix a word' })[0])
    const wrong = screen.getByLabelText('What Sayso wrote') as HTMLInputElement
    expect(wrong.value).toBe(history[0].text.split(' ')[0])

    const add = screen.getByRole('button', { name: 'Add to dictionary' }) as HTMLButtonElement
    expect(add.disabled).toBe(true)
    fireEvent.change(screen.getByLabelText('What it should be'), { target: { value: 'Bye' } })
    fireEvent.click(add)
    await waitFor(() => expect(lastSave(core)?.replacements).toEqual([{ from: wrong.value, to: 'Bye' }]))
    fireEvent.click(await screen.findByRole('button', { name: 'Open the dictionary' }))
    expect(await screen.findByRole('heading', { level: 1, name: 'Dictionary' })).toBeTruthy()
  })

  it('does not take words marked somewhere else', async () => {
    const core = await start({ ...withModel, history })
    await open('History')
    const other = screen.getByText(history[1].text)
    window.getSelection()!.selectAllChildren(other)
    fireEvent.click(screen.getAllByRole('button', { name: 'Fix a word' })[0])
    expect((screen.getByLabelText('What Sayso wrote') as HTMLInputElement).value).toBe('')
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByLabelText('What Sayso wrote')).toBeNull()
    expect(core.callsTo('save_settings')).toEqual([])
  })

  it('asks before deleting everything', async () => {
    const core = await start({ ...withModel, history })
    await open('History')
    fireEvent.click(screen.getByRole('button', { name: 'Delete all' }))
    expect(core.callsTo('clear_history')).toEqual([])
    fireEvent.click(screen.getByRole('button', { name: 'Keep' }))
    expect(screen.getByText('Call the dentist.')).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: 'Delete all' }))
    fireEvent.click(screen.getByRole('button', { name: 'Delete all 3' }))
    await waitFor(() => expect(core.callsTo('clear_history')).toHaveLength(1))
    expect(await screen.findByText(/Nothing here yet/)).toBeTruthy()
  })

  it('can be switched off', async () => {
    const core = await start(withModel)
    await open('History')
    fireEvent.click(screen.getByRole('switch', { name: /Keep history/ }))
    await waitFor(() => expect(lastSave(core)?.save_history).toBe(false))
  })
})

describe('settings', () => {
  it('saves each choice', async () => {
    const core = await start(withModel)
    await open('Settings')

    fireEvent.change(await screen.findByLabelText('Input device'), { target: { value: 'USB Microphone' } })
    await waitFor(() => expect(lastSave(core)?.input_device).toBe('USB Microphone'))
    fireEvent.change(screen.getByLabelText('Input device'), { target: { value: '' } })
    await waitFor(() => expect(lastSave(core)?.input_device).toBeNull())

    fireEvent.change(screen.getByLabelText('Deliver text by'), { target: { value: 'type' } })
    await waitFor(() => expect(lastSave(core)?.output).toBe('type'))

    fireEvent.click(screen.getByRole('switch', { name: /Add a space after each dictation/ }))
    await waitFor(() => expect(lastSave(core)?.trailing_space).toBe(false))

    fireEvent.click(screen.getByRole('switch', { name: /Transcribe what the computer is playing/ }))
    await waitFor(() => expect(lastSave(core)?.capture_enabled).toBe(true))

    fireEvent.click(screen.getByRole('switch', { name: /Open at login/ }))
    await waitFor(() => expect(lastSave(core)?.launch_at_login).toBe(true))
  })

  it('offers words while you speak only where there is an indicator to show them in', async () => {
    const core = await start(withModel)
    await open('Settings')
    const words = /Show words while you speak/
    fireEvent.click(await screen.findByRole('switch', { name: words }))
    await waitFor(() => expect(lastSave(core)?.show_words).toBe(true))
    fireEvent.click(screen.getByRole('switch', { name: /Show the listening indicator/ }))
    await waitFor(() => expect(screen.queryByRole('switch', { name: words })).toBeNull())
  })

  describe('shortcuts', () => {
    const card = (name: string): ReturnType<typeof within> => within(screen.getByRole('region', { name }))
    const record = async (name: string): Promise<void> => {
      fireEvent.click(card(name).getByRole('button', { name: /^(Set|Change) the shortcut/ }))
      await card(name).findByText(/^Press (keys|the new)/)
    }
    const recording = (): HTMLElement | null => screen.queryByRole('button', { name: /^Cancel recording/ })
    const inSettings = async (
      settings: Partial<Settings> = {},
      platform = 'Win32'
    ): Promise<Awaited<ReturnType<typeof start>>> => {
      vi.spyOn(navigator, 'platform', 'get').mockReturnValue(platform)
      const core = await start({ ...withModel, hasKey: true, settings: { model_id: 'fast', ...settings } })
      await open('Settings')
      return core
    }
    afterEach(() => void vi.restoreAllMocks())

    it('gives each of the four its own keys and mode', async () => {
      const core = await inSettings({ rewrite_enabled: true })
      const four = [
        ['Paste', 'shortcut', 'mode', 'F13'],
        ['Paste + rewrite', 'rewrite_shortcut', 'rewrite_mode', 'F14'],
        ['Type', 'typing_shortcut', 'typing_mode', 'F15'],
        ['Type + rewrite', 'typing_rewrite_shortcut', 'typing_rewrite_mode', 'F16']
      ] as const
      for (const [name, shortcut, , code] of four) {
        await record(name)
        fireEvent.keyDown(window, { code })
        await waitFor(() => expect(lastSave(core)?.[shortcut]).toBe(code))
        expect(await card(name).findByText(code)).toBeTruthy()
      }
      for (const [name, , mode] of four) {
        fireEvent.click(card(name).getByRole('radio', { name: 'Press on/off' }))
        await waitFor(() => expect(lastSave(core)?.[mode]).toBe('toggle'))
      }
      // Each change left the others alone.
      for (const [, shortcut, mode, code] of four) {
        expect(lastSave(core)?.[shortcut]).toBe(code)
        expect(lastSave(core)?.[mode]).toBe('toggle')
      }
    })

    it('waits for a whole combination', async () => {
      const core = await inSettings()
      await record('Paste')
      fireEvent.keyDown(window, { code: 'ControlLeft', ctrlKey: true })
      expect(core.callsTo('save_settings')).toEqual([])
      fireEvent.keyDown(window, { code: 'KeyD', ctrlKey: true, altKey: true })
      await waitFor(() => expect(lastSave(core)?.shortcut).toBe('Ctrl+Alt+KeyD'))
    })

    it('explains why a key cannot be used, and keeps waiting for another', async () => {
      const core = await inSettings()
      await record('Type')
      fireEvent.keyDown(window, { code: 'KeyC' }) // what a keypad fresh out of the box may send
      expect(await card('Type').findByText(/sends a plain C/)).toBeTruthy()
      expect(core.callsTo('save_settings')).toEqual([])
      fireEvent.keyDown(window, { code: 'F13' })
      await waitFor(() => expect(lastSave(core)?.typing_shortcut).toBe('F13'))
      expect(screen.queryByText(/sends a plain C/)).toBeNull()
    })

    it('takes a mouse button on Windows, but never the left or right one', async () => {
      const core = await inSettings()
      await record('Type')
      for (const button of [0, 2]) fireEvent.mouseUp(window, { button })
      expect(core.callsTo('save_settings')).toEqual([])
      fireEvent.mouseUp(window, { button: 4 })
      await waitFor(() => expect(lastSave(core)?.typing_shortcut).toBe('MouseForward'))
      expect(await card('Type').findByText('Mouse forward button')).toBeTruthy()
    })

    it('does not offer mouse buttons on other systems', async () => {
      const core = await inSettings({}, 'Linux x86_64')
      await record('Type')
      expect(card('Type').getByText('Press the new shortcut…')).toBeTruthy()
      fireEvent.mouseUp(window, { button: 4 })
      expect(core.callsTo('save_settings')).toEqual([])
    })

    it('frees the current shortcuts while recording, however it ends', async () => {
      const core = await inSettings()
      for (const cancel of [
        () => fireEvent.keyDown(window, { code: 'Escape' }),
        () => fireEvent.click(recording()!),
        () => fireEvent.blur(window),
        () => fireEvent.mouseDown(document.body, { button: 0 }),
        () => open('History')
      ]) {
        await record('Paste')
        expect(core.callsTo('pause_shortcuts').at(-1)).toEqual({ paused: true })
        await cancel()
        await waitFor(() => expect(core.callsTo('pause_shortcuts').at(-1)).toEqual({ paused: false }))
        expect(recording()).toBeNull()
      }
      expect(core.callsTo('save_settings')).toEqual([])
    })

    it('can be removed, except the main one', async () => {
      const core = await inSettings({ typing_shortcut: 'MouseBack' })
      expect(card('Paste').queryByRole('button', { name: /^Remove/ })).toBeNull()
      fireEvent.click(card('Type').getByRole('button', { name: /^Remove/ }))
      await waitFor(() => expect(lastSave(core)?.typing_shortcut).toBe(''))
      expect(await card('Type').findByText('Not set')).toBeTruthy()
    })

    it('sets and removes the ones for cancelling and writing again', async () => {
      const core = await inSettings()
      for (const [name, setting, code] of [
        ['Cancel', 'cancel_shortcut', 'F16'],
        ['Write the last one again', 'again_shortcut', 'F17']
      ] as const) {
        fireEvent.click(screen.getByRole('button', { name: `Set the shortcut: ${name}` }))
        await screen.findByText(/^Press keys/)
        fireEvent.keyDown(window, { code })
        await waitFor(() => expect(lastSave(core)?.[setting]).toBe(code))
        fireEvent.click(await screen.findByRole('button', { name: `Remove the shortcut: ${name}` }))
        await waitFor(() => expect(lastSave(core)?.[setting]).toBe(''))
      }
    })

    it('turns rewriting on from here, or leads to where the key is added', async () => {
      const core = await inSettings()
      fireEvent.click(await card('Type + rewrite').findByRole('button', { name: 'Turn on rewriting' }))
      await waitFor(() => expect(lastSave(core)?.rewrite_enabled).toBe(true))
      expect(await card('Type + rewrite').findByText('Not set')).toBeTruthy()

      cleanup()
      await start(withModel)
      await open('Settings')
      fireEvent.click(card('Paste + rewrite').getByRole('button', { name: 'Set up rewriting' }))
      expect(await screen.findByRole('heading', { level: 1, name: 'Rewrite' })).toBeTruthy()
    })

    it('locks keys to pressing while writing as you speak', async () => {
      const core = await inSettings({ rewrite_enabled: true, typing_shortcut: 'MouseBack' })
      fireEvent.change(screen.getByLabelText('When text is written'), { target: { value: 'live' } })
      await waitFor(() => expect(lastSave(core)?.timing).toBe('live'))
      const mode = (name: string, choice: string): HTMLInputElement =>
        card(name).getByRole('radio', { name: choice }) as HTMLInputElement
      await waitFor(() => expect(mode('Paste', 'Hold to talk').disabled).toBe(true))
      expect(mode('Paste', 'Press on/off').checked).toBe(true)
      // A held mouse button does not get in the way, and a rewrite is written at the end.
      expect(mode('Type', 'Hold to talk').disabled).toBe(false)
      expect(mode('Paste + rewrite', 'Hold to talk').disabled).toBe(false)
    })
  })

  it('tests the microphone and says what to do', async () => {
    const core = await start(withModel)
    await open('Settings')
    const test = async (says: RegExp): Promise<void> => {
      fireEvent.click(screen.getByRole('button', { name: 'Test the microphone' }))
      expect(screen.getByText(/^Say something/)).toBeTruthy()
      expect(await screen.findByText(says)).toBeTruthy()
    }
    await test(/hears you well/)
    core.microphone = { heard: 'quiet', missing: null }
    await test(/^Very quiet/)
    core.microphone = { heard: 'loud', missing: null }
    await test(/^Too loud/)
    core.microphone = { heard: 'silent', missing: 'USB Microphone' }
    await test(/^USB Microphone is not connected.*Nothing was heard/)
    core.microphone = 'No microphone found.'
    await test(/^No microphone found/)
    // Another microphone: the old result says nothing about it.
    fireEvent.change(screen.getByLabelText('Input device'), { target: { value: 'USB Microphone' } })
    await waitFor(() => expect(screen.queryByText(/^No microphone found/)).toBeNull())
  })

  it('only offers to restore the clipboard when pasting', async () => {
    await start({ ...withModel, settings: { model_id: 'fast', output: 'copy' } })
    await open('Settings')
    expect(screen.queryByRole('switch', { name: /Put my clipboard back/ })).toBeNull()
  })

  it('puts the old value back and says why when a change is refused', async () => {
    const core = await start(withModel)
    await open('Settings')
    core.failNextSave = 'Could not register Ctrl+Alt+KeyD. Another app may be using it.'
    const toggle = (): HTMLInputElement => screen.getAllByRole('radio', { name: 'Press on/off' })[0] as HTMLInputElement
    fireEvent.click(toggle())
    expect((await screen.findByRole('alert')).textContent).toContain('Another app may be using it.')
    // The error is shown without Electron's wrapper text.
    expect(screen.getByRole('alert').textContent).not.toContain('remote method')
    await waitFor(() => expect(toggle().checked).toBe(false))
  })
})

describe('transcripts', () => {
  const interview: Transcript = {
    id: 1000,
    title: 'Interview.mp3',
    model: 'fast',
    seconds: 65,
    lines: [
      { at: 0, until: 2, text: 'Welcome to the show.' },
      { at: 61, until: 63, text: 'Goodbye.' }
    ],
    complete: true,
    cost: 0
  }

  it('transcribes a file and shows the lines as they come', async () => {
    const core = await start(withModel)
    await open('Transcripts')
    expect(await screen.findByText('Nothing here yet.')).toBeTruthy()
    expect(screen.getByText(/Nothing is sent anywhere/)).toBeTruthy()

    core.chosen = 1000
    core.making = 1000
    core.transcripts = [{ ...interview, lines: [], complete: false, seconds: 0 }]
    fireEvent.click(screen.getByRole('button', { name: /Choose an audio or video file/ }))
    expect(await screen.findByRole('heading', { name: 'Interview.mp3' })).toBeTruthy()

    const heard = (index: number, seconds: number): void =>
      act(() => {
        core.transcripts[0].lines.push(interview.lines[index])
        core.emit('transcript-progress', { id: 1000, seconds, total: 130, line: interview.lines[index], index })
      })
    await waitFor(() => expect(core.callsTo('get_transcript').length).toBeGreaterThan(0))
    heard(0, 2)
    expect(await screen.findByText('Welcome to the show.')).toBeTruthy()
    heard(1, 65)
    expect(await screen.findByText('Goodbye.')).toBeTruthy()
    expect(screen.getAllByRole('listitem').filter((li) => li.closest('.transcript'))).toHaveLength(2)
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('50')
    act(() => core.emit('transcript-progress', { id: 7, seconds: 1, total: 1, line: interview.lines[0], index: 2 }))
    expect(screen.getAllByText('Welcome to the show.')).toHaveLength(1)

    fireEvent.click(screen.getByRole('button', { name: 'Stop' }))
    await waitFor(() => expect(core.callsTo('stop_transcript')).toHaveLength(1))
    core.making = null
    core.transcripts[0].note = 'You stopped this before the end.'
    act(() => core.emit('transcripts-changed', null))
    expect(await screen.findByText('You stopped this before the end.')).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: 'Copy the text' }))
    await waitFor(() => expect(core.callsTo('copy_text')).toEqual([{ text: 'Welcome to the show.\n\nGoodbye.' }]))
  })

  it('writes down both sides of a call, each in its place', async () => {
    const core = await start(withModel)
    await open('Transcripts')
    core.chosen = 1000
    core.making = 1000
    core.listening = true
    core.transcripts = [{ ...interview, title: 'Call', lines: [], complete: false, seconds: 0 }]
    fireEvent.click(await screen.findByRole('button', { name: 'Write down a call…' }))
    expect(await screen.findByText('Listening to the call.')).toBeTruthy()
    await waitFor(() => expect(core.callsTo('get_transcript').length).toBeGreaterThan(0))

    const theirs = { at: 4, until: 6, text: 'How are you?', who: 'others' as const }
    const yours = { at: 1, until: 3, text: 'Hello.', who: 'you' as const }
    const heard = (line: typeof theirs | typeof yours): void =>
      act(() => core.emit('transcript-progress', { id: 1000, seconds: 7, total: null, line, index: 0 }))
    heard(theirs)
    heard(yours) // said earlier, but written down later
    heard(yours) // told twice
    const list = screen.getByRole('list', { name: 'What was said' })
    expect([...list.querySelectorAll('p')].map((p) => p.textContent)).toEqual(['YouHello.', 'OthersHow are you?'])

    fireEvent.click(screen.getByRole('button', { name: 'End' }))
    await waitFor(() => expect(core.callsTo('stop_transcript')).toHaveLength(1))
    core.listening = false // the rest is still being written
    act(() => core.emit('transcripts-changed', null))
    expect(await screen.findByRole('button', { name: 'Stop' })).toBeTruthy()
    expect(screen.queryByText('Listening to the call.')).toBeNull()
  })

  it('catches up when a line was missed', async () => {
    const core = await start(withModel)
    core.transcripts = [{ ...interview, lines: [] }]
    core.making = 1000
    await open('Transcripts')
    fireEvent.click(await screen.findByRole('button', { name: 'Interview.mp3' }))
    await waitFor(() => expect(core.callsTo('get_transcript').length).toBeGreaterThan(0))
    core.transcripts = [interview]
    act(() =>
      core.emit('transcript-progress', { id: 1000, seconds: 63, total: null, line: interview.lines[1], index: 1 })
    )
    expect(await screen.findByText('Welcome to the show.')).toBeTruthy()
    expect(screen.getAllByText('Goodbye.')).toHaveLength(1)
  })

  it('says why a file cannot be used, and what a cloud model costs', async () => {
    const core = await start({
      settings: { model_id: 'maker/cloud' },
      models: [cloudModel('maker/cloud', 'Cloud Model')],
      hasKey: true
    })
    await open('Transcripts')
    expect(await screen.findByText(/sent to OpenRouter and on to Maker.*about \$0\.24 for an hour/)).toBeTruthy()
    const choose = screen.getByRole<HTMLButtonElement>('button', { name: /Choose an audio or video file/ })
    core.chosen = 'There is no sound in that file.'
    fireEvent.click(choose)
    expect(await screen.findByText('There is no sound in that file.')).toBeTruthy()
    core.chosen = null // changed their mind
    fireEvent.click(choose)
    await waitFor(() => expect(choose.disabled).toBe(false))
    expect(screen.getByRole('heading', { name: 'Transcripts' })).toBeTruthy()
  })

  it('needs a model, and deletes only when asked twice', async () => {
    const core = await start()
    core.transcripts = [interview]
    await open('Transcripts')
    expect(await screen.findByText(/Download a speech model first/)).toBeTruthy()
    expect(screen.getByRole<HTMLButtonElement>('button', { name: /Choose an audio/ }).disabled).toBe(true)
    fireEvent.click(await screen.findByRole('button', { name: 'Interview.mp3' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }))
    expect(core.callsTo('delete_transcript')).toHaveLength(0)
    fireEvent.click(screen.getByRole('button', { name: 'Delete this transcript' }))
    expect(await screen.findByText('Nothing here yet.')).toBeTruthy()
    expect(core.callsTo('delete_transcript')).toEqual([{ id: 1000 }])
  })
})

describe('rewrite', () => {
  it('stores the key without ever showing it, and removes it', async () => {
    const core = await start(withModel)
    await open('Rewrite')
    const field = (await screen.findByPlaceholderText('sk-or-…')) as HTMLInputElement
    expect(field.type).toBe('password')
    fireEvent.change(field, { target: { value: 'sk-or-secret-value' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save key' }))

    expect(await screen.findByRole('button', { name: 'Remove key' })).toBeTruthy()
    expect(core.callsTo('setRewriteKey')).toEqual(['sk-or-secret-value'])
    expect(document.body.innerHTML).not.toContain('sk-or-secret-value')
    // The key travels its own channel, never through a general engine request.
    expect(JSON.stringify(core.calls.filter((c) => c.method !== 'setRewriteKey'))).not.toContain('sk-or-secret-value')

    fireEvent.click(screen.getByRole('button', { name: 'Remove key' }))
    await waitFor(() => expect(core.callsTo('setRewriteKey')).toEqual(['sk-or-secret-value', '']))
    expect(await screen.findByRole('button', { name: 'Save key' })).toBeTruthy()
  })

  it('will not switch on without a key', async () => {
    const core = await start(withModel)
    await open('Rewrite')
    fireEvent.click(await screen.findByRole('switch', { name: /Turn on the rewrite shortcut/ }))
    expect((await screen.findByRole('alert')).textContent).toContain('API key first')
    expect(core.callsTo('save_settings')).toEqual([])
  })

  it('switches on with a key, and saves the model and instructions', async () => {
    const core = await start({ ...withModel, hasKey: true })
    await open('Rewrite')
    await screen.findByRole('button', { name: 'Remove key' })
    fireEvent.click(screen.getByRole('switch', { name: /Turn on the rewrite shortcut/ }))
    await waitFor(() => expect(lastSave(core)?.rewrite_enabled).toBe(true))

    const modelField = screen.getByLabelText('Rewrite model')
    fireEvent.change(modelField, { target: { value: 'openai/gpt-6-luna' } })
    fireEvent.blur(modelField)
    await waitFor(() => expect(lastSave(core)?.rewrite_model).toBe('openai/gpt-6-luna'))

    fireEvent.change(screen.getByLabelText('Style'), { target: { value: 'email' } })
    await waitFor(() => expect(lastSave(core)?.rewrite_style).toBe('email'))
    expect(await screen.findByText(/Enter could send your message/)).toBeTruthy()

    const instructions = screen.getByLabelText(/Instructions/)
    fireEvent.change(instructions, { target: { value: 'Use British spelling.' } })
    fireEvent.blur(instructions)
    await waitFor(() => expect(lastSave(core)?.rewrite_prompt).toBe('Use British spelling.'))

    fireEvent.click(screen.getByRole('button', { name: 'Restore the default instructions' }))
    await waitFor(() => expect(lastSave(core)?.rewrite_prompt).toBe('Fix typos.'))
  })

  it('tries a rewrite on typed text', async () => {
    const core = await start({ ...withModel, hasKey: true })
    await open('Rewrite')
    await screen.findByRole('button', { name: 'Remove key' })
    fireEvent.change(screen.getByLabelText('Text to rewrite'), { target: { value: 'so um hello' } })
    fireEvent.click(screen.getByRole('button', { name: 'Rewrite this' }))
    expect(await screen.findByText('A tidied sentence.')).toBeTruthy()
    expect(core.callsTo('rewrite_text')).toEqual([{ text: 'so um hello' }])
  })
})

describe('updates', () => {
  it('offers to restart when an update has downloaded', async () => {
    const core = await start(withModel)
    act(() => core.emit('update', { state: 'downloading', version: '9.9.10' }))
    expect(screen.getByText('Downloading version 9.9.10…')).toBeTruthy()
    act(() => core.emit('update', { state: 'ready', version: '9.9.10' }))
    fireEvent.click(screen.getByRole('button', { name: 'Restart to update' }))
    expect(core.installedUpdate).toBe(1)
  })

  it('links to the download where the app cannot update itself', async () => {
    const core = await start(withModel)
    act(() => core.emit('update', { state: 'available', version: '9.9.10' }))
    fireEvent.click(screen.getByRole('button', { name: 'Get the update' }))
    expect(core.opened).toEqual(['https://github.com/gustavorubim/sayso/releases/latest'])
  })

  it('checks on demand from the sidebar', async () => {
    const core = await start(withModel)
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }))
    expect(await screen.findByText('You have the latest version.')).toBeTruthy()

    core.update = { state: 'ready', version: '9.9.10' }
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }))
    expect(await screen.findByRole('button', { name: 'Restart to update' })).toBeTruthy()
  })

  it('shows nothing when there is no update', async () => {
    await start(withModel)
    expect(screen.queryByRole('status')).toBeNull()
  })
})

describe('when something breaks', () => {
  it('a screen that fails to draw does not blank the window', () => {
    const Broken = (): React.JSX.Element => {
      throw new Error('boom in a screen')
    }
    const silence = vi.spyOn(console, 'error').mockImplementation(() => {})
    render(
      <PageBoundary>
        <Broken />
      </PageBoundary>
    )
    silence.mockRestore()
    expect(screen.getByRole('alert').textContent).toContain('This screen could not be shown')
    expect(screen.getByRole('alert').textContent).toContain('boom in a screen')
  })

  it('reloads after the engine restarts', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      const core = await start(withModel)
      const before = core.callsTo('get_settings').length
      act(() => core.emit('core-exit', 'The speech engine stopped unexpectedly (code 101).'))
      expect(screen.getByRole('alert').textContent).toContain('stopped unexpectedly')
      await act(async () => {
        await vi.advanceTimersByTimeAsync(2500)
      })
      expect(core.callsTo('get_settings').length).toBeGreaterThan(before)
    } finally {
      vi.useRealTimers()
    }
  })
})
