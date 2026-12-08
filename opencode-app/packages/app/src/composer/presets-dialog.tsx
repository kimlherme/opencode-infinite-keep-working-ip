import { For, createSignal } from "solid-js"
import { Dialog, DialogBody, DialogHeader, DialogTitleGroup } from "@opencode/ui/dialog"
import { useDialog } from "@opencode/ui/context/dialog"
import { useLanguage } from "@/runtime/i18n/language"
import {
  activePresetId,
  readPresets,
  setActivePreset,
  writePresets,
  type PromptPreset,
} from "./presets"
import "./presets-dialog.css"

const newID = () => {
  const random = globalThis.crypto?.randomUUID?.()

  return random ?? `preset-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`
}

/**
 * The preset picker behind /preset. Picking a row turns it on for every message
 * in this session; the list below it adds the user's own text.
 */
export function DialogPresets() {
  const language = useLanguage()
  const dialog = useDialog()
  const [presets, setPresets] = createSignal<PromptPreset[]>(readPresets())
  const [active, setActive] = createSignal<string | null>(activePresetId())
  const [name, setName] = createSignal("")
  const [text, setText] = createSignal("")

  const choose = (id: string | null) => {
    setActivePreset(id)
    setActive(id)
    dialog.close()
  }

  const remove = (id: string) => {
    const next = presets().filter((preset) => preset.id !== id)

    writePresets(next)
    setPresets(next)

    if (active() !== id) return

    // Deleting the preset that was on turns it off rather than leaving a dangling id.
    setActivePreset(null)
    setActive(null)
  }

  const add = () => {
    const body = text().trim()

    if (!body) return

    const next = [...presets(), { id: newID(), name: name().trim() || body.slice(0, 24), text: body }]

    writePresets(next)
    setPresets(next)
    setName("")
    setText("")
  }

  return (
    <Dialog size="large">
      <DialogHeader>
        <DialogTitleGroup
          title={language.t("composer.presets.title")}
          description={language.t("composer.presets.description")}
        />
      </DialogHeader>
      <DialogBody>
        <div class="presets">
          <button
            type="button"
            class="presets-row"
            data-active={active() === null}
            onClick={() => choose(null)}
          >
            <span class="presets-name">{language.t("composer.presets.none")}</span>
            <span class="presets-text">{language.t("composer.presets.none.description")}</span>
          </button>
          <For each={presets()}>
            {(preset) => (
              <div class="presets-row" data-active={active() === preset.id}>
                <button type="button" class="presets-pick" onClick={() => choose(preset.id)}>
                  <span class="presets-name">{preset.name}</span>
                  <span class="presets-text">{preset.text}</span>
                </button>
                <button
                  type="button"
                  class="presets-remove"
                  aria-label={language.t("composer.presets.remove")}
                  title={language.t("composer.presets.remove")}
                  onClick={() => remove(preset.id)}
                >
                  ×
                </button>
              </div>
            )}
          </For>
          <form
            class="presets-form"
            onSubmit={(event) => {
              event.preventDefault()
              add()
            }}
          >
            <input
              class="presets-input"
              value={name()}
              placeholder={language.t("composer.presets.name")}
              onInput={(event) => setName(event.currentTarget.value)}
            />
            <textarea
              class="presets-input presets-body"
              value={text()}
              rows={4}
              placeholder={language.t("composer.presets.body")}
              onInput={(event) => setText(event.currentTarget.value)}
            />
            <button type="submit" class="presets-add" disabled={!text().trim()}>
              {language.t("composer.presets.add")}
            </button>
          </form>
        </div>
      </DialogBody>
    </Dialog>
  )
}
