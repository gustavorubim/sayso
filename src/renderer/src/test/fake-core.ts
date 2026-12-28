// A stand-in for the engine, for interface tests. It keeps settings, models and history in
// memory, answers the same requests the real core does, and records every call so a test can
// assert on what the interface asked for.
import type {
  AccountUsage,
  CoreEvents,
  HistoryItem,
  ModelInfo,
  MicrophoneTest,
  Problems,
  Settings,
  Spending,
  SttApi,
  Transcript,
  Unwritten,
  UpdateState
} from '../../../shared/types'

export const DEFAULT_SETTINGS: Settings = {
  shortcut: 'Ctrl+Shift+Space',
  mode: 'hold',
  typing_shortcut: '',
  typing_mode: 'hold',
  model_id: null,
  language: 'auto',
  input_device: null,
  output: 'paste',
  restore_clipboard: true,
  show_overlay: true,
  show_words: false,
  launch_at_login: false,
  remove_fillers: false,
  voice_commands: true,
  trailing_space: true,
  save_history: true,
  replacements: [],
  timing: 'after',
  rewrite_enabled: false,
  rewrite_shortcut: 'Ctrl+Shift+Alt+Space',
  rewrite_mode: 'hold',
  typing_rewrite_shortcut: '',
  typing_rewrite_mode: 'hold',
  rewrite_model: 'anthropic/claude-haiku-5.5',
  rewrite_prompt: 'Fix typos.',
  rewrite_style: 'plain',
  capture_enabled: false,
  capture_shortcut: 'Ctrl+Shift+Alt+KeyH',
  cancel_shortcut: '',
  again_shortcut: ''
}

export function model(id: string, name: string, extra: Partial<ModelInfo> = {}): ModelInfo {
  return {
    id,
    name,
    family: 'Test',
    repo: `test/${id}`,
    source: `source/${id}`,
    description: `${name} description.`,
    languages: 'English',
    language_choices: [],
    auto_language: false,
    size_bytes: 300_000_000,
    recommended: false,
    installed: false,
    downloading: false,
    cloud: false,
    maker: null,
    error_rate: null,
    dollars_per_hour: null,
    ...extra
  }
}

/** A cloud model, usable when `installed` (there is a key). */
export function cloudModel(id: string, name: string, extra: Partial<ModelInfo> = {}): ModelInfo {
  return model(id, name, {
    family: 'Maker',
    repo: '',
    source: id,
    languages: 'Many languages, detected automatically',
    language_choices: ['en', 'pt'],
    auto_language: true,
    size_bytes: 0,
    cloud: true,
    maker: 'Maker',
    error_rate: 2.1,
    dollars_per_hour: 0.24,
    ...extra
  })
}

export const NO_SPENDING: Spending = {
  session: { hour: 0, transcribe: 0, rewrite: 0, seconds: 0, requests: 0 },
  hours: []
}

export interface Call {
  method: string
  params: unknown
}

export interface FakeCore {
  api: SttApi
  calls: Call[]
  settings: Settings
  models: ModelInfo[]
  history: HistoryItem[]
  hasKey: boolean
  spending: Spending
  /** What `get_account_usage` answers, or the error it fails with. */
  account: AccountUsage | string
  update: UpdateState
  problems: Problems
  unwritten: Unwritten | null
  /** What the microphone test finds, or the error it fails with. */
  microphone: MicrophoneTest | string
  /** What trying again answers, or the error it fails with. */
  retry: Unwritten | string | null
  transcripts: Transcript[]
  /** Whether the transcript that is being made is a call that still goes on. */
  listening: boolean
  /** The transcript that is being made. */
  making: number | null
  /** What choosing a file answers, or the error it fails with. */
  chosen: number | string | null
  shownLog: number
  /** Makes the next `save_settings` fail with this message. */
  failNextSave: string | null
  opened: string[]
  installedUpdate: number
  /** Sends an event to the interface, as the engine would. */
  emit<E extends keyof CoreEvents>(event: E, payload: CoreEvents[E]): void
  /** The parameters of every call to `method`, in order. */
  callsTo(method: string): unknown[]
}

/** What a test may preset. Settings are merged over the defaults. */
export interface Initial {
  settings?: Partial<Settings>
  models?: readonly ModelInfo[]
  history?: readonly HistoryItem[]
  hasKey?: boolean
  spending?: Spending
  problems?: Problems
  unwritten?: Unwritten
}

export function fakeCore(initial: Initial = {}): FakeCore {
  const listeners = new Map<string, Set<(payload: never) => void>>()
  const core: FakeCore = {
    calls: [],
    settings: { ...DEFAULT_SETTINGS, ...initial.settings },
    // As in the engine, a cloud model is usable exactly when there is a key.
    models: initial.models
      ? initial.models.map((m) => (m.cloud ? { ...m, installed: initial.hasKey ?? false } : m))
      : [
          model('fast', 'Fast Model', { recommended: true }),
          model('big', 'Big Model', { size_bytes: 1_040_000_000, language_choices: ['en', 'pt'], auto_language: true })
        ],
    history: initial.history ? [...initial.history] : [],
    hasKey: initial.hasKey ?? false,
    spending: initial.spending ?? NO_SPENDING,
    account: { daily: 0.5, weekly: 1.25, monthly: 3, total: 10, limit_remaining: null },
    update: { state: 'none' },
    problems: initial.problems ?? {},
    unwritten: initial.unwritten ?? null,
    microphone: { heard: 'good', missing: null },
    retry: null,
    transcripts: [],
    listening: false,
    making: null,
    chosen: null,
    shownLog: 0,
    failNextSave: null,
    opened: [],
    installedUpdate: 0,
    emit(event, payload) {
      for (const listener of listeners.get(event) ?? []) (listener as (p: unknown) => void)(payload)
    },
    callsTo(method) {
      return core.calls.filter((c) => c.method === method).map((c) => c.params)
    },
    api: {
      call: (async (method: string, params?: unknown) => {
        core.calls.push({ method, params })
        switch (method) {
          case 'get_settings':
          case 'get_default_settings':
            return method === 'get_settings' ? core.settings : DEFAULT_SETTINGS
          case 'save_settings':
            if (core.failNextSave) {
              const message = core.failNextSave
              core.failNextSave = null
              throw new Error(`Error invoking remote method 'core:call': Error: ${message}`)
            }
            core.settings = params as Settings
            return core.settings
          case 'get_status':
            return { phase: 'idle' }
          case 'get_problems':
            return core.problems
          case 'get_unwritten':
            return core.unwritten
          case 'retry_unwritten':
            if (typeof core.retry === 'string') throw new Error(core.retry)
            core.unwritten = core.retry
            core.emit('unwritten-changed', null)
            return core.unwritten
          case 'list_transcripts':
            return core.transcripts.map(({ lines, note, ...t }) => ({
              ...t,
              note: note ?? null,
              running: t.id === core.making,
              listening: t.id === core.making && core.listening,
              words: lines.flatMap((l) => l.text.split(' ')).length
            }))
          case 'get_transcript':
            return structuredClone(core.transcripts.find((t) => t.id === (params as { id: number }).id))
          case 'delete_transcript':
            core.transcripts = core.transcripts.filter((t) => t.id !== (params as { id: number }).id)
            core.emit('transcripts-changed', null)
            return null
          case 'discard_unwritten':
            core.unwritten = null
            core.emit('unwritten-changed', null)
            return null
          case 'list_models':
            return core.models
          case 'download_model': {
            const { id } = params as { id: string }
            core.models = core.models.map((m) => (m.id === id ? { ...m, downloading: true } : m))
            return null
          }
          case 'delete_model': {
            const { id } = params as { id: string }
            core.models = core.models.map((m) => (m.id === id ? { ...m, installed: false } : m))
            return null
          }
          case 'list_input_devices':
            return ['Built-in Microphone', 'USB Microphone']
          case 'test_microphone':
            if (typeof core.microphone === 'string') throw new Error(core.microphone)
            return core.microphone
          case 'get_history':
            return core.history
          case 'delete_history_item': {
            const { id } = params as { id: number }
            core.history = core.history.filter((h) => h.id !== id)
            core.emit('history-changed', null)
            return null
          }
          case 'clear_history':
            core.history = []
            core.emit('history-changed', null)
            return null
          case 'list_rewrite_models':
            return ['anthropic/claude-haiku-5.5', 'openai/gpt-6-luna']
          case 'rewrite_text':
            return 'A tidied sentence.'
          case 'get_spending':
            return core.spending
          case 'get_account_usage':
            if (typeof core.account === 'string') throw new Error(core.account)
            return core.account
          default:
            return null
        }
      }) as SttApi['call'],
      on: ((event: string, listener: (payload: never) => void) => {
        if (!listeners.has(event)) listeners.set(event, new Set())
        listeners.get(event)!.add(listener)
        return () => listeners.get(event)!.delete(listener)
      }) as SttApi['on'],
      info: async () => ({ version: '9.9.9', platform: 'win32' }),
      updateState: async () => core.update,
      checkForUpdates: async () => core.update,
      installUpdate: () => {
        core.installedUpdate += 1
      },
      hasRewriteKey: async () => core.hasKey,
      setRewriteKey: async (key: string) => {
        core.calls.push({ method: 'setRewriteKey', params: key })
        core.hasKey = key.trim().length > 0
        core.models = core.models.map((m) => (m.cloud ? { ...m, installed: core.hasKey } : m))
        return { persisted: true }
      },
      transcribeCall: async () => {
        if (typeof core.chosen === 'string') throw new Error(core.chosen)
        return core.chosen
      },
      transcribeFile: async () => {
        if (typeof core.chosen === 'string') throw new Error(core.chosen)
        return core.chosen
      },
      openExternal: (url: string) => {
        core.opened.push(url)
      },
      showLog: () => {
        core.shownLog += 1
      }
    }
  }
  return core
}

/** Marks a model as downloaded and tells the interface the download finished. */
export function finishDownload(core: FakeCore, id: string): void {
  core.models = core.models.map((m) => (m.id === id ? { ...m, installed: true, downloading: false } : m))
  core.emit('download-progress', { id, downloaded: 1, total: 1, done: true, error: null })
}
