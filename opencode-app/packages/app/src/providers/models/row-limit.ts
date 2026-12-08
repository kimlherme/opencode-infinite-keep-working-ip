// A dialog that mounts one row per model blocks the main thread for seconds once a provider carries thousands
// of them. The cap lifts as soon as the query narrows the list, so every model stays reachable by search.
export const MODEL_DIALOG_ROW_LIMIT = 200

export function visibleModelRows<T>(rows: readonly T[], searching: boolean, limit = MODEL_DIALOG_ROW_LIMIT) {
  return searching ? [...rows] : rows.slice(0, limit)
}

export function cappedModelRows<T>(rows: readonly T[], visible: readonly T[]) {
  return Math.max(0, rows.length - visible.length)
}