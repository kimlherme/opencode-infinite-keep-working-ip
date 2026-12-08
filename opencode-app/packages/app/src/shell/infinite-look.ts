// Custom background image, custom text color and the moving "rainbow" colors of OpenCode Infinite. Everything lives in the renderer:
// the image is stored (downscaled) in localStorage, and the surfaces are made translucent by overriding their color
// variables inline, so the image shows through and the theme keeps working.
const KEY_IMAGE = "infinite-bg"
const KEY_OPACITY = "infinite-bg-opacity"
const KEY_DIALOG_OPACITY = "infinite-dialog-opacity"
const MAX_SIDE = 1920
const KEY_FIT = "infinite-bg-fit"
const KEY_BLUR = "infinite-bg-blur"
const KEY_PAUSED = "infinite-bg-paused"
const KEY_ACCENT = "infinite-accent-color"
const ACCENTS = [
  "--v2-text-text-accent",
  "--v2-text-text-accent-hover",
  "--v2-icon-icon-accent",
  "--v2-icon-icon-accent-hover",
]
// A video is too big for localStorage: KEY_IMAGE then holds this marker and the file lives in IndexedDB.
const VIDEO = "video"
// The layers that paint the window; the rest of the interface sits on top of them. The rainbow theme repaints these.
const SURFACES = ["base", "deep", "layer-01", "layer-02", "layer-03", "layer-04"].map(
  (name) => `--v2-background-bg-${name}`,
)
// Every other solid fill (buttons, fields, chips, selected rows, code, raised and floating cards): without them these
// stayed opaque over a see-through window and stood out.
const FILLS = [
  ...["button-neutral", "accent", "code-path"].map((name) => `--v2-background-bg-${name}`),
  "--background-base",
  "--background-weak",
  "--background-strong",
  "--background-stronger",
  "--input-base",
  ...["base", "base-hover", "base-active", "weak", "weaker", "strong", "hover", "float-base"].map(
    (name) => `--surface-${name}`,
  ),
  ...[
    "base",
    "base-hover",
    "base-active",
    "strong",
    "strong-hover",
    "stronger",
    "stronger-hover",
    "stronger-non-alpha",
  ].map((name) => `--surface-raised-${name}`),
  ...["base", "base-hover", "strong", "strong-hover"].map((name) => `--surface-inset-${name}`),
]
const PAINTED = [...SURFACES, ...FILLS]

// Text tokens by weight: the full color, then the muted and the faint steps mixed from it.
const TEXTS: [string, number][] = [
  ["--v2-text-text-base", 100],
  ["--text-base", 100],
  ["--text-strong", 100],
  ["--text-stronger", 100],
  ["--v2-text-text-muted", 72],
  ["--text-weak", 72],
  ["--v2-text-text-faint", 52],
  ["--text-weaker", 52],
  // The icons sit beside the text and follow it.
  ["--v2-icon-icon-base", 100],
  ["--v2-icon-icon-muted", 72],
  ["--v2-icon-icon-faint", 52],
]
const KEY_TEXT = "infinite-text-color"
const KEY_RAINBOW = "infinite-rainbow"
const KEY_COMPOSER_COLOR = "infinite-composer-color"
const KEY_COMPOSER_OPACITY = "infinite-composer-opacity"
const KEY_COMPOSER_BORDER = "infinite-composer-border"
const KEY_RECOVERY_COLOR = "infinite-recovery-color"
const KEY_RECOVERY_OPACITY = "infinite-recovery-opacity"
export type RainbowTarget = "text" | "background"

const read = (key: string) => {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}

export const getBackground = () => ({
  image: read(KEY_IMAGE) ?? "",
  opacity: clampOpacity(Number(read(KEY_OPACITY) ?? 78)),
  fit: read(KEY_FIT) === "fit" ? ("fit" as const) : ("fill" as const),
  blur: Math.min(100, Math.max(0, Math.round(Number(read(KEY_BLUR) ?? 0)) || 0)),
  paused: read(KEY_PAUSED) === "true",
})

const clampOpacity = (value: number) => (Number.isFinite(value) ? Math.min(100, Math.max(0, Math.round(value))) : 78)

let observer: MutationObserver | undefined
let flowing = false
let lastDrift = -1
// Share of each surface that stays over the background picture; 100 without a picture.
let surfaceAlpha = 100
// Lightness of the rainbow surfaces, in SURFACES order: dark mode, then light mode.
const RAINBOW_SURFACES = { dark: [15, 11, 18, 22, 26, 30], light: [96, 93, 91, 88, 85, 82] }

/** The text color the user picked ("#rrggbb"), or "" for the theme's own. */
export const getTextColor = () => {
  const value = read(KEY_TEXT) ?? ""
  return /^#[0-9a-f]{6}$/i.test(value) ? value : ""
}

/** The color picked for the box where messages are written, or "" for the theme's own. */
export const getComposerColor = () => {
  const value = read(KEY_COMPOSER_COLOR) ?? ""
  return /^#[0-9a-f]{6}$/i.test(value) ? value : ""
}

/** How much of the composer box stays visible, 0 (invisible) to 100. */
export const getComposerOpacity = () => {
  const value = Number(read(KEY_COMPOSER_OPACITY) ?? 100)
  return Number.isFinite(value) ? Math.min(100, Math.max(0, Math.round(value))) : 100
}

// The composer reads this variable; without a picked color or a lower opacity it is left to the theme.
function paintComposer() {
  const root = document.documentElement
  const color = getComposerColor()
  const opacity = getComposerOpacity()
  if (!color && opacity === 100) {
    root.style.removeProperty("--infinite-composer-bg")
    paintComposerBorder(opacity)
    return
  }
  paintComposerBorder(opacity)
  const base = color || "var(--v2-background-bg-base)"
  root.style.setProperty(
    "--infinite-composer-bg",
    opacity === 100 ? base : `color-mix(in srgb, ${base} ${opacity}%, transparent)`,
  )
}

/** The outline picked for the composer box ("#rrggbb"), or "" for none. */
export const getComposerBorder = () => {
  const value = read(KEY_COMPOSER_BORDER) ?? ""
  return /^#[0-9a-f]{6}$/i.test(value) ? value : ""
}

// The outline follows the box's opacity, but never fades below 40% so it stays visible on a see-through box.
function paintComposerBorder(opacity: number) {
  const root = document.documentElement
  const color = getComposerBorder()
  if (!color) {
    root.style.removeProperty("--infinite-composer-outline")
    return
  }
  root.style.setProperty(
    "--infinite-composer-outline",
    `2px solid color-mix(in srgb, ${color} ${Math.max(opacity, 40)}%, transparent)`,
  )
}

export function setComposerBorder(color: string) {
  try {
    if (/^#[0-9a-f]{6}$/i.test(color)) localStorage.setItem(KEY_COMPOSER_BORDER, color)
    else localStorage.removeItem(KEY_COMPOSER_BORDER)
  } catch {}
  paintComposer()
}

export function setComposerColor(color: string) {
  try {
    if (/^#[0-9a-f]{6}$/i.test(color)) localStorage.setItem(KEY_COMPOSER_COLOR, color)
    else localStorage.removeItem(KEY_COMPOSER_COLOR)
  } catch {}
  paintComposer()
}

export function setComposerOpacity(value: number) {
  const next = Number.isFinite(value) ? Math.min(100, Math.max(0, Math.round(value))) : 100
  try {
    localStorage.setItem(KEY_COMPOSER_OPACITY, String(next))
  } catch {}
  paintComposer()
}

/** The color of the box that says the IP is changing, or "" for the theme's danger color. */
export const getRecoveryColor = () => {
  const value = read(KEY_RECOVERY_COLOR) ?? ""
  return /^#[0-9a-f]{6}$/i.test(value) ? value : ""
}

/** How much of the changing-IP box stays visible, 0 (invisible) to 100. */
export const getRecoveryOpacity = () => {
  const value = Number(read(KEY_RECOVERY_OPACITY) ?? 100)
  return Number.isFinite(value) ? Math.min(100, Math.max(0, Math.round(value))) : 100
}

function paintRecovery() {
  const root = document.documentElement
  const color = getRecoveryColor()
  const opacity = getRecoveryOpacity()
  if (!color && opacity === 100) {
    root.style.removeProperty("--infinite-recovery-bg")
    root.style.removeProperty("--infinite-recovery-border")
    return
  }
  const base = color || "var(--v2-state-bg-danger)"
  const border = color || "var(--v2-state-border-danger)"
  const mix = (value: string) => (opacity === 100 ? value : `color-mix(in srgb, ${value} ${opacity}%, transparent)`)
  root.style.setProperty("--infinite-recovery-bg", mix(base))
  root.style.setProperty("--infinite-recovery-border", mix(border))
}

export function setRecoveryColor(color: string) {
  try {
    if (/^#[0-9a-f]{6}$/i.test(color)) localStorage.setItem(KEY_RECOVERY_COLOR, color)
    else localStorage.removeItem(KEY_RECOVERY_COLOR)
  } catch {}
  paintRecovery()
}

export function setRecoveryOpacity(value: number) {
  const next = Number.isFinite(value) ? Math.min(100, Math.max(0, Math.round(value))) : 100
  try {
    localStorage.setItem(KEY_RECOVERY_OPACITY, String(next))
  } catch {}
  paintRecovery()
}

// One color for every text weight; undefined gives the theme's colors back.
function paintText(color: string | undefined) {
  const root = document.documentElement
  for (const [name, share] of TEXTS) {
    if (!color) root.style.removeProperty(name)
    else root.style.setProperty(name, share === 100 ? color : `color-mix(in srgb, ${color} ${share}%, transparent)`)
  }
}

/** Saves the picked text color ("" removes it). In the rainbow theme a picked color stops the text from flowing. */
export function setTextColor(color: string) {
  try {
    if (/^#[0-9a-f]{6}$/i.test(color)) localStorage.setItem(KEY_TEXT, color)
    else localStorage.removeItem(KEY_TEXT)
  } catch {}
  paintText(getTextColor() || undefined)
}

/** Paints the stored image or video (or removes it) and re-reads the surface colors, which change with the theme. */
export function applyBackground() {
  paintComposer()
  paintRecovery()
  paintAccent()
  const root = document.documentElement
  const look = getBackground()
  for (const name of PAINTED) root.style.removeProperty(name)
  // body and #root paint the same deep color under everything; without a picture they keep it.
  const frame = [document.body, document.getElementById("root")]
  for (const element of frame) element?.style.setProperty("background-color", look.image ? "transparent" : "")
  surfaceAlpha = 100
  // The settings window repaints every fill from its solid color at the window opacity.
  const solid = getComputedStyle(root)
  paintSettings(PAINTED.map((name) => [name, solid.getPropertyValue(name).trim()]))
  paintWallpaper(look)
  // Two translucent layers (window and panel) stack over the picture, so each one gets the alpha that adds up to the setting.
  const alpha = Math.round((1 - Math.sqrt(1 - look.opacity / 100)) * 100)
  paintStickyFills(Boolean(look.image) && alpha < 100)
  if (!look.image) return
  surfaceAlpha = alpha
  for (const name of PAINTED) {
    const value = solid.getPropertyValue(name).trim()
    if (value) root.style.setProperty(name, `color-mix(in srgb, ${value} ${alpha}%, transparent)`)
  }
}

// Sticky timeline headers paint bg-base over a panel that is already bg-base. Over a picture both are translucent, so
// they stack into dark bars across it; there the headers go clear, as in Rune, and content shows under a stuck header.
export const STICKY_FILLS = [
  '[data-slot="session-turn-diffs-header"]',
  '[data-component="collapsed-tool-group"] > [data-component="collapsible"].tool-collapsible > [data-slot="collapsible-trigger"][aria-expanded="true"]',
  ':is([data-component="edit-tool"], [data-component="write-tool"], [data-component="apply-patch-tool"]) > [data-component="collapsible"] > [data-slot="collapsible-trigger"]:is([aria-expanded="true"], [data-locked])',
  '[data-component="accordion"][data-scope="apply-patch"] [data-slot="accordion-header"]',
  '[data-slot="session-review-change-summary"]',
]

export function paintStickyFills(clear: boolean) {
  const existing = document.getElementById("infinite-sticky-look")
  if (!clear) {
    existing?.remove()
    return
  }
  if (existing) return
  const style = Object.assign(document.createElement("style"), { id: "infinite-sticky-look" })
  style.textContent = `${STICKY_FILLS.join(", ")} { background-color: transparent !important; } .session-header-fade { background: none !important; }`
  document.head.appendChild(style)
}

function paintSettings(fills: string[][]) {
  const alpha = getDialogOpacity()
  const style =
    document.getElementById("infinite-settings-look") ??
    document.head.appendChild(Object.assign(document.createElement("style"), { id: "infinite-settings-look" }))
  style.textContent = `.infinite-settings {${fills
    .filter(([, value]) => value)
    .map(([name, value]) => `${name}: color-mix(in srgb, ${value} ${alpha}%, transparent);`)
    .join("")}}`
}

// One fixed layer under the whole app holds the picture or the looping, muted video, so both can be blurred and fitted.
function paintWallpaper(look: ReturnType<typeof getBackground>) {
  const existing = document.getElementById("infinite-wallpaper")
  if (!look.image) {
    existing?.remove()
    return
  }
  const tag = look.image === VIDEO ? "VIDEO" : "DIV"
  if (existing && existing.tagName !== tag) existing.remove()
  const layer = document.getElementById("infinite-wallpaper") ?? createLayer(tag)
  Object.assign(layer.style, {
    position: "fixed",
    inset: look.blur ? `-${look.blur / 2}px` : "0",
    zIndex: "-1",
    pointerEvents: "none",
    filter: look.blur ? `blur(${look.blur / 5}px)` : "",
    backgroundImage: tag === "DIV" ? `url("${look.image}")` : "",
    backgroundSize: look.fit === "fit" ? "contain" : "cover",
    backgroundPosition: "center",
    backgroundRepeat: "no-repeat",
    objectFit: look.fit === "fit" ? "contain" : "cover",
    width: look.blur ? `calc(100% + ${look.blur}px)` : "100%",
    height: look.blur ? `calc(100% + ${look.blur}px)` : "100%",
  })
  if (!(layer instanceof HTMLVideoElement)) return
  if (layer.src) {
    if (look.paused) layer.pause()
    else void layer.play().catch(() => {})
    return
  }
  Object.assign(layer, { muted: true, loop: true, autoplay: !look.paused, playsInline: true })
  void loadVideo().then((blob) => {
    if (blob && layer.isConnected && !layer.src) layer.src = URL.createObjectURL(blob)
  })
}

/** Saves a picked image: shrunk to 1920 px and stored as JPEG so it fits in localStorage. A GIF is kept as it is so it
 * still moves. Returns an error text on failure. */
export async function setBackgroundFile(file: File): Promise<string | undefined> {
  if (file.type.startsWith("video/")) {
    const saved = await saveVideo(file).then(
      () => true,
      () => false,
    )
    if (!saved) return "Could not keep that video in the app's storage."
    document.getElementById("infinite-wallpaper")?.remove()
    try {
      localStorage.setItem(KEY_IMAGE, VIDEO)
    } catch {}
    applyBackground()
    return
  }
  if (!file.type.startsWith("image/")) return "That file is not an image or a video."
  if (file.type === "image/gif") {
    try {
      localStorage.setItem(KEY_IMAGE, await readDataUrl(file))
    } catch {
      return "Could not use that GIF (GIFs are kept as they are, so they must be under about 3 MB)."
    }
    applyBackground()
    return
  }
  try {
    const bitmap = await createImageBitmap(file)
    const scale = Math.min(1, MAX_SIDE / Math.max(bitmap.width, bitmap.height))
    const canvas = document.createElement("canvas")
    canvas.width = Math.max(1, Math.round(bitmap.width * scale))
    canvas.height = Math.max(1, Math.round(bitmap.height * scale))
    canvas.getContext("2d")!.drawImage(bitmap, 0, 0, canvas.width, canvas.height)
    bitmap.close()
    localStorage.setItem(KEY_IMAGE, canvas.toDataURL("image/jpeg", 0.85))
  } catch {
    return "Could not use that image (too big for the app's storage, or not a readable picture)."
  }
  applyBackground()
}

const readDataUrl = (file: File) =>
  new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result))
    reader.onerror = () => reject(reader.error)
    reader.readAsDataURL(file)
  })

export function clearBackground() {
  try {
    localStorage.removeItem(KEY_IMAGE)
  } catch {}
  void saveVideo(undefined).catch(() => {})
  applyBackground()
}

export function setBackgroundPaused(paused: boolean) {
  try {
    localStorage.setItem(KEY_PAUSED, String(paused))
  } catch {}
  applyBackground()
}

/** The color picked for links, highlights and accented icons ("#rrggbb"), or "" for the theme's. */
export const getAccentColor = () => {
  const value = read(KEY_ACCENT) ?? ""
  return /^#[0-9a-f]{6}$/i.test(value) ? value : ""
}

export function setAccentColor(color: string) {
  try {
    if (/^#[0-9a-f]{6}$/i.test(color)) localStorage.setItem(KEY_ACCENT, color)
    else localStorage.removeItem(KEY_ACCENT)
  } catch {}
  paintAccent()
}

function paintAccent() {
  const root = document.documentElement
  const color = getAccentColor()
  for (const name of ACCENTS) {
    if (color) root.style.setProperty(name, color)
    else root.style.removeProperty(name)
  }
}

// The look's settings under the names the Rune app's look file uses, so a saved look moves between the two apps.
const LOOK_FILE: [string, string][] = [
  ["dialogOpacity", KEY_DIALOG_OPACITY],
  ["bgOpacity", KEY_OPACITY],
  ["bgBlur", KEY_BLUR],
  ["bgFit", KEY_FIT],
  ["bgPaused", KEY_PAUSED],
  ["textColor", KEY_TEXT],
  ["accentColor", KEY_ACCENT],
  ["composerColor", KEY_COMPOSER_COLOR],
  ["composerOpacity", KEY_COMPOSER_OPACITY],
  ["composerBorder", KEY_COMPOSER_BORDER],
  ["recoveryColor", KEY_RECOVERY_COLOR],
  ["recoveryOpacity", KEY_RECOVERY_OPACITY],
  ["rainbowTarget", KEY_RAINBOW],
]

/** Downloads every look setting as JSON. The background file itself is not included. */
export function exportLook() {
  const look = Object.fromEntries(
    LOOK_FILE.flatMap(([name, key]) => {
      const value = read(key)
      if (value === null) return []
      const number = Number(value)
      return [
        [
          name,
          value === "true" || value === "false"
            ? value === "true"
            : value !== "" && Number.isFinite(number)
              ? number
              : value,
        ],
      ]
    }),
  )
  const link = Object.assign(document.createElement("a"), {
    href: URL.createObjectURL(new Blob([JSON.stringify(look, null, 2)], { type: "application/json" })),
    download: "opencode-look.json",
  })
  link.click()
  setTimeout(() => URL.revokeObjectURL(link.href), 1000)
}

/** Applies a look file saved by Export (here or in Rune). Every value is checked again when it is read. */
export async function importLook(file: File): Promise<string | undefined> {
  const look = await file
    .text()
    .then((text) => JSON.parse(text) as unknown)
    .catch(() => undefined)
  if (!look || typeof look !== "object" || Array.isArray(look)) return "That file is not a saved look."
  const values = look as Record<string, unknown>
  try {
    for (const [name, key] of LOOK_FILE) {
      const value = values[name]
      if (typeof value === "string" || typeof value === "number" || typeof value === "boolean")
        localStorage.setItem(key, String(value))
    }
  } catch {
    return "Could not apply that look."
  }
  restoreLook()
}

/** Back to the default look; the background picture or video stays. */
export function resetLook() {
  try {
    for (const [, key] of LOOK_FILE) localStorage.removeItem(key)
  } catch {}
  restoreLook()
}

export function setBackgroundFit(fit: "fill" | "fit") {
  try {
    localStorage.setItem(KEY_FIT, fit)
  } catch {}
  applyBackground()
}

/** 0 (sharp) to 100; 100 is a 20 px blur. */
export function setBackgroundBlur(value: number) {
  try {
    localStorage.setItem(KEY_BLUR, String(Math.min(100, Math.max(0, Math.round(value) || 0))))
  } catch {}
  applyBackground()
}

function createLayer(tag: string) {
  const layer = Object.assign(document.createElement(tag.toLowerCase()), { id: "infinite-wallpaper" })
  document.body.prepend(layer)
  return layer
}

// The video file, kept whole in IndexedDB (one record); undefined removes it.
function videoStore<T>(run: (store: IDBObjectStore) => IDBRequest<T>) {
  return new Promise<T>((resolve, reject) => {
    const open = indexedDB.open("infinite-look", 1)
    open.onupgradeneeded = () => open.result.createObjectStore("files")
    open.onerror = () => reject(open.error)
    open.onsuccess = () => {
      const request = run(open.result.transaction("files", "readwrite").objectStore("files"))
      request.onsuccess = () => resolve(request.result)
      request.onerror = () => reject(request.error)
    }
  })
}
const saveVideo = (file: Blob | undefined) =>
  file ? videoStore((store) => store.put(file, "background")) : videoStore((store) => store.delete("background"))
const loadVideo = () => videoStore<Blob | undefined>((store) => store.get("background")).catch(() => undefined)

/** How much of the settings window stays solid, 0 to 100. */
export const getDialogOpacity = () => clampOpacity(Number(read(KEY_DIALOG_OPACITY) ?? 95))

export function setDialogOpacity(value: number) {
  try {
    localStorage.setItem(KEY_DIALOG_OPACITY, String(clampOpacity(value)))
  } catch {}
  applyBackground()
}

export function setBackgroundOpacity(value: number) {
  try {
    localStorage.setItem(KEY_OPACITY, String(clampOpacity(value)))
  } catch {}
  applyBackground()
}

/** What the rainbow theme moves: only the text, or only the background. Text is the default. */
export const getRainbow = (): RainbowTarget => (read(KEY_RAINBOW) === "background" ? "background" : "text")

/** Saves the rainbow target and puts the look back, so the change is seen at once. */
export function setRainbow(target: RainbowTarget) {
  try {
    localStorage.setItem(KEY_RAINBOW, target)
  } catch {}
  restoreLook()
}

// Back to the theme's own text and background; the rainbow starts again on the next tick if the theme is still rainbow.
function restoreLook() {
  lastDrift = -1
  paintText(getTextColor() || undefined)
  applyBackground()
}

// One degree every half second (a full turn in three minutes) so the change is slow enough to read over; a still page
// when the user asks for less motion.
function tickRainbow() {
  const root = document.documentElement
  if (root.dataset.theme !== "rainbow") {
    if (!flowing) return
    flowing = false
    restoreLook()
    return
  }
  flowing = true
  const dark = root.dataset.colorScheme === "dark"
  const drift = Math.floor(Date.now() / 500) % 360
  if (drift === lastDrift) return
  lastDrift = drift
  if (getRainbow() === "background") {
    RAINBOW_SURFACES[dark ? "dark" : "light"].forEach((light, index) => {
      const surface = `hsl(${drift} ${dark ? 60 : 80}% ${light}%)`
      root.style.setProperty(
        SURFACES[index]!,
        surfaceAlpha === 100 ? surface : `color-mix(in srgb, ${surface} ${surfaceAlpha}%, transparent)`,
      )
    })
    return
  }
  // The text takes the opposite hue of the background, lighter (darker in light mode), so it stays readable.
  if (!getTextColor()) paintText(`hsl(${(drift + 180) % 360} 90% ${dark ? 82 : 26}%)`)
}

/** Starts both effects once; the theme machine changes data-theme / data-color-scheme and the style element on every switch. */
export function initLook() {
  if (observer) return
  paintComposer()
  paintRecovery()
  applyBackground()
  paintText(getTextColor() || undefined)
  observer = new MutationObserver(() => applyBackground())
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-color-scheme"] })
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return
  setInterval(tickRainbow, 90)
}
