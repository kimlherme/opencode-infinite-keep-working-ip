/**
 * The IPC schemas accept `ip` when it is absent, but not when the key is present with `undefined`.
 * A missing IP is common (a mode that has not answered yet, or a rotation still in progress), so
 * every Result that crosses the port goes through here first.
 */
export function wireResult<T extends object>(value: T): T {
  const result = value as T & { ip?: string }
  if (result.ip !== undefined || !("ip" in result)) return value
  const { ip: _ip, ...rest } = result
  return rest as T
}
