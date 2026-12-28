import { contextBridge, ipcRenderer, type IpcRendererEvent } from 'electron'
import type { SttApi } from '../shared/types'

const api: SttApi = {
  call: (method: string, params?: unknown) => ipcRenderer.invoke('core:call', method, params),
  on: (event: string, listener: (payload: never) => void) => {
    const handler = (_e: IpcRendererEvent, name: string, payload: unknown): void => {
      if (name === event) listener(payload as never)
    }
    ipcRenderer.on('core:event', handler)
    return () => ipcRenderer.removeListener('core:event', handler)
  },
  info: () => ipcRenderer.invoke('app:info'),
  updateState: () => ipcRenderer.invoke('app:update-state'),
  checkForUpdates: () => ipcRenderer.invoke('app:check-updates'),
  installUpdate: () => ipcRenderer.send('app:install-update'),
  hasRewriteKey: () => ipcRenderer.invoke('rewrite:has-key'),
  setRewriteKey: (key: string) => ipcRenderer.invoke('rewrite:set-key', key),
  transcribeFile: () => ipcRenderer.invoke('app:transcribe-file'),
  transcribeCall: () => ipcRenderer.invoke('app:transcribe-call'),
  openExternal: (url: string) => ipcRenderer.send('app:open-external', url),
  showLog: () => ipcRenderer.send('app:show-log')
} as SttApi

contextBridge.exposeInMainWorld('stt', api)
