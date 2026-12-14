export const popularProviders = [
  "opencode-go",
  "opencode",
  "anthropic",
  "deepai",
  "omniroute",
  "github-copilot",
  "openai",
  "google",
  "openrouter",
  "vercel",
]

// Claude Agent is its own provider, but people look for a Claude plan under Anthropic, so the lists of providers
// to connect show it there.
export const listedUnder = new Map([["claude-agent", "anthropic"]])
