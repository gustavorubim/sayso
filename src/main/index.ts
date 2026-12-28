import { existsSync, mkdirSync, renameSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import {
  BrowserWindow,
  type IpcMainEvent,
  type IpcMainInvokeEvent,
  Menu,
  Notification,
  Tray,
  app,
  dialog,
  ipcMain,
  nativeImage,
  screen,
  session,
  shell
} from 'electron'
import trayIconPath from '../../resources/tray.png?asset'
import appIconPath from '../../resources/icon.png?asset'
import type { AppInfo, Problems, Settings, Status, TranscriptSummary } from '../shared/types'
import { Core } from './core'
import { logFile, startLog } from './log'
import { loadKey, saveKey } from './secrets'
import { SMOKE_TEST, runSmokeTest } from './smoke'
import { checkForUpdates, getUpdateState, installUpdate, startUpdates } from './updates'

const OVERLAY_WIDTH = 380
const OVERLAY_HEIGHT = 100

const core = new Core()
let mainWindow: BrowserWindow | null = null
let overlay: BrowserWindow | null = null
let tray: Tray | null = null
let quitting = false
let settings: Settings | null = null
let overlayTimer: NodeJS.Timeout | null = null
let phase: Status['phase'] = 'idle'
let problems: Problems = {}
/** Whether a call is being listened to right now. */
let inCall = false
/** Whether the main window has had its chance to open. Until then nothing counts as unseen. */
let opened = false

const startHidden = process.argv.includes('--hidden')

// Where the app's own pages live. Anything else is not allowed to load in a window or to
// call into the main process.
const devUrl = !app.isPackaged ? process.env['ELECTRON_RENDERER_URL'] : undefined
const APP_ORIGIN = devUrl ? `${devUrl}/` : pathToFileURL(join(__dirname, '../renderer/')).href

function isAppPage(url: string | undefined): boolean {
  return typeof url === 'string' && url.startsWith(APP_ORIGIN)
}

/** Refuses IPC that does not come from one of the app's own pages. */
function fromApp(event: IpcMainEvent | IpcMainInvokeEvent): boolean {
  return isAppPage(event.senderFrame?.url)
}

// The only core methods the interface may call. Everything else the core can do (start a
// recording, read a file from disk, receive the API key) is reachable from the main process
// only, so a page that somehow ran foreign script could not use it.
/** What the engine can take the sound out of (core/src/decode.rs). */
const MEDIA_FILES = 'mp3 m4a m4b aac wav flac ogg oga aif aiff caf mp4 m4v mov mkv webm'.split(' ')

const RENDERER_METHODS = new Set([
  'get_settings',
  'save_settings',
  'get_default_settings',
  'pause_shortcuts',
  'get_status',
  'get_problems',
  'get_unwritten',
  'retry_unwritten',
  'discard_unwritten',
  'list_models',
  'download_model',
  'cancel_download',
  'delete_model',
  'list_input_devices',
  'test_microphone',
  'get_history',
  'delete_history_item',
  'list_transcripts',
  'get_transcript',
  'delete_transcript',
  'stop_transcript',
  'clear_history',
  'copy_text',
  'list_rewrite_models',
  'get_spending',
  'get_account_usage',
  'rewrite_text'
])

function loadPage(win: BrowserWindow, page: 'index' | 'overlay'): void {
  const devUrl = process.env['ELECTRON_RENDERER_URL']
  if (!app.isPackaged && devUrl) void win.loadURL(`${devUrl}/${page}.html`)
  else void win.loadFile(join(__dirname, `../renderer/${page}.html`))
}

const webPreferences = {
  preload: join(__dirname, '../preload/index.js'),
  contextIsolation: true,
  nodeIntegration: false,
  sandbox: true
}

function createMainWindow(): BrowserWindow {
  const win = new BrowserWindow({
    width: 1000,
    height: 700,
    minWidth: 760,
    minHeight: 520,
    show: false,
    title: 'Sayso',
    icon: appIconPath,
    autoHideMenuBar: true,
    backgroundColor: '#fff6ea',
    webPreferences
  })
  win.once('ready-to-show', () => {
    if (!startHidden && !SMOKE_TEST) win.show()
    opened = true
  })
  // Closing the window keeps the app listening in the tray.
  win.on('close', (event) => {
    if (!quitting) {
      event.preventDefault()
      win.hide()
    }
  })
  loadPage(win, 'index')
  return win
}

function createOverlay(): BrowserWindow {
  const win = new BrowserWindow({
    width: OVERLAY_WIDTH,
    height: OVERLAY_HEIGHT,
    show: false,
    frame: false,
    transparent: true,
    resizable: false,
    movable: false,
    focusable: false,
    skipTaskbar: true,
    alwaysOnTop: true,
    hasShadow: false,
    webPreferences
  })
  win.setAlwaysOnTop(true, 'screen-saver')
  win.setIgnoreMouseEvents(true)
  win.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true })
  loadPage(win, 'overlay')
  return win
}

function showMainWindow(): void {
  if (!mainWindow) return
  if (mainWindow.isMinimized()) mainWindow.restore()
  mainWindow.show()
  mainWindow.focus()
}

function showOverlay(): void {
  if (!overlay) return
  // Bottom centre of the display the pointer is on.
  const display = screen.getDisplayNearestPoint(screen.getCursorScreenPoint())
  const { x, y, width, height } = display.workArea
  overlay.setBounds({
    x: Math.round(x + (width - OVERLAY_WIDTH) / 2),
    y: Math.round(y + height - OVERLAY_HEIGHT - 42),
    width: OVERLAY_WIDTH,
    height: OVERLAY_HEIGHT
  })
  overlay.showInactive()
}

function hideOverlayAfter(ms: number): void {
  if (overlayTimer) clearTimeout(overlayTimer)
  overlayTimer = setTimeout(() => overlay?.hide(), ms)
}

function onStatus(status: Status): void {
  phase = status.phase
  if (overlayTimer) clearTimeout(overlayTimer)
  const wanted = settings?.show_overlay !== false
  switch (status.phase) {
    case 'recording':
    case 'transcribing':
    case 'rewriting':
      // A message here means a shortcut was pressed too early, which would otherwise go unseen.
      if (wanted || status.message) showOverlay()
      break
    case 'done':
      hideOverlayAfter(wanted ? 700 : 0)
      break
    case 'error':
      // Errors are always shown: otherwise a failed dictation looks like nothing happened.
      showOverlay()
      // Long enough to read it.
      hideOverlayAfter(Math.min(9000, Math.max(3200, (status.message?.length ?? 0) * 60)))
      break
    default:
      overlay?.hide()
  }
  updateTooltip()
}

function applySettings(next: Settings): void {
  const loginChanged = settings?.launch_at_login !== next.launch_at_login
  settings = next
  if (loginChanged && app.isPackaged && process.platform !== 'linux') {
    app.setLoginItemSettings({ openAtLogin: next.launch_at_login, args: ['--hidden'] })
  }
}

/** An engine that dies in the middle of a dictation never says how it ended. */
function onCoreExit(): void {
  if (phase !== 'recording' && phase !== 'transcribing' && phase !== 'rewriting') return
  const status: Status = { phase: 'error', message: 'Sayso had to restart. Please say that again.' }
  onStatus(status)
  broadcast('status', status)
}

/** Says what needs attention when nobody would see it in the window. */
function onProblems(next: Problems): void {
  const fresh = Object.entries(next).filter(([about, text]) => problems[about] !== text)
  problems = next
  const unseen = startHidden || opened ? !mainWindow?.isVisible() : false
  if (fresh.length === 0 || !unseen || SMOKE_TEST || !Notification.isSupported()) return
  const notification = new Notification({
    title: 'Sayso needs your attention',
    body: fresh.map(([, text]) => text).join(' '),
    icon: appIconPath
  })
  notification.on('click', showMainWindow)
  notification.show()
}

function broadcast(event: string, payload: unknown): void {
  for (const win of BrowserWindow.getAllWindows()) {
    if (!win.isDestroyed()) win.webContents.send('core:event', event, payload)
  }
}

function openExternal(url: string): void {
  try {
    const { protocol, hostname } = new URL(url)
    if (protocol === 'https:' && ['huggingface.co', 'github.com', 'openrouter.ai'].includes(hostname)) {
      void shell.openExternal(url)
    }
  } catch {
    // not a URL: ignore
  }
}

function trayMenu(): Menu {
  return Menu.buildFromTemplate([
    { label: 'Open Sayso', click: showMainWindow },
    { label: 'Start or stop dictation', click: () => void core.call('toggle_recording').catch(() => {}) },
    {
      label: 'Start or stop transcribing computer audio',
      click: () => void core.call('toggle_capture').catch(() => {})
    },
    inCall
      ? { label: 'End the call transcript', click: () => void core.call('stop_transcript').catch(() => {}) }
      : { label: 'Write down a call…', click: () => void transcribeCall().catch(showProblem) },
    { type: 'separator' },
    {
      label: 'Quit',
      click: () => {
        quitting = true
        app.quit()
      }
    }
  ])
}

function showProblem(err: unknown): void {
  void dialog.showMessageBox({ type: 'error', message: err instanceof Error ? err.message : String(err) })
}

/** The one way to start listening to a call: a person says yes to a question of the system's. */
async function transcribeCall(): Promise<number | null> {
  const question = {
    type: 'question' as const,
    message: 'Write down a call?',
    detail:
      'Sayso listens to your microphone and to everything your computer plays, until you end it. ' +
      'Only the words are kept, not the sound.\n\nTell the others first. In many places the law says so.',
    buttons: ['Start listening', 'Cancel'],
    defaultId: 0,
    cancelId: 1,
    noLink: true
  }
  const { response } = await (mainWindow?.isVisible()
    ? dialog.showMessageBox(mainWindow, question)
    : dialog.showMessageBox(question))
  return response === 0 ? core.call('start_call_transcript') : null
}

/** While a call is listened to, the tray says so and can end it. */
async function noticeCall(): Promise<void> {
  const transcripts = await core.call<TranscriptSummary[]>('list_transcripts').catch(() => [])
  const listening = transcripts.some((t) => t.listening)
  if (listening === inCall) return
  inCall = listening
  tray?.setContextMenu(trayMenu())
  updateTooltip()
}

function updateTooltip(): void {
  tray?.setToolTip(
    phase === 'recording'
      ? 'Sayso — listening'
      : phase === 'transcribing' || phase === 'rewriting'
        ? 'Sayso — writing'
        : inCall
          ? 'Sayso — writing down a call'
          : 'Sayso'
  )
}

function createTray(): Tray {
  let image = nativeImage.createFromPath(trayIconPath)
  if (image.isEmpty()) console.error(`tray icon could not be loaded from ${trayIconPath}`)
  if (process.platform === 'darwin') image = image.resize({ width: 18, height: 18 })
  const t = new Tray(image)
  t.setToolTip('Sayso')
  t.setContextMenu(trayMenu())
  t.on('click', showMainWindow)
  return t
}

// Development runs get their own data folder, and with it their own single-instance lock,
// so `npm run dev` works while the installed app is running. (Both want the same global
// shortcut; whichever started second reports that it is taken.)
if (SMOKE_TEST && process.env['SAYSO_USER_DATA']) {
  // CI's self-check runs against a throwaway folder, never a real user's data.
  app.setPath('userData', process.env['SAYSO_USER_DATA'])
} else if (!app.isPackaged) {
  app.setPath('userData', `${app.getPath('userData')}-dev`)
}

// Sayso was first released as "Shortcut to Text". Carry settings, history and downloaded
// models over from the old data folder the first time the renamed app starts.
function migrateOldData(): void {
  const oldDir = join(app.getPath('appData'), 'shortcut-to-text')
  const newDir = app.getPath('userData')
  if (!existsSync(oldDir) || existsSync(join(newDir, 'settings.json'))) return
  mkdirSync(newDir, { recursive: true })
  for (const name of ['settings.json', 'history.json', 'openrouter.key', 'models']) {
    try {
      if (existsSync(join(oldDir, name)) && !existsSync(join(newDir, name))) {
        renameSync(join(oldDir, name), join(newDir, name))
      }
    } catch (err) {
      console.error(`could not carry over ${name}:`, err)
    }
  }
}
if (app.isPackaged && !SMOKE_TEST) migrateOldData()

if (!app.requestSingleInstanceLock()) {
  app.quit()
} else {
  app.on('second-instance', showMainWindow)

  // Every window, present and future: never navigate away from the app's own pages (a
  // dropped file or link would otherwise load with the app's privileges), and never open
  // new windows. Links go to the system browser through the allowlist in openExternal.
  app.on('web-contents-created', (_event, contents) => {
    contents.on('will-navigate', (event, url) => {
      if (!isAppPage(url)) event.preventDefault()
    })
    contents.setWindowOpenHandler(({ url }) => {
      openExternal(url)
      return { action: 'deny' }
    })
  })

  app.whenReady().then(async () => {
    // The interface needs no browser permissions: the microphone is opened by the core.
    session.defaultSession.setPermissionRequestHandler((_contents, _permission, callback) => callback(false))

    app.setAppUserModelId('com.sayso.app')
    startLog(app.getPath('userData'), app.getVersion())
    process.on('uncaughtExceptionMonitor', (err) => console.error('[app] crashed:', err))
    process.on('unhandledRejection', (reason) => console.error('[app] unhandled:', reason))

    core.on('event', (event: string, payload: unknown) => {
      if (event === 'status') onStatus(payload as Status)
      if (event === 'settings-changed') applySettings(payload as Settings)
      if (event === 'transcripts-changed') void noticeCall()
      if (event === 'problems-changed') onProblems(payload as Problems)
      if (event === 'core-exit') onCoreExit()
      // What somebody is saying right now concerns the indicator and nobody else.
      if (event === 'words') overlay?.webContents.send('core:event', event, payload)
      else broadcast(event, payload)
    })
    // The core holds the API key in memory only, so hand it over on every (re)start.
    core.on('started', () => {
      // An engine that died in the middle of a call no longer listens.
      void noticeCall()
      broadcast('transcripts-changed', null)
      const key = loadKey()
      if (key) void core.call('set_api_key', { key }).catch(() => {})
    })
    core.start()

    ipcMain.handle('rewrite:has-key', (e) => fromApp(e) && loadKey() !== null)
    ipcMain.handle('rewrite:set-key', async (e, key: string) => {
      if (!fromApp(e)) throw new Error('Not available.')
      const result = saveKey(String(key ?? ''))
      await core.call('set_api_key', { key: loadKey() })
      return result
    })
    ipcMain.handle('core:call', async (e, method: string, params: unknown) => {
      if (!fromApp(e) || !RENDERER_METHODS.has(method)) throw new Error('Not available.')
      const result = await core.call(method, params)
      if (method === 'save_settings' || method === 'get_settings') applySettings(result as Settings)
      return result
    })
    ipcMain.handle('app:info', (): AppInfo => ({ version: app.getVersion(), platform: process.platform }))
    // The interface never names a file itself: it can only ask, and the person chooses.
    ipcMain.handle('app:transcribe-file', async (e) => {
      if (!fromApp(e) || !mainWindow) return null
      const { filePaths } = await dialog.showOpenDialog(mainWindow, {
        title: 'Choose an audio or video file',
        properties: ['openFile'],
        filters: [
          { name: 'Audio and video', extensions: MEDIA_FILES },
          { name: 'All files', extensions: ['*'] }
        ]
      })
      return filePaths[0] ? core.call<number>('start_file_transcript', { path: filePaths[0] }) : null
    })
    ipcMain.handle('app:transcribe-call', (e) => (fromApp(e) ? transcribeCall() : null))
    ipcMain.on('app:open-external', (e, url: string) => {
      if (fromApp(e)) openExternal(url)
    })
    ipcMain.on('app:show-log', (e) => {
      const file = logFile()
      if (fromApp(e) && file) shell.showItemInFolder(file)
    })
    ipcMain.handle('app:update-state', () => getUpdateState())
    ipcMain.handle('app:check-updates', (e) => (fromApp(e) ? checkForUpdates() : getUpdateState()))
    ipcMain.on('app:install-update', (e) => {
      // Only when an update is actually waiting: otherwise the app would be left in a
      // state where closing the window quits it.
      if (!fromApp(e) || getUpdateState().state !== 'ready') return
      quitting = true
      installUpdate()
    })

    mainWindow = createMainWindow()
    overlay = createOverlay()
    tray = createTray()

    try {
      applySettings(await core.call<Settings>('get_settings'))
    } catch (err) {
      console.error('could not read settings:', err)
    }

    if (SMOKE_TEST) {
      void runSmokeTest({
        core,
        mainWindow,
        overlay,
        iconPaths: { tray: trayIconPath, window: appIconPath }
      })
      return
    }

    startUpdates((state) => broadcast('update', state))
  })

  app.on('activate', showMainWindow)
  app.on('before-quit', () => {
    quitting = true
    core.stop()
  })
  // The app lives in the tray; closing windows never quits it.
  app.on('window-all-closed', () => {})
}
