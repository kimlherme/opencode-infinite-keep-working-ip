import { BrowserWindow } from "electron"
import { parseDesktopNativeBundle } from "@opencode/app/i18n/desktop-native"
import { Effect } from "effect"
import { AppRpcs } from "../../shared/ipc-rpc"
import { checkAppExists, resolveAppPath } from "../files/apps"
import { setForceFocus } from "../native/debug"
import { DesktopLogging, scoped } from "../native/logging"
import { getSmoothScrollingEnabled, setSmoothScrollingEnabled } from "../native/smooth-scrolling"
import { getSpellcheckEnabled, setSpellcheckEnabled } from "../native/spellcheck"
import { setNativeTranslations } from "../native/translations"
import { IpcPortHandoff } from "../ipc-transport"
import { ApplicationLifecycle } from "../lifecycle"
import { finishFirstLaunchOnboarding, isFirstLaunchOnboardingPending } from "../lifecycle/onboarding"
import { BackgroundService } from "../service/background-service"
import { getKeepServiceRunning, setKeepServiceRunning } from "../service/keep-running"
import { StaleProcesses } from "../service/stale-processes"
import { staleRoots } from "../service/stale-roots"
import { SidecarCredentials } from "../service/sidecar-credentials"
import { getWindowID, setBackgroundColor } from "../windows"
import { sender } from "./context"

export const appHandlers = AppRpcs.toLayer(
  Effect.gen(function* () {
    const handoff = yield* IpcPortHandoff
    const lifecycle = yield* ApplicationLifecycle.Service
    const background = yield* BackgroundService.Service
    const logging = yield* DesktopLogging.Service

    return AppRpcs.of({
      AppAwaitInitialization: () =>
        Effect.gen(function* () {
          // The service can be published before this window's connection waiter settles (a reloaded window or a
          // lost IPC answer). Returning the known endpoint is enough to mount the app; the normal reconnect path
          // still moves it if the service changes later.
          const known = SidecarCredentials.get()
          if (known) return SidecarCredentials.ready(known)

          return yield* background.connection.pipe(Effect.map(SidecarCredentials.ready))
        }),
      AppReconnectService: () =>
        background.reconnect.pipe(
          // A reconnect loses to a CLI left behind by an earlier run that still holds the port or the database.
          // The window asked to reconnect because the current service does not answer, so stop those once and try
          // again instead of handing the window the failure it would show on its error page.
          Effect.catch((error) =>
            Effect.gen(function* () {
              const stopped = yield* StaleProcesses.recover(staleRoots()).pipe(Effect.catch(() => Effect.succeed([])))

              if (stopped.length === 0) return yield* Effect.fail(error)

              yield* Effect.logWarning("reconnect failed, stopped leftover CLIs", { pids: stopped })

              return yield* background.reconnect
            }),
          ),
          Effect.map(SidecarCredentials.ready),
        ),
      AppTakeDeepLinks: (_request, context) =>
        Effect.sync(() => {
          const contents = sender(handoff, context)
          const win = BrowserWindow.fromWebContents(contents)

          // Only an app window's own renderer receives deep links, not one embedded in it.
          if (!win || win.webContents !== contents || !getWindowID(win)) return []

          return lifecycle.deepLinks.take()
        }),
      AppIsFirstLaunchOnboardingPending: isFirstLaunchOnboardingPending,
      AppFinishFirstLaunchOnboarding: ({ createDefaultProject }) =>
        finishFirstLaunchOnboarding(createDefaultProject).pipe(Effect.orDie),
      AppCheckAppExists: ({ appName }) => checkAppExists(appName).pipe(Effect.orDie),
      AppResolveAppPath: ({ appName }) => resolveAppPath(appName).pipe(Effect.orDie),
      AppSetBackgroundColor: ({ color }) => Effect.sync(() => setBackgroundColor(color)),
      AppGetSpellcheckEnabled: () => Effect.sync(getSpellcheckEnabled),
      AppSetSpellcheckEnabled: ({ enabled }) => Effect.sync(() => setSpellcheckEnabled(enabled)),
      AppGetSmoothScrollingEnabled: () => Effect.sync(getSmoothScrollingEnabled),
      AppSetSmoothScrollingEnabled: ({ enabled }) => Effect.sync(() => setSmoothScrollingEnabled(enabled)),
      AppGetKeepServiceRunning: () => Effect.sync(getKeepServiceRunning),
      AppSetKeepServiceRunning: ({ enabled }) => Effect.sync(() => setKeepServiceRunning(enabled)),
      AppExportDebugLogs: () => logging.exportDebug,
      AppSetForceFocus: ({ enabled }, context) => promise(() => setForceFocus(sender(handoff, context), enabled)),
      AppRecordFatalRendererError: ({ error }) =>
        scoped("renderer", Effect.logError("fatal renderer error", { ...error })),
      AppSetNativeTranslations: ({ value }, context) =>
        Effect.sync(() => {
          const contents = sender(handoff, context)
          const win = BrowserWindow.fromWebContents(contents)

          if (!win || win.isDestroyed() || win.webContents !== contents) {
            throw new Error("Invalid native translation sender")
          }

          const bundle = parseDesktopNativeBundle(value)

          if (!bundle) throw new Error("Invalid native translation bundle")

          // An installed menu rebuilds through the translation listener in `ipc.ts`.
          setNativeTranslations(bundle)
        }),
      AppRelaunch: () => Effect.sync(lifecycle.relaunch),
    })
  }),
)

function promise<A>(evaluate: () => A | Promise<A>) {
  return Effect.tryPromise(async () => evaluate()).pipe(Effect.orDie)
}
