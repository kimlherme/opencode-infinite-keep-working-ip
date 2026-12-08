import { For, onMount, Show } from 'solid-js'
import { createStore } from 'solid-js/store'
import { Dialog, DialogBody, DialogHeader, DialogTitleGroup } from '@opencode/ui/dialog'
import { usePlatform, type InfiniteAgentsMd } from '@/runtime/platform/platform'

const chip = (active: boolean) =>
  `px-3.5 py-1.5 rounded-xl text-13-regular transition-colors disabled:opacity-50 ${active ? 'bg-v2-background-bg-accent text-v2-text-text-base' : 'bg-v2-background-bg-layer-02 text-v2-text-text-muted hover:bg-v2-overlay-simple-overlay-hover'}`
const field =
  'w-full px-3.5 py-2.5 rounded-xl text-13-regular bg-v2-background-bg-layer-02 text-v2-text-text-base border border-v2-border-border-muted focus:outline-none focus:border-v2-background-bg-accent'

const empty: InfiniteAgentsMd = {
  enabled: false,
  custom: false,
  content: '',
  default: '',
  max: 750000,
  maxPresets: 20,
  file: '',
  active: 'default',
  localFolder: '',
  bundled: [],
  presets: [],
}

/** A custom AGENTS.md profile every request carries while it is on, plus presets: some bundled
 * read-only from the repository's shared `agents/` folder, some kept on this computer. */
export function AgentsMdDialog() {
  const infinite = usePlatform().infinite
  const [state, setState] = createStore({
    ready: false,
    saved: empty,
    draft: '',
    name: '',
    busy: false,
    note: { ok: true, text: '' },
  })

  let editor: HTMLTextAreaElement | undefined

  // Every call answers the whole state, so the dialog never keeps its own copy of what the core owns.
  const apply = (next: InfiniteAgentsMd) => {
    setState({ ready: true, saved: next, draft: next.content })
    // A fresh value puts the caret at the end; show the head of the instruction set instead.
    queueMicrotask(() => {
      if (editor) editor.scrollTop = 0
    })
  }

  const run = async (body: () => Promise<InfiniteAgentsMd>, text = '') => {
    if (!infinite || state.busy) return
    setState('busy', true)
    try {
      apply(await body())
      setState('note', { ok: true, text })
    } catch (error) {
      setState('note', { ok: false, text: error instanceof Error ? error.message : String(error) })
    }
    setState('busy', false)
  }

  onMount(() => {
    void run(() => infinite!.agentsMdState())
  })

  const pick = (id: string) => run(() => infinite!.agentsMdSelectPreset(id))
  const save = () => run(() => infinite!.agentsMdSavePreset(state.name.trim(), state.draft), 'Preset saved.')
  const remove = (id: string) => run(() => infinite!.agentsMdDeletePreset(id), 'Preset removed.')

  return (
    <Show when={infinite}>
      <Dialog size='wide'>
        <DialogHeader>
          <DialogTitleGroup
            title='AGENTS.md'
            description='A custom project instruction set every request carries while it is on, separate from the workspace AGENTS.md.'
          />
        </DialogHeader>
        <DialogBody class='min-h-0'>
          <div class='flex flex-col gap-4 flex-1 min-h-0 px-6 pb-6 pt-2'>
            <div class='flex items-center gap-3 flex-wrap'>
              <button
                type='button'
                class={chip(state.saved.enabled)}
                disabled={state.busy}
                onClick={() => {
                  // Turning it on or off keeps the edits not saved yet.
                  const draft = state.draft
                  void run(() => infinite!.agentsMdSetEnabled(!state.saved.enabled)).then(() => setState('draft', draft))
                }}
              >
                {state.saved.enabled ? 'On' : 'Off'}
              </button>
              <span class='text-13-regular text-v2-text-text-base'>
                {state.saved.enabled ? 'Every request carries this instruction set.' : 'Nothing is added to requests.'}
              </span>
            </div>

            <div class='flex items-center gap-2 flex-wrap'>
              <button type='button' class={chip(state.saved.active === 'default')} disabled={state.busy} onClick={() => void pick('default')}>
                Default
              </button>
              <For each={state.saved.bundled}>
                {(preset) => (
                  <button
                    type='button'
                    class={chip(state.saved.active === preset.id)}
                    disabled={state.busy}
                    title={preset.id.startsWith('local:') ? 'From your own agents-md/custom folder.' : "From the repository's shared agents/ folder."}
                    onClick={() => void pick(preset.id)}
                  >
                    {preset.name}
                  </button>
                )}
              </For>
              <For each={state.saved.presets}>
                {(preset) => (
                  <button type='button' class={chip(state.saved.active === preset.id)} disabled={state.busy} onClick={() => void pick(preset.id)}>
                    {preset.name}
                  </button>
                )}
              </For>
              <span class='text-12-regular text-v2-text-text-faint'>{`${state.saved.presets.length} of ${state.saved.maxPresets} saved`}</span>
            </div>
            <Show when={state.saved.localFolder}>
              <p class='text-12-regular text-v2-text-text-faint font-mono truncate'>
                Drop a .md file here for your own preset: {state.saved.localFolder}
              </p>
            </Show>

            <textarea
              ref={editor}
              class={`${field} font-mono resize-none flex-1 min-h-[140px]`}
              spellcheck={false}
              autocomplete='off'
              value={state.draft}
              onInput={(event) => setState('draft', event.currentTarget.value)}
            />

            <div class='flex items-center gap-3 flex-wrap'>
              <button type='button' class={chip(true)} disabled={state.busy || !state.draft.trim()} onClick={() => void run(() => infinite!.agentsMdSetContent(state.draft), 'Applied.')}>
                Apply
              </button>
              <button type='button' class={chip(false)} disabled={state.busy} onClick={() => setState('draft', state.saved.content)}>
                Discard
              </button>
              <button type='button' class={chip(false)} disabled={state.busy} onClick={() => void run(() => infinite!.agentsMdReset(), 'Cleared.')}>
                Clear
              </button>
              <span class='text-12-regular text-v2-text-text-faint font-mono'>{`${state.draft.length} / ${state.saved.max}`}</span>
            </div>

            <div class='flex flex-col gap-2'>
              <h3 class='text-13-medium text-v2-text-text-base'>Saved presets</h3>
              <div class='flex items-center gap-2'>
                <input
                  class={field}
                  placeholder='Name this instruction set'
                  maxLength={80}
                  value={state.name}
                  onInput={(event) => setState('name', event.currentTarget.value)}
                />
                <button type='button' class={chip(true)} disabled={state.busy || !state.name.trim() || !state.draft.trim()} onClick={() => void save()}>
                  Save
                </button>
              </div>
              <span class='text-12-regular text-v2-text-text-faint'>Saving the same name replaces it.</span>
              <div class='flex flex-col gap-2 max-h-[132px] overflow-y-auto' data-scrollable>
              <For each={state.saved.presets}>
                {(preset) => (
                  <div class='flex items-center gap-3 rounded-xl border border-v2-border-border-muted bg-v2-background-bg-layer-01 px-4 py-3'>
                    <div class='flex flex-col gap-0.5 min-w-0 flex-1'>
                      <span class='text-13-medium text-v2-text-text-base'>{preset.name}</span>
                      <span class='text-12-regular text-v2-text-text-faint'>{`${preset.length.toLocaleString()} characters`}</span>
                    </div>
                    <button type='button' class={chip(false)} disabled={state.busy} onClick={() => void pick(preset.id)}>
                      Use
                    </button>
                    <button type='button' class={chip(false)} disabled={state.busy} onClick={() => void remove(preset.id)}>
                      Remove
                    </button>
                  </div>
                )}
              </For>
              </div>
            </div>

            <Show when={state.note.text}>
              <span class='flex items-center gap-2 min-w-0 text-12-regular text-v2-text-text-muted' role='status'>
                <span class='size-2 shrink-0 rounded-full' classList={{ 'bg-green-500': state.note.ok, 'bg-v2-state-fg-danger': !state.note.ok }} />
                <span class='truncate'>{state.note.text}</span>
              </span>
            </Show>
            <Show when={state.saved.file}>
              <p class='text-12-regular text-v2-text-text-faint font-mono truncate'>{state.saved.file}</p>
            </Show>
          </div>
        </DialogBody>
      </Dialog>
    </Show>
  )
}
