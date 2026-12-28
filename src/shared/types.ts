// Types shared by the Electron main process, the preload script and the UI.
// They mirror the JSON the Rust core sends (see core/src).

export interface Replacement {
  from: string
  to: string
}

export interface Settings {
  /** Keys (`Ctrl+Shift+Space`) or, on Windows, a mouse button (`MouseBack`), like every shortcut here. */
  shortcut: string
  mode: 'hold' | 'toggle'
  /** Dictates, then types the text key by key. Empty when not set. */
  typing_shortcut: string
  typing_mode: 'hold' | 'toggle'
  model_id: string | null
  language: string
  input_device: string | null
  output: 'paste' | 'type' | 'copy'
  restore_clipboard: boolean
  show_overlay: boolean
  /** Show words in the indicator while they are spoken. */
  show_words: boolean
  launch_at_login: boolean
  remove_fillers: boolean
  voice_commands: boolean
  trailing_space: boolean
  save_history: boolean
  replacements: Replacement[]
  /** `after`: write when the recording stops. `live`: write at each pause while speaking. */
  timing: 'after' | 'live'
  rewrite_enabled: boolean
  /** Empty when not set. */
  rewrite_shortcut: string
  rewrite_mode: 'hold' | 'toggle'
  /** Empty when not set. */
  typing_rewrite_shortcut: string
  typing_rewrite_mode: 'hold' | 'toggle'
  rewrite_model: string
  rewrite_prompt: string
  /** What the result should look like, on top of the instructions. */
  rewrite_style: 'plain' | 'email' | 'chat' | 'notes'
  capture_enabled: boolean
  capture_shortcut: string
  /** Throws away the dictation being recorded or written. Empty when not set. */
  cancel_shortcut: string
  /** Writes the last dictation once more. Empty when not set. */
  again_shortcut: string
}

export interface ModelInfo {
  id: string
  name: string
  family: string
  repo: string
  source: string
  description: string
  languages: string
  language_choices: string[]
  auto_language: boolean
  size_bytes: number
  recommended: boolean
  /** For a cloud model: whether there is an OpenRouter key to use it with. */
  installed: boolean
  downloading: boolean
  /** Runs in the cloud, through OpenRouter, instead of on this computer. */
  cloud: boolean
  /** Cloud models only. */
  maker: string | null
  /** Cloud models only: word error rate in percent. Lower is better. */
  error_rate: number | null
  /** Cloud models only: roughly what an hour of speech costs, in US dollars. */
  dollars_per_hour: number | null
}

export interface HistoryItem {
  id: number
  text: string
  model: string
  duration_ms: number
  words: number
  rewritten: boolean
  /** What the cloud charged for it, in US dollars. Absent when it stayed on this computer. */
  cost?: number
}

/** What the cloud cost in one hour (or, for `session`, since Sayso started). */
export interface SpendingHour {
  /** Hours since the Unix epoch, UTC. */
  hour: number
  /** US dollars for cloud transcription. */
  transcribe: number
  /** US dollars for rewriting. */
  rewrite: number
  /** Seconds of audio sent to the cloud. */
  seconds: number
  requests: number
}

export interface Spending {
  session: SpendingHour
  /** Oldest first. */
  hours: SpendingHour[]
}

/** What the OpenRouter account has spent, across every app using the key. UTC days and weeks. */
export interface AccountUsage {
  daily: number
  weekly: number
  monthly: number
  total: number
  limit_remaining: number | null
}

export type Phase = 'idle' | 'recording' | 'transcribing' | 'rewriting' | 'done' | 'error'

export interface Status {
  phase: Phase
  message?: string
  /** How many dictations are finished but not written yet. Absent when there are none. */
  waiting?: number
}

/** What somebody said that did not reach the cursor. */
export interface Unwritten {
  /** Transcribed, but not written. Can be empty. */
  text: string
  /** Seconds of audio that could not be transcribed and can be tried again. */
  seconds: number
}

/** Things that need the person's attention, by what they are about (`settings`, `shortcut-0`…). */
export type Problems = Record<string, string>

export interface DownloadProgress {
  id: string
  downloaded: number
  total: number
  done: boolean
  error: string | null
}

export interface UpdateState {
  /**
   * `none`: up to date (or not checked). `available`: a newer version exists but must be
   * downloaded by hand. `downloading`: fetching it. `ready`: downloaded, restart to install.
   * `error`: the check or download failed.
   */
  state: 'none' | 'available' | 'downloading' | 'ready' | 'error'
  version?: string
  message?: string
}

export interface CoreEvents {
  update: UpdateState
  status: Status
  level: number
  /** The words heard so far, for the indicator only. They may still change. */
  words: string
  'download-progress': DownloadProgress
  'settings-changed': Settings
  'history-changed': null
  'spending-changed': null
  'problems-changed': Problems
  'unwritten-changed': null
  'transcripts-changed': null
  'transcript-progress': TranscriptProgress
  engine: 'loading' | 'ready' | 'failed'
  'core-exit': string
}

export interface TranscriptLine {
  /** When it was said, in seconds from the start. */
  at: number
  until: number
  text: string
  /** In a call: you at the microphone, or the others, who come out of the speakers. */
  who?: 'you' | 'others'
}

export interface Transcript {
  /** Milliseconds since the Unix epoch; doubles as the date. */
  id: number
  title: string
  model: string
  seconds: number
  lines: TranscriptLine[]
  /** Whether it was heard to the end. */
  complete: boolean
  note?: string
  cost: number
}

export interface TranscriptSummary {
  id: number
  title: string
  model: string
  seconds: number
  words: number
  complete: boolean
  running: boolean
  /** A call that is being listened to right now. */
  listening: boolean
  note: string | null
  cost: number
}

export interface TranscriptProgress {
  id: number
  seconds: number
  total: number | null
  /** A new line, and which one it is. */
  line?: TranscriptLine
  index?: number
}

export interface MicrophoneTest {
  /** How well speech came through. `loud`: so loud that it is distorted. */
  heard: 'good' | 'quiet' | 'loud' | 'silent'
  /** The chosen microphone, if it was not there and the default one was tested instead. */
  missing: string | null
}

export interface CoreMethods {
  get_settings: { params: void; result: Settings }
  save_settings: { params: Settings; result: Settings }
  /** Lets go of every shortcut while a new one is being recorded, or takes them back. */
  pause_shortcuts: { params: { paused: boolean }; result: null }
  get_status: { params: void; result: Status }
  get_problems: { params: void; result: Problems }
  get_unwritten: { params: void; result: Unwritten | null }
  /** Transcribes the audio that failed. Answers with what is there afterwards. */
  retry_unwritten: { params: void; result: Unwritten | null }
  discard_unwritten: { params: void; result: null }
  list_models: { params: void; result: ModelInfo[] }
  download_model: { params: { id: string }; result: null }
  cancel_download: { params: { id: string }; result: null }
  delete_model: { params: { id: string }; result: null }
  list_input_devices: { params: void; result: string[] }
  /** Listens for a few seconds. Neither sound nor words come back, only how loud it was. */
  test_microphone: { params: void; result: MicrophoneTest }
  get_history: { params: void; result: HistoryItem[] }
  delete_history_item: { params: { id: number }; result: null }
  clear_history: { params: void; result: null }
  get_default_settings: { params: void; result: Settings }
  list_rewrite_models: { params: void; result: string[] }
  rewrite_text: { params: { text: string }; result: string }
  toggle_recording: { params: void; result: null }
  toggle_capture: { params: void; result: null }
  list_transcripts: { params: void; result: TranscriptSummary[] }
  get_transcript: { params: { id: number }; result: Transcript }
  delete_transcript: { params: { id: number }; result: null }
  /** Stops the one being made. What there is of it stays. */
  stop_transcript: { params: void; result: null }
  start_file_transcript: { params: { path: string }; result: number }
  start_call_transcript: { params: void; result: number }
  copy_text: { params: { text: string }; result: null }
  get_spending: { params: void; result: Spending }
  get_account_usage: { params: void; result: AccountUsage }
}

export interface AppInfo {
  version: string
  platform: string
}

export interface SttApi {
  call<M extends keyof CoreMethods>(
    method: M,
    ...params: CoreMethods[M]['params'] extends void ? [] : [CoreMethods[M]['params']]
  ): Promise<CoreMethods[M]['result']>
  on<E extends keyof CoreEvents>(event: E, listener: (payload: CoreEvents[E]) => void): () => void
  info(): Promise<AppInfo>
  /** The last known update state, without contacting the server. */
  updateState(): Promise<UpdateState>
  checkForUpdates(): Promise<UpdateState>
  /** Quits, installs the downloaded update, and reopens the app. */
  installUpdate(): void
  /** Whether an OpenRouter API key is stored. The key itself is never exposed to the interface. */
  hasRewriteKey(): Promise<boolean>
  /** Stores the OpenRouter API key, or removes it when empty. */
  setRewriteKey(key: string): Promise<{ persisted: boolean }>
  /** Asks which audio file to transcribe and starts. Answers with the transcript's id, or null. */
  transcribeFile(): Promise<number | null>
  /** Asks whether to listen to a call and starts. Answers with the transcript's id, or null. */
  transcribeCall(): Promise<number | null>
  openExternal(url: string): void
  /** Opens the folder with the log file. */
  showLog(): void
}
