import type { ElectronAPI } from "./api-types"
import { cancellable, invoke, listen, send } from "./ipc-client"

type Mutable<Value> =
  Value extends ReadonlyArray<unknown>
    ? { -readonly [Key in keyof Value]: Mutable<Value[Key]> }
    : Value extends object
      ? { -readonly [Key in keyof Value]: Mutable<Value[Key]> }
      : Value

// SAFETY: IPC replies are fresh structured clones owned by the caller, so dropping the schema's readonly markers
// cannot alias shared state.
const mutable = <Value>(value: Value) => value as Mutable<Value>

// SAFETY: IPC bytes arrive in a structured-cloned Uint8Array over an ordinary ArrayBuffer, never a
// SharedArrayBuffer, so slicing its buffer yields an ArrayBuffer.
const toArrayBuffer = (value: Uint8Array) =>
  value.buffer.slice(value.byteOffset, value.byteOffset + value.byteLength) as ArrayBuffer

export const api: ElectronAPI = {
  awaitInitialization: () => invoke("AppAwaitInitialization"),
  reconnectService: (signal) => cancellable("AppReconnectService", undefined, signal),
  onSidecarChanged: (cb) => listen("SidecarChanged", (event) => cb({ url: event.url })),
  onSystemResumed: (cb) => listen("SystemResumed", () => cb()),
  takeDeepLinks: () => invoke("AppTakeDeepLinks").then(mutable),
  isFirstLaunchOnboardingPending: () => invoke("AppIsFirstLaunchOnboardingPending"),
  finishFirstLaunchOnboarding: (createDefaultProject) =>
    invoke("AppFinishFirstLaunchOnboarding", { createDefaultProject }),
  checkAppExists: (appName) => invoke("AppCheckAppExists", { appName }),
  resolveAppPath: (appName) => invoke("AppResolveAppPath", { appName }),
  getStorageSnapshot: () => window.electron.storageSnapshot,
  storeItems: (name) => invoke("StorageItems", { name }).then(mutable),
  storeUpdate: (name, insert, remove) => invoke("StorageUpdate", { name, insert, remove }),
  storeClear: (name) => invoke("StorageClear", { name }),
  onStoreChanged: (cb) =>
    listen("StorageChanged", (event) => cb(event.name, mutable(event.insert), mutable(event.remove), event.revision)),
  draftGet: (key) => invoke("DraftsGet", { key }),
  draftSet: (key, value, strict) => invoke("DraftsSet", { key, value, strict }).then(mutable),
  draftDelete: (key) => invoke("DraftsDelete", { key }),
  draftBlobPut: (data) => invoke("DraftsPutBlob", { data: new Uint8Array(data) }),
  draftBlobGet: (id) => invoke("DraftsGetBlob", { id }).then((data) => (data ? toArrayBuffer(data) : null)),

  getWindowID: () => window.electron.windowID,
  getWindowBootstrap: () => window.electron.bootstrap,
  themeReady: () => invoke("WindowThemeReady"),
  onMenuCommand: (cb) => listen("MenuCommandTriggered", (event) => cb(event.id, event.accelerator)),
  onDeepLink: (cb) => listen("DeepLinkReceived", () => cb()),

  openDirectoryPicker: (opts) => invoke("FilesOpenDirectoryPicker", { options: opts }).then(mutable),
  openFilePicker: (opts) => invoke("FilesOpenFilePicker", { options: opts }).then(mutable),
  readPickedFile: (token, path) => invoke("FilesReadPickedFile", { token, path }).then(toArrayBuffer),
  releasePickedFiles: (token) => invoke("FilesReleasePickedFiles", { token }),
  getPathForFile: (file) => window.electron.getPathForFile(file),
  saveFile: (opts, content) => invoke("FilesSaveFile", { options: opts, content }),
  openExternal: (url) => send("FilesOpenExternal", { url }),
  openBrowser: (url) => invoke("FilesOpenBrowser", { url }),
  openPath: (path, app) => invoke("FilesOpenPath", { path, application: app }).then((value) => value ?? undefined),
  revealPath: (path) => invoke("FilesRevealPath", { path }),
  startFileDrag: (path) => invoke("FilesStartDrag", { path }),
  readClipboardImage: () =>
    invoke("FilesReadClipboardImage").then((image) =>
      image ? { ...image, buffer: toArrayBuffer(image.buffer) } : null,
    ),
  writeClipboardText: (text) => invoke("FilesWriteClipboardText", { text }),
  getWindowFocused: () => invoke("WindowGetFocused"),
  requestAttention: () => invoke("WindowRequestAttention"),
  requestMicrophone: () => invoke("WindowRequestMicrophone"),
  setVoiceCallActive: (active) => invoke("WindowSetVoiceCallActive", { active }),
  getWindowFullscreen: () => invoke("WindowGetFullscreen"),
  onWindowFullscreenChanged: (cb) => listen("WindowFullscreenChanged", (event) => cb(event.fullscreen)),
  setWindowFocus: () => invoke("WindowSetFocus"),
  showWindow: () => invoke("WindowShow"),
  showToast: (toast) => invoke("WindowShowToast", toast),
  dismissToast: (tag) => invoke("WindowDismissToast", { tag }),
  onToastActivated: (cb) => listen("ToastActivated", (event) => cb(event.tag)),
  openSettingsWindow: (url) => invoke("WindowOpenSettings", { url }),
  onWindowNavigate: (cb) => listen("WindowNavigate", (event) => cb(event.url)),
  relaunch: () => send("AppRelaunch"),
  getZoomFactor: () => invoke("WindowGetZoomFactor"),
  setZoomFactor: (factor) => invoke("WindowSetZoomFactor", { factor }),
  getPinchZoomEnabled: () => invoke("WindowGetPinchZoomEnabled"),
  setPinchZoomEnabled: (enabled) => invoke("WindowSetPinchZoomEnabled", { enabled }),
  onPinchZoomEnabledChanged: (cb) => listen("WindowPinchZoomChanged", (event) => cb(event.enabled)),
  getZoomLevel: () => invoke("WindowGetZoomLevel"),
  setZoomLevel: (level) => invoke("WindowSetZoomLevel", { level }),
  onZoomChanged: (cb) => listen("WindowZoomChanged", (event) => cb({ factor: event.factor, level: event.level })),
  setTitlebar: (theme) => invoke("WindowSetTitlebar", { theme }),
  setTrafficLightsPosition: (position) => invoke("WindowSetTrafficLightsPosition", position),
  setTaskbarBadge: (count, description) => invoke("WindowSetTaskbarBadge", { count, description }),
  setTaskbarProgress: (mode) => invoke("WindowSetTaskbarProgress", { mode }),
  runDesktopMenuAction: (action) => invoke("MenuRunAction", { action }),
  setBackgroundColor: (color) => invoke("AppSetBackgroundColor", { color }),
  exportDebugLogs: () => invoke("AppExportDebugLogs"),
  setForceFocus: (enabled) => invoke("AppSetForceFocus", { enabled }),
  getSpellcheckEnabled: () => invoke("AppGetSpellcheckEnabled"),
  setSpellcheckEnabled: (enabled) => invoke("AppSetSpellcheckEnabled", { enabled }),
  getSmoothScrollingEnabled: () => invoke("AppGetSmoothScrollingEnabled"),
  setSmoothScrollingEnabled: (enabled) => invoke("AppSetSmoothScrollingEnabled", { enabled }),
  getKeepServiceRunning: () => invoke("AppGetKeepServiceRunning"),
  setKeepServiceRunning: (enabled) => invoke("AppSetKeepServiceRunning", { enabled }),
  recordFatalRendererError: (error) => invoke("AppRecordFatalRendererError", { error }),
  setNativeTranslations: (bundle) => invoke("AppSetNativeTranslations", { value: bundle }),
  infiniteGetMode: () => invoke("InfiniteGetMode"),
  infiniteDiagnosticsLogs: () => invoke("InfiniteDiagnosticsLogs"),
  infiniteSetMode: (mode) => invoke("InfiniteSetMode", { mode }).then(mutable),
  infiniteNewIp: () => invoke("InfiniteNewIp").then(mutable),
  infiniteStop: () => invoke("InfiniteStop").then(mutable),
  infiniteProvidersStatus: () => invoke("InfiniteProvidersStatus"),
  infiniteProvidersSave: (input) => invoke("InfiniteProvidersSave", input).then(mutable),
  infiniteProvidersDeepAILogin: () => invoke("InfiniteProvidersDeepAILogin").then(mutable),
  infiniteGetOptions: () => invoke("InfiniteGetOptions").then(mutable),
  infiniteGetTokenStats: () => invoke("InfiniteGetTokenStats").then(mutable),
  infiniteSetOptions: (options) => invoke("InfiniteSetOptions", options).then(mutable),
  infiniteCheckIp: () => invoke("InfiniteCheckIp").then(mutable),
  infiniteAutoRotate: (sessionID: string) => invoke("InfiniteAutoRotate", { sessionID }),
  infiniteFetchList: (url: string) => invoke("InfiniteFetchList", { url }),
  infiniteAgentsMdState: () => invoke("InfiniteAgentsMdState").then(mutable),
  infiniteAgentsMdSetEnabled: (enabled: boolean) => invoke("InfiniteAgentsMdSetEnabled", { enabled }).then(mutable),
  infiniteAgentsMdSetContent: (content: string) => invoke("InfiniteAgentsMdSetContent", { content }).then(mutable),
  infiniteAgentsMdReset: () => invoke("InfiniteAgentsMdReset").then(mutable),
  infiniteAgentsMdSavePreset: (input: { name: string; content: string }) =>
    invoke("InfiniteAgentsMdSavePreset", input).then(mutable),
  infiniteAgentsMdDeletePreset: (id: string) => invoke("InfiniteAgentsMdDeletePreset", { id }).then(mutable),
  infiniteAgentsMdSelectPreset: (id: string) => invoke("InfiniteAgentsMdSelectPreset", { id }).then(mutable),
  infiniteDictate: () => invoke("InfiniteDictate").then(mutable),
  infiniteClearBurned: () => invoke("InfiniteClearBurned").then(mutable),
  infiniteToolPlan: (tool) => invoke("InfiniteToolPlan", { tool }).then(mutable),
  infiniteToolInstall: (tool, confirmed) => invoke("InfiniteToolInstall", { tool, confirmed }).then(mutable),
}
