import { app } from "electron"
import type { Endpoint } from "@opencode/client/service"
import nodePath from "node:path"
import { Context, Effect, FileSystem, Layer, Option, Path, Schema } from "effect"
import { cleanupProbeSessions, prepareMode, serviceEnv } from "../infinite/infinite"
import { SidecarChanged } from "../../shared/ipc-rpc/events"
import { CHANNEL } from "../constants"
import { emitIpcEvent } from "../ipc-events"
import { ApplicationLifecycle } from "../lifecycle"
import { endsApp } from "../lifecycle/machine"
import { Shutdown } from "../lifecycle/shutdown"
import { getRendererWindows } from "../windows"
import { BackgroundServiceMachine } from "./background-service-machine"
import { cleanStages } from "./cli-stages"
import { keptStages, serviceVersion, shouldRetryEnsure } from "./cli-version"
import { DesktopCli } from "./desktop-cli"
import { getKeepServiceRunning } from "./keep-running"
import { ServiceOptions } from "./service-options"
import { SidecarCredentials } from "./sidecar-credentials"
import { takeSidecarProbe } from "./sidecar-probe"
import { DatabaseRecovery } from "./database-recovery"
import { StaleProcesses } from "./stale-processes"
import { staleRoots } from "./stale-roots"

export * as BackgroundService from "./background-service"

const RegisteredService = Schema.Struct({ version: Schema.optional(Schema.String) })

export interface Interface {
  readonly connection: Effect.Effect<SidecarCredentials.Data>
  readonly reconnect: Effect.Effect<SidecarCredentials.Data>
}

export class Service extends Context.Service<Service, Interface>()("opencode/desktop/BackgroundService") {}

export const layer = Layer.effect(
  Service,
  Effect.gen(function* () {
    const context = yield* Effect.context<FileSystem.FileSystem | Path.Path | DesktopCli.Service>()
    const lifecycle = yield* ApplicationLifecycle.Service
    const shutdown = yield* Shutdown.Service

    const machine = yield* BackgroundServiceMachine.make({
      probe: probe().pipe(Effect.provide(context)),
      ensure: (mode) => ensure(mode).pipe(Effect.provide(context)),
      publish: (data) => {
        SidecarCredentials.set(data)
        // Probe chats are temporary: clear the ones left by earlier versions as soon as a service answers.
        void cleanupProbeSessions().catch(() => undefined)
        // Every window moves its requests and event stream to the new origin, not only the one that reconnected.
        const event = new SidecarChanged({ url: data.url })
        getRendererWindows().forEach((win) => emitIpcEvent(win.webContents, event))
      },
    })

    // The service outlives the app unless the user turned that off. A relaunch or an update handoff keeps it either
    // way: the next app adopts it, or replaces it when its version differs.
    const remove = yield* shutdown.add({
      stop: Effect.suspend(() =>
        endsApp(lifecycle.state()) && !getKeepServiceRunning()
          ? machine.dispose.pipe(Effect.andThen(stop()), Effect.provide(context))
          : Effect.void,
      ),
      resume: Effect.void,
    })

    yield* Effect.addFinalizer(() => Effect.sync(remove))

    return Service.of(machine)
  }),
)

// A compatible service the entry module already found is adopted at once; the machine still verifies it with
// `ensure("initial")` (which also completes a terminal handoff), off the renderer's path.
const probe = Effect.fn("BackgroundService.probe")(function* () {
  const service = yield* Effect.promise(takeSidecarProbe)

  if (!service) return undefined
  const setup = yield* prepare("initial")

  return (yield* adopt(setup, service, true)).credentials
})

const ensure = Effect.fn("BackgroundService.ensure")(function* (mode: BackgroundServiceMachine.ConnectMode) {
  const runFork = Effect.runForkWith(yield* Effect.context<FileSystem.FileSystem | Path.Path>())
  const setup = yield* prepare(mode)
  // Tor and its HTTP bridge must be up before the service starts behind them.
  yield* Effect.promise(() => prepareMode().catch(() => undefined))
  // A service left by the previous run can hold the port or a registration that points at a dead pid. The app then
  // starts contenders that exit cleanly and the chat never reconnects; clear them once, before the first ensure.
  if (mode === "initial") {
    const stopped = yield* StaleProcesses.recover(staleRoots()).pipe(Effect.catch(() => Effect.succeed([])))
    if (stopped.length) yield* Effect.logInfo("stopped leftover CLIs before starting", { pids: stopped })
  }

  const run = (version = setup.version) =>
    setup.client.Service.ensure({
      file: setup.file,
      version,
      // A fixed port makes a second contender fail to bind and back off; port 0 never collides, so two
      // services could boot against the same database.
      env: setup.env,
      command: [
        ...setup.cli.command,
        "serve",
        "--service",
        ...(setup.isolated ? ["--hostname", "0.0.0.0", "--port", String(0x0c0d)] : []),
      ],
      onStart: (reason, previousVersion) =>
        runFork(
          Effect.logInfo("v2 CLI background service starting", {
            reason,
            previousVersion,
            env: Object.keys(setup.env ?? {}),
          }),
        ),
    })

  const service = yield* Effect.tryPromise(() =>
    run().catch((error) => {
      if (!shouldRetryEnsure(setup.version, error instanceof Error ? error.message : String(error))) throw error

      return run(setup.cli.version)
    }),
  ).pipe(
    // A CLI left behind by an earlier run holds the port or the database; nothing about the install is broken, so
    // stop it and try once more instead of asking the user to open Task Manager.
    // A database from another OpenCode (or one cut off mid-write) fails the schema bootstrap before any session
    // exists. Move it aside once, then start again: the file is kept for inspection, never deleted outright.
    Effect.catch((error) => {
      const message = error instanceof Error ? error.message : String(error)
      if (!DatabaseRecovery.looksLikeForeignDatabase(message)) return Effect.fail(error)

      return Effect.gen(function* () {
        yield* Effect.logWarning("background service found an unusable database, moving it aside", { message })
        const moved = yield* Effect.promise(() => DatabaseRecovery.quarantine({ binary: setup.cli.binary }))
        if (moved.length === 0) return yield* Effect.fail(error)

        yield* Effect.logInfo("retrying the background service with a fresh database", { moved })
        return yield* Effect.tryPromise(() => run())
      })
    }),
    Effect.catch((error) => {
      const message = error instanceof Error ? error.message : String(error)
      if (!StaleProcesses.looksLikeStaleProcess(message)) return Effect.fail(error)

      return Effect.gen(function* () {
        yield* Effect.logWarning("background service could not start, checking for a leftover CLI", { message })
        const stopped = yield* StaleProcesses.recover(staleRoots())
        if (stopped.length === 0) return yield* Effect.fail(error)

        yield* Effect.logInfo("retrying the background service after stopping a leftover CLI", { pids: stopped })
        return yield* Effect.tryPromise(() => run())
      })
    }),
  )

  const ready = yield* adopt(setup, service, false)

  // Only packaged and isolated builds run a staged copy; any other binary sits in the source tree.
  // Keep both the bundled stage and the running server's stage so its executable stays on disk. This runs only
  // once `Service.ensure` settled which server runs, never for a probed one it may still replace.
  if (mode === "initial" && (app.isPackaged || setup.isolated) && setup.cli.binary && ready.runningVersion)
    runFork(
      cleanStages(setup.cli.binary, { keep: keptStages(setup.cli.version, ready.runningVersion) }).pipe(
        Effect.catch((error) => Effect.logError("failed to clean staged v2 CLIs", { error })),
      ),
    )

  return ready.credentials
})

const stop = Effect.fn("BackgroundService.stop")(function* () {
  const client = yield* Effect.promise(() => import("@opencode/client/service"))
  yield* Effect.logInfo("stopping v2 background service on quit")
  // Same file `prepare` registered under, or a custom-channel service would outlive the app.
  const desktopCli = yield* DesktopCli.Service
  const cli = yield* desktopCli.resolve
  const file = registrationFile() ?? customChannelFile(cli.version)
  yield* Effect.tryPromise(() => client.Service.stop({ file, pty: "clear" })).pipe(
    Effect.catch((error) => Effect.logError("failed to stop v2 background service on quit", { error })),
  )
})

const prepare = Effect.fn("BackgroundService.prepare")(function* (mode: BackgroundServiceMachine.ConnectMode) {
  yield* Effect.logInfo("starting v2 background service")
  const desktopCli = yield* DesktopCli.Service
  const isolated = !app.isPackaged && process.env.OPENCODE_DESKTOP_ISOLATED_SERVER === "1"
  const cli = yield* desktopCli.resolve
  const version = serviceVersion({ channel: CHANNEL, isolated, mode, version: cli.version })

  if (isolated) process.env.XDG_STATE_HOME = app.getPath("userData")
  const client = yield* Effect.promise(() => import("@opencode/client/service"))

  const file = registrationFile() ?? customChannelFile(cli.version)
  const savedEnv = yield* ServiceOptions.env(file ?? client.fallback())
  const env = { ...savedEnv, ...serviceEnv() }

  return { cli, client, file, isolated, version, env }
})

// A CLI built for a custom channel (`0.0.0-<channel>-<timestamp>`) registers in `service-<channel>.json`, not `service.json`.
export function customChannelFile(version: string) {
  const channel = /^0\.0\.0-(.+)-\d{12}$/.exec(version)?.[1]
  if (!channel || channel === "dev" || channel.startsWith("dev-")) return undefined
  return nodePath.join(
    process.env.XDG_STATE_HOME ?? nodePath.join(app.getPath("home"), ".local", "state"),
    "opencode",
    `service-${channel.replace(/[^a-zA-Z0-9._-]/g, "-")}.json`,
  )
}

export function registrationFile() {
  return process.env.OPENCODE_DESKTOP_SERVER_CHANNEL === "local"
    ? nodePath.join(
        process.env.XDG_STATE_HOME ?? nodePath.join(app.getPath("home"), ".local", "state"),
        "opencode",
        "service-local.json",
      )
    : undefined
}

const adopt = Effect.fn("BackgroundService.adopt")(function* (
  setup: Effect.Success<ReturnType<typeof prepare>>,
  service: Endpoint,
  probed: boolean,
) {
  const fs = yield* FileSystem.FileSystem

  if (service.auth?.type !== "basic") throw new Error("V2 CLI background service did not provide authentication")
  const url = new URL(service.url)

  if (url.hostname === "0.0.0.0") url.hostname = "127.0.0.1"

  const runningVersion = yield* fs.readFileString(setup.file ?? setup.client.fallback()).pipe(
    Effect.map(
      (text) =>
        Option.getOrUndefined(Schema.decodeUnknownOption(Schema.fromJsonString(RegisteredService))(text))?.version,
    ),
    Effect.orElseSucceed(() => undefined),
  )

  yield* Effect.logInfo("v2 CLI background service ready", {
    version: setup.version,
    runningVersion,
    probed,
    ...endpoint(url.origin),
  })

  return {
    credentials: { url: url.origin, password: service.auth.password } satisfies SidecarCredentials.Data,
    runningVersion,
  }
})

function endpoint(url: string | undefined) {
  if (!url || !URL.canParse(url)) return {}
  const parsed = new URL(url)

  return { url, hostname: parsed.hostname, port: parsed.port }
}
