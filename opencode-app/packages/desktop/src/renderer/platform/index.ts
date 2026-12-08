import type { Platform } from "@opencode/app/desktop"
import type { ElectronAPI } from "../api-types"
import { setPinchZoomEnabled, setZoomLevel, webviewZoom, zoomLevel } from "../window/zoom"
import { windowFullscreen } from "../window/fullscreen"
import { DragCancelEvent } from "../../shared/ipc-transport"
import { createPluginBridge } from "../plugins"
import { createDeepLinks } from "../startup/deep-links"
import { createDesktopFiles } from "./files"
import { createDesktopMenuAction } from "./menu"
import { createDesktopNotify } from "./notifications"
import { createDesktopStorage } from "./storage"

export type DesktopWindowState = {
  id: string
  version: string
  settingsWindow?: boolean
}

export function createDesktopPlatform(api: ElectronAPI, windowState: DesktopWindowState): Platform {
  const os = desktopOS()

  return {
    platform: "desktop",
    os,
    version: windowState.version,
    windowID: windowState.id,
    settingsWindow: windowState.settingsWindow,
    openSettingsWindow: (url) => api.openSettingsWindow(url),
    ...createDesktopFiles(api, os),
    ...createDesktopStorage(api),
    exportDebugLogs: () => api.exportDebugLogs(),
    // The window reloads into a fresh startup pass, which now finds the service the retry published.
    retryLocalServer: async () => {
      await api.reconnectService()
      window.location.reload()
    },
    setForceFocus: (enabled) => api.setForceFocus(enabled),
    recordFatalRendererError: (error) => api.recordFatalRendererError(error),
    restart: async () => api.relaunch(),
    ...createDesktopNotify(api, os),
    onSystemResume: (callback) => api.onSystemResumed(callback),
    requestAttention: () => api.requestAttention(),
    fetch: (input, init) => {
      if (input instanceof Request) return fetch(input)

      return fetch(input, init)
    },
    webviewZoom,
    zoomLevel,
    setZoomLevel,
    windowFullscreen,
    requestMicrophone: () => api.requestMicrophone(),
    setVoiceCallActive: (active) => api.setVoiceCallActive(active),
    setTrafficLightsPosition: (position) => api.setTrafficLightsPosition(position),
    getPinchZoomEnabled: () => api.getPinchZoomEnabled(),
    setPinchZoomEnabled,
    getSpellcheckEnabled: () => api.getSpellcheckEnabled(),
    setSpellcheckEnabled: (enabled) => api.setSpellcheckEnabled(enabled),
    getSmoothScrollingEnabled: () => api.getSmoothScrollingEnabled(),
    setSmoothScrollingEnabled: (enabled) => api.setSmoothScrollingEnabled(enabled),
    getKeepServiceRunning: () => api.getKeepServiceRunning(),
    setKeepServiceRunning: (enabled) => api.setKeepServiceRunning(enabled),
    onDeepLinks: createDeepLinks(api),
    infinite: {
      getMode: () => api.infiniteGetMode(),
      diagnosticsLogs: () => api.infiniteDiagnosticsLogs(),
      setMode: (mode) => api.infiniteSetMode(mode),
      newIp: () => api.infiniteNewIp(),
      stop: () => api.infiniteStop(),
      providersStatus: () => api.infiniteProvidersStatus(),
      providersSave: (input) => api.infiniteProvidersSave(input),
      providersDeepAILogin: () => api.infiniteProvidersDeepAILogin(),
      getOptions: () => api.infiniteGetOptions(),
      getTokenStats: () => api.infiniteGetTokenStats(),
      setOptions: (options) => api.infiniteSetOptions(options),
      checkIp: () => api.infiniteCheckIp(),
      autoRotate: (sessionID: string) => api.infiniteAutoRotate(sessionID),
      fetchList: (url: string) => api.infiniteFetchList(url),
      agentsMdState: () => api.infiniteAgentsMdState(),
      agentsMdSetEnabled: (enabled: boolean) => api.infiniteAgentsMdSetEnabled(enabled),
      agentsMdSetContent: (content: string) => api.infiniteAgentsMdSetContent(content),
      agentsMdReset: () => api.infiniteAgentsMdReset(),
      agentsMdSavePreset: (name: string, content: string) => api.infiniteAgentsMdSavePreset({ name, content }),
      agentsMdDeletePreset: (id: string) => api.infiniteAgentsMdDeletePreset(id),
      agentsMdSelectPreset: (id: string) => api.infiniteAgentsMdSelectPreset(id),
      dictate: () => api.infiniteDictate(),
      clearBurned: () => api.infiniteClearBurned(),
      toolPlan: (tool) => api.infiniteToolPlan(tool),
      toolInstall: (tool: "WARP" | "WIREGUARD", confirmed: boolean) => api.infiniteToolInstall(tool, confirmed),
    },
    onDragCancel: (callback) => {
      window.addEventListener(DragCancelEvent, callback)

      return () => window.removeEventListener(DragCancelEvent, callback)
    },
    runDesktopMenuAction: createDesktopMenuAction(api),
    checkAppExists: async (appName) => {
      return api.checkAppExists(appName)
    },
    plugins: createPluginBridge(),
  }
}

function desktopOS() {
  if (navigator.userAgent.includes("Mac")) return "macos"

  if (navigator.userAgent.includes("Windows")) return "windows"

  if (navigator.userAgent.includes("Linux")) return "linux"

  return undefined
}
