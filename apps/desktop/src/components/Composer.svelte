<script lang="ts">
import { MAX_TEXT_BYTES } from '../generated/desktop-contract';
import Button from './Button.svelte';
import FieldDescription from './FieldDescription.svelte';
import Icon from './Icon.svelte';
import Kbd from './Kbd.svelte';
import KbdGroup from './KbdGroup.svelte';
import Textarea from './Textarea.svelte';

let {
  draft,
  bytes,
  canSubmit,
  canSave,
  feedback,
  onedit,
  onsubmit,
  onsave,
}: {
  draft: string;
  bytes: number;
  canSubmit: boolean;
  canSave: boolean;
  feedback: string;
  onedit: (text: string) => void;
  onsubmit: () => void;
  onsave: () => void;
} = $props();

let attempted = $state(false);
const overLimit = $derived(bytes > MAX_TEXT_BYTES);
const validation = $derived(
  overLimit
    ? 'Draft exceeds 16 KiB UTF-8.'
    : feedback ||
        (attempted && !canSubmit
          ? 'Sending is unavailable. Your draft is still here.'
          : ''),
);

function send() {
  if (!canSubmit) {
    attempted = true;
    return;
  }
  attempted = false;
  onsubmit();
}

function keydown(event: KeyboardEvent) {
  if (event.key !== 'Enter' || event.shiftKey || event.isComposing) return;
  event.preventDefault();
  if (!event.repeat) send();
}
</script>

<form
  class="composer"
  aria-label="Draft composer"
  onsubmit={(event) => {
    event.preventDefault();
    send();
  }}
>
  <Textarea
    id="draft"
    rows={3}
    value={draft}
    onkeydown={keydown}
    placeholder="Write a message"
    aria-label="Message"
    aria-invalid={overLimit}
    aria-describedby="draft-keyboard draft-feedback"
    oninput={(event) => {
      attempted = false;
      onedit(event.currentTarget.value);
    }}
  />
  <div class="composer-footer">
    <FieldDescription id="draft-keyboard" class="keyboard-hints">
      <span class="shortcut"><Kbd>Enter</Kbd> to send</span>
      <span class="shortcut"
        ><KbdGroup><Kbd>Shift</Kbd>{' + '}<Kbd>Enter</Kbd></KbdGroup> for a new
        line</span
      >
    </FieldDescription>
    <div class="actions">
      <Button disabled={!canSave} onclick={onsave} cut="none"
        >Save draft</Button
      >
      <Button variant="primary" type="submit" disabled={!canSubmit}
        >Send <Icon name="arrow-right" /></Button
      >
    </div>
  </div>
  <p
    id="draft-feedback"
    class="feedback"
    role="status"
    data-invalid={overLimit}
  >
    {validation}
  </p>
</form>

<style>
.composer {
  --yokai-field-max-height: clamp(5rem, 22dvh, 14rem);
  display: grid;
  gap: 0.55rem;
  border: 1px solid var(--yokai-line);
  border-top-width: var(--yokai-stroke-thin);
  border-radius: 0.15rem;
  padding: 0.75rem;
  background: var(--yokai-raised);
}
.composer-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem 0.85rem;
}
.composer-footer :global(.keyboard-hints) {
  display: flex;
  flex-wrap: wrap;
  gap: 0.3rem 0.75rem;
}
.shortcut {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
}
.actions {
  display: flex;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin-inline-start: auto;
}
.feedback {
  color: var(--yokai-accent);
  font-size: var(--text-yokai-sm);
}
.feedback:empty {
  margin-top: -0.55rem;
}
.feedback[data-invalid="true"] {
  color: var(--yokai-danger-hi);
}
@media (max-height: 34rem) {
  .composer {
    --yokai-field-min-height: 3.25rem;
  }
}
</style>
