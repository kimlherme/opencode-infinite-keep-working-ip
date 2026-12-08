import type { DesktopMenuAction, DesktopZoomLevel } from "@opencode/app/desktop-menu"
import type { DesktopNativeBundle } from "@opencode/app/i18n/desktop-native"
import type { StorageSnapshot } from "../shared/ipc-transport"
import type { WindowBootstrap } from "../shared/window-bootstrap"
import type {
  ClipboardImage,
  DirectoryPickerOptions,
  FatalRendererError,
  FilePickerOptions,
  PickedFiles,
  SaveFilePickerOptions,
  ServerReadyData,
  TaskbarProgressMode,
  TitlebarTheme,
} from "../shared/ipc-contract"

export type InfiniteAgentsMd = {
  enabled: boolean
  custom: boolean
  content: string
  default: string
  max: number
  maxPresets: number
  file: string
  active: string
  localFolder: string
  bundled: { id: string; name: string; length: number }[]
  presets: { id: string; name: string; length: number }[]
}

export type ElectronAPI = {
  awaitInitialization(): Promise<ServerReadyData>
  reconnectService(signal?: AbortSignal): Promise<ServerReadyData>
  onSidecarChanged(cb: (data: ServerReadyData) => void): () => void
  onSystemResumed(cb: () => void): () => void
  takeDeepLinks(): Promise<string[]>
  isFirstLaunchOnboardingPending(): Promise<boolean>
  finishFirstLaunchOnboarding(createDefaultProject: boolean): Promise<string | null>
  checkAppExists(appName: string): Promise<boolean>
  resolveAppPath(appName: string): Promise<string | null>
  /** The namespaces the preload read before the page ran; `createDesktopStorage` serves each first read from it. */
  getStorageSnapshot(): Promise<StorageSnapshot>
  storeItems(name: string): Promise<{ items: Record<string, string>; revision: number }>
  storeUpdate(name: string, insert: Record<string, string>, remove: string[]): Promise<number>
  storeClear(name: string): Promise<void>
  onStoreChanged(
    cb: (name: string, insert: Record<string, string>, remove: string[], revision: number) => void,
  ): () => void
  draftGet(key: string): Promise<string | null>
  draftSet(key: string, value: string, strict: boolean): Promise<string[]>
  draftDelete(key: string): Promise<void>
  draftBlobPut(data: ArrayBuffer): Promise<string>
  draftBlobGet(id: string): Promise<ArrayBuffer | null>
  getWindowID(): string
  getWindowBootstrap(): WindowBootstrap
  themeReady(): Promise<void>
  onMenuCommand(cb: (id: string, accelerator: boolean) => void): () => void
  onDeepLink(cb: () => void): () => void
  openDirectoryPicker(opts?: DirectoryPickerOptions): Promise<string | string[] | null>
  openFilePicker(opts?: FilePickerOptions): Promise<PickedFiles | null>
  readPickedFile(token: string, path: string): Promise<ArrayBuffer>
  releasePickedFiles(token: string): Promise<void>
  getPathForFile(file: File): string
  saveFile(opts: SaveFilePickerOptions, content: string): Promise<boolean>
  openExternal(url: string): void
  openBrowser(url: string): Promise<boolean>
  openPath(path: string, app?: string): Promise<string | undefined>
  revealPath(path: string): Promise<boolean>
  startFileDrag(path: string): Promise<boolean>
  readClipboardImage(): Promise<ClipboardImage | null>
  writeClipboardText(text: string): Promise<void>
  getWindowFocused(): Promise<boolean>
  requestAttention(): Promise<void>
  requestMicrophone(): Promise<boolean>
  setVoiceCallActive(active: boolean): Promise<void>
  getWindowFullscreen(): Promise<boolean>
  onWindowFullscreenChanged(cb: (fullscreen: boolean) => void): () => void
  setWindowFocus(): Promise<void>
  showWindow(): Promise<void>
  showToast(toast: { tag: string; title: string; body: string }): Promise<void>
  dismissToast(tag: string): Promise<void>
  onToastActivated(cb: (tag: string) => void): () => void
  openSettingsWindow(url: string): Promise<boolean>
  onWindowNavigate(cb: (url: string) => void): () => void
  relaunch(): void
  getZoomFactor(): Promise<number>
  setZoomFactor(factor: number): Promise<void>
  getPinchZoomEnabled(): Promise<boolean>
  setPinchZoomEnabled(enabled: boolean): Promise<void>
  onPinchZoomEnabledChanged(cb: (enabled: boolean) => void): () => void
  getZoomLevel(): Promise<DesktopZoomLevel>
  setZoomLevel(level: DesktopZoomLevel): Promise<void>
  onZoomChanged(cb: (zoom: { factor: number; level: DesktopZoomLevel }) => void): () => void
  setTitlebar(theme: TitlebarTheme): Promise<void>
  setTrafficLightsPosition(position: { x: number; y: number }): Promise<void>
  setTaskbarBadge(count: number, description: string): Promise<void>
  setTaskbarProgress(mode: TaskbarProgressMode): Promise<void>
  runDesktopMenuAction(action: DesktopMenuAction): Promise<void>
  setBackgroundColor(color: string): Promise<void>
  exportDebugLogs(): Promise<string>
  setForceFocus(enabled: boolean): Promise<void>
  getSpellcheckEnabled(): Promise<boolean>
  setSpellcheckEnabled(enabled: boolean): Promise<void>
  getSmoothScrollingEnabled(): Promise<boolean>
  setSmoothScrollingEnabled(enabled: boolean): Promise<void>
  getKeepServiceRunning(): Promise<boolean>
  setKeepServiceRunning(enabled: boolean): Promise<void>
  recordFatalRendererError(error: FatalRendererError): Promise<void>
  setNativeTranslations(bundle: DesktopNativeBundle): Promise<void>
  infiniteDiagnosticsLogs(): Promise<string>
  infiniteGetMode(): Promise<"WARP" | "TOR" | "PROXY" | "SOCKS" | "MULLVAD" | "WINDSCRIBE" | "PSIPHON" | "LANTERN" | "URNETWORK" | "NONE">
  infiniteSetMode(mode: "AUTO" | "WARP" | "TOR" | "PROXY" | "SOCKS" | "MULLVAD" | "WINDSCRIBE" | "PSIPHON" | "LANTERN" | "URNETWORK" | "NONE"): Promise<{ ok: boolean; message: string; ip?: string }>
  infiniteNewIp(): Promise<{ ok: boolean; message: string; ip?: string }>
  infiniteStop(): Promise<{ ok: boolean; message: string; ip?: string }>
  infiniteProvidersStatus(): Promise<{ deepai: boolean; deepaiKey: boolean; omniroute: boolean; omnirouteKey: boolean; omnirouteUrl: string }>
  infiniteProvidersSave(input: { deepaiKey: string; omnirouteUrl: string; omnirouteKey: string }): Promise<{ ok: boolean; message: string; ip?: string }>
  infiniteProvidersDeepAILogin(): Promise<{ ok: boolean; message: string; ip?: string }>
  infiniteGetOptions(): Promise<{ auto: boolean; country: string; custom: string; fast: boolean; attempts: number; rotateUrl: string; vpnLocations: string; socks: string; warpEngine: string; warpStable?: boolean; rotateForever?: boolean; autoResumeGoal?: boolean; burned: number }>
  infiniteGetTokenStats(): Promise<{
    allTime: { input: number; output: number; reasoning: number; cacheRead: number; cacheWrite: number; total: number }
    ip: string
    ipTokens: { input: number; output: number; reasoning: number; cacheRead: number; cacheWrite: number; total: number }
    ipCount: number
  }>
  infiniteSetOptions(options: { auto: boolean; country: string; custom: string; fast: boolean; attempts: number; rotateUrl: string; vpnLocations: string; socks: string; warpEngine: string; warpStable?: boolean; rotateForever?: boolean; autoResumeGoal?: boolean; burned: number }): Promise<{ auto: boolean; country: string; custom: string; fast: boolean; attempts: number; rotateUrl: string; vpnLocations: string; socks: string; warpEngine: string; warpStable?: boolean; rotateForever?: boolean; autoResumeGoal?: boolean; burned: number }>
  infiniteCheckIp(): Promise<{ ok: boolean; message: string; ip?: string }>
  infiniteAutoRotate(sessionID: string): Promise<void>
  infiniteFetchList(url: string): Promise<{ ok: boolean; text: string }>
  infiniteAgentsMdState(): Promise<InfiniteAgentsMd>
  infiniteAgentsMdSetEnabled(enabled: boolean): Promise<InfiniteAgentsMd>
  infiniteAgentsMdSetContent(content: string): Promise<InfiniteAgentsMd>
  infiniteAgentsMdReset(): Promise<InfiniteAgentsMd>
  infiniteAgentsMdSavePreset(input: { name: string; content: string }): Promise<InfiniteAgentsMd>
  infiniteAgentsMdDeletePreset(id: string): Promise<InfiniteAgentsMd>
  infiniteAgentsMdSelectPreset(id: string): Promise<InfiniteAgentsMd>
  infiniteDictate(): Promise<{ ok: boolean; message: string; ip?: string }>
  infiniteClearBurned(): Promise<{ ok: boolean; message: string }>
  infiniteToolPlan(
    tool: "WARP" | "WIREGUARD" | "MULLVAD" | "WINDSCRIBE" | "PSIPHON" | "LANTERN",
  ): Promise<{ installed: boolean; url?: string; publisher?: string }>
  infiniteToolInstall(tool: "WARP" | "WIREGUARD", confirmed: boolean): Promise<{ ok: boolean; message: string }>
}
