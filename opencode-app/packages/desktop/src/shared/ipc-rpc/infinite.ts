import { Schema } from "effect"
import { Rpc, RpcGroup } from "effect/rpc"

const Mode = Schema.Literals(["WARP", "TOR", "PROXY", "SOCKS", "MULLVAD", "WINDSCRIBE", "PSIPHON", "LANTERN", "URNETWORK", "NONE"])
// A pick in the bar: a mode by name, or Auto (the engine's ordered search).
const Pick = Schema.Literals(["AUTO", "WARP", "TOR", "PROXY", "SOCKS", "MULLVAD", "WINDSCRIBE", "PSIPHON", "LANTERN", "URNETWORK", "NONE"])

const Result = Schema.Struct({
  ok: Schema.Boolean,
  message: Schema.String,
  ip: Schema.optionalKey(Schema.String),
})

export const InfiniteGetMode = Rpc.make("InfiniteGetMode", { success: Mode })

export const InfiniteDiagnosticsLogs = Rpc.make("InfiniteDiagnosticsLogs", { success: Schema.String })

export const InfiniteSetMode = Rpc.make("InfiniteSetMode", { payload: { mode: Pick }, success: Result })


export const InfiniteNewIp = Rpc.make("InfiniteNewIp", { success: Result })

export const InfiniteStop = Rpc.make("InfiniteStop", { success: Result })

export const InfiniteProvidersStatus = Rpc.make("InfiniteProvidersStatus", {
  success: Schema.Struct({
    deepai: Schema.Boolean,
    deepaiKey: Schema.Boolean,
    omniroute: Schema.Boolean,
    omnirouteKey: Schema.Boolean,
    omnirouteUrl: Schema.String,
  }),
})

export const InfiniteProvidersSave = Rpc.make("InfiniteProvidersSave", {
  payload: { deepaiKey: Schema.String, omnirouteUrl: Schema.String, omnirouteKey: Schema.String },
  success: Result,
})

export const InfiniteProvidersDeepAILogin = Rpc.make("InfiniteProvidersDeepAILogin", { success: Result })

export const InfiniteCheckIp = Rpc.make("InfiniteCheckIp", { success: Result })


export const InfiniteAutoRotate = Rpc.make("InfiniteAutoRotate", { payload: { sessionID: Schema.String } })

export const InfiniteFetchList = Rpc.make("InfiniteFetchList", {
  payload: { url: Schema.String },
  success: Schema.Struct({ ok: Schema.Boolean, text: Schema.String }),
})

const Options = Schema.Struct({
  auto: Schema.Boolean,
  country: Schema.String,
  custom: Schema.String,
  fast: Schema.Boolean,
  attempts: Schema.Number,
  rotateUrl: Schema.String,
  vpnLocations: Schema.String,
  socks: Schema.String,
  warpEngine: Schema.String,
  warpStable: Schema.optionalKey(Schema.Boolean),
  rotateForever: Schema.optionalKey(Schema.Boolean),
  autoResumeGoal: Schema.optionalKey(Schema.Boolean),
  burned: Schema.Number,
  autoRoute: Schema.optionalKey(Schema.Boolean),
})

export const InfiniteClearBurned = Rpc.make("InfiniteClearBurned", { success: Result })

export const InfiniteGetOptions = Rpc.make("InfiniteGetOptions", { success: Options })

export const InfiniteSetOptions = Rpc.make("InfiniteSetOptions", { payload: Options, success: Options })

const ActionResult = Schema.Struct({ ok: Schema.Boolean, message: Schema.String })

const Tool = Schema.Literals(["WARP", "WIREGUARD"])
// A plan answers for the installable tools, and whether the program a route needs is on this computer for the rest.
const Planned = Schema.Literals(["WARP", "WIREGUARD", "MULLVAD", "WINDSCRIBE", "PSIPHON", "LANTERN"])

export const InfiniteToolPlan = Rpc.make("InfiniteToolPlan", {
  payload: { tool: Planned },
  success: Schema.Struct({
    installed: Schema.Boolean,
    url: Schema.optionalKey(Schema.String),
    publisher: Schema.optionalKey(Schema.String),
  }),
})

export const InfiniteToolInstall = Rpc.make("InfiniteToolInstall", {
  payload: { tool: Tool, confirmed: Schema.Boolean },
  success: ActionResult,
})

export const InfiniteDictate = Rpc.make("InfiniteDictate", { success: Result })

const TokenCounts = Schema.Struct({
  input: Schema.Number,
  output: Schema.Number,
  reasoning: Schema.Number,
  cacheRead: Schema.Number,
  cacheWrite: Schema.Number,
  total: Schema.Number,
})

export const InfiniteGetTokenStats = Rpc.make("InfiniteGetTokenStats", {
  success: Schema.Struct({
    allTime: TokenCounts,
    ip: Schema.String,
    ipTokens: TokenCounts,
    ipCount: Schema.Number,
  }),
})

const AgentsMdPreset = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  length: Schema.Number,
})

const AgentsMd = Schema.Struct({
  enabled: Schema.Boolean,
  custom: Schema.Boolean,
  content: Schema.String,
  default: Schema.String,
  max: Schema.Number,
  maxPresets: Schema.Number,
  file: Schema.String,
  active: Schema.String,
  localFolder: Schema.String,
  bundled: Schema.Array(AgentsMdPreset),
  presets: Schema.Array(AgentsMdPreset),
})

export const InfiniteAgentsMdState = Rpc.make("InfiniteAgentsMdState", { success: AgentsMd })

export const InfiniteAgentsMdSetEnabled = Rpc.make("InfiniteAgentsMdSetEnabled", {
  payload: { enabled: Schema.Boolean },
  success: AgentsMd,
})

export const InfiniteAgentsMdSetContent = Rpc.make("InfiniteAgentsMdSetContent", {
  payload: { content: Schema.String },
  success: AgentsMd,
})

export const InfiniteAgentsMdReset = Rpc.make("InfiniteAgentsMdReset", { success: AgentsMd })

export const InfiniteAgentsMdSavePreset = Rpc.make("InfiniteAgentsMdSavePreset", {
  payload: { name: Schema.String, content: Schema.String },
  success: AgentsMd,
})

export const InfiniteAgentsMdDeletePreset = Rpc.make("InfiniteAgentsMdDeletePreset", {
  payload: { id: Schema.String },
  success: AgentsMd,
})

export const InfiniteAgentsMdSelectPreset = Rpc.make("InfiniteAgentsMdSelectPreset", {
  payload: { id: Schema.String },
  success: AgentsMd,
})

export const InfiniteRpcs = RpcGroup.make(
  InfiniteAgentsMdState,
  InfiniteAgentsMdSetEnabled,
  InfiniteAgentsMdSetContent,
  InfiniteAgentsMdReset,
  InfiniteAgentsMdSavePreset,
  InfiniteAgentsMdDeletePreset,
  InfiniteAgentsMdSelectPreset,
  InfiniteDictate,
  InfiniteGetTokenStats,
  InfiniteToolPlan,
  InfiniteToolInstall,
  InfiniteClearBurned,
  InfiniteGetOptions,
  InfiniteSetOptions,
  InfiniteGetMode,
  InfiniteDiagnosticsLogs,
  InfiniteSetMode,
  InfiniteNewIp,
  InfiniteStop,
  InfiniteProvidersStatus,
  InfiniteProvidersSave,
  InfiniteProvidersDeepAILogin,
  InfiniteCheckIp,
  InfiniteAutoRotate,
  InfiniteFetchList,
)
