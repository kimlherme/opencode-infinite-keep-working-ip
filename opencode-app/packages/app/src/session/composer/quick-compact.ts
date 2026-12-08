// The composer's quick compact button runs the same command as /compact, so it is enabled exactly when that
// command can run: a session with something to summarize and a selected model, and no compaction still admitting.
export function quickCompactDisabled(input: { canCompact: boolean; recovering: boolean }) {
  return !input.canCompact || input.recovering
}
