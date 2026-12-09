<script lang="ts">
import { onMount } from 'svelte';
import { desktop, hasNativeHost } from './bridge';
import {
  MAX_TEXT_BYTES,
  type ViewSnapshot,
} from './generated/desktop-contract';
import Composer from './components/Composer.svelte';
import Button from './components/Button.svelte';
import ConnectionStatus from './components/ConnectionStatus.svelte';
import Conversation from './components/Conversation.svelte';
import FirstRun from './components/FirstRun.svelte';

type Action =
  | 'connect'
  | 'submit'
  | 'cancel'
  | 'reconcile'
  | 'saveDraft'
  | 'createInstance'
  | 'checkSetup';

let snapshot = $state.raw<ViewSnapshot | null>(null);
let draft = $state('');
let actionBusy = $state(false);
let nativeAvailable = $state(false);
let degraded = $state(false);
let visibleSnapshot = $state(false);
let visibilityGeneration = 0;
let feedback = $state('');
const encoder = new TextEncoder();
let draftEdited = false;
let editVersion = 0;
let mounted = false;
let poll: Promise<void> | null = null;
let lastPoll = -Infinity;

let bytes = $derived(encoder.encode(draft).length);
let canSubmit = $derived(
  nativeAvailable &&
    !degraded &&
    visibleSnapshot &&
    snapshot?.availability.submit === true &&
    !actionBusy &&
    bytes <= MAX_TEXT_BYTES &&
    draft.trim().length > 0,
);
let canSave = $derived(
  nativeAvailable &&
    !degraded &&
    snapshot?.availability.save_draft === true &&
    !actionBusy &&
    bytes <= MAX_TEXT_BYTES,
);

function apply(next: ViewSnapshot) {
  snapshot = next;
  degraded = false;
  if (!draftEdited) draft = next.draft;
}

function edit(text: string) {
  draft = text;
  draftEdited = true;
  editVersion += 1;
  feedback = '';
}

async function readSnapshot() {
  const generation = visibilityGeneration;
  try {
    const next = await desktop.snapshot();
    if (mounted && !document.hidden && generation === visibilityGeneration) {
      apply(next);
      visibleSnapshot = true;
    }
  } catch {
    if (mounted && generation === visibilityGeneration) degraded = true;
  } finally {
    poll = null;
  }
}

function pollVisible() {
  const now = performance.now();
  if (
    mounted &&
    !document.hidden &&
    nativeAvailable &&
    !poll &&
    !actionBusy &&
    now - lastPoll >= 125
  ) {
    lastPoll = now;
    poll = readSnapshot();
  }
}

function visibilityChanged() {
  visibilityGeneration += 1;
  visibleSnapshot = false;
  lastPoll = -Infinity;
  pollVisible();
}

onMount(() => {
  mounted = true;
  nativeAvailable = hasNativeHost();
  const timer = window.setInterval(pollVisible, 125);
  document.addEventListener('visibilitychange', visibilityChanged);
  pollVisible();
  return () => {
    mounted = false;
    window.clearInterval(timer);
    document.removeEventListener('visibilitychange', visibilityChanged);
  };
});

async function act(action: Action) {
  if (actionBusy || !nativeAvailable || degraded) return;
  actionBusy = true;
  feedback = '';
  const text = draft;
  const cancelSubmit = snapshot?.availability.cancel
    ? snapshot.pending?.submit_command_id
    : undefined;
  const version = editVersion;
  try {
    await poll;
    if (!mounted || degraded) return;
    const allowed = snapshot?.availability;
    let next: ViewSnapshot;
    switch (action) {
      case 'createInstance':
        if (!allowed?.create_instance) return;
        next = await desktop.createInstance();
        break;
      case 'checkSetup':
        if (!allowed?.check_setup) return;
        next = await desktop.checkSetup();
        break;
      case 'connect':
        if (!allowed?.connect) return;
        next = await desktop.connect();
        break;
      case 'submit':
        if (
          !allowed?.submit ||
          !visibleSnapshot ||
          document.hidden ||
          !text.trim() ||
          encoder.encode(text).length > MAX_TEXT_BYTES
        )
          return;
        next = await desktop.submit({ text });
        break;
      case 'reconcile':
        if (!allowed?.reconcile) return;
        next = await desktop.reconcile();
        break;
      case 'cancel':
        if (!cancelSubmit || !visibleSnapshot || document.hidden) return;
        next = await desktop.cancel(cancelSubmit);
        break;
      case 'saveDraft':
        if (
          !allowed?.save_draft ||
          encoder.encode(text).length > MAX_TEXT_BYTES
        )
          return;
        next = await desktop.saveDraft({ text });
        break;
    }
    if (!mounted) return;
    const saved = action === 'saveDraft' && next.draft === text;
    const tracked =
      action === 'submit' &&
      next.pending?.prompt === text &&
      next.pending.phase !== 'definitely_rejected';
    if ((saved || tracked) && editVersion === version && !next.failure)
      draftEdited = false;
    apply(next);
  } catch {
    if (!mounted) return;
    degraded = true;
    feedback =
      action === 'submit'
        ? 'The host did not confirm the action. Check the original message before sending again.'
        : 'The host could not confirm the action.';
  } finally {
    actionBusy = false;
  }
}
</script>

<main
  class="desktop"
  aria-label={snapshot?.setup ? 'Yokai first run' : 'Yokai conversation'}
>
  <header class="titlebar">
    <span class="yokai-mark" aria-hidden="true"></span>
    <h1>Yokai</h1>
  </header>
  {#if snapshot?.setup}
    <FirstRun
      state={snapshot.setup}
      create={snapshot.availability.create_instance && !degraded && !actionBusy}
      check={snapshot.availability.check_setup && !degraded && !actionBusy}
      failed={snapshot.failure !== null || degraded}
      oncreate={() => void act('createInstance')}
      oncheck={() => void act('checkSetup')}
    />
  {:else}
    <div class="chat-pane">
      <h2 class="conversation-title" id="conversation-title">Conversation</h2>
      <Conversation {snapshot} />
      <div class="input-dock">
        <div class="chat-column">
          <ConnectionStatus
            {snapshot}
            {nativeAvailable}
            {degraded}
            {actionBusy}
            onconnect={() => void act('connect')}
            onreconcile={() => void act('reconcile')}
          />
          {#if snapshot?.availability.cancel && visibleSnapshot && !degraded}
            <Button disabled={actionBusy} onclick={() => void act('cancel')}>Cancel</Button>
          {/if}
          {#if snapshot?.cancel_already_completed}
            <p role="status">Already completed</p>
          {/if}
          <Composer
            {draft}
            {bytes}
            {canSubmit}
            {canSave}
            {feedback}
            onedit={edit}
            onsubmit={() => void act('submit')}
            onsave={() => void act('saveDraft')}
          />
        </div>
      </div>
    </div>
  {/if}
</main>

<style>
.conversation-title {
  padding: 0.75rem 1.25rem 0.2rem;
  font:
    italic 900 var(--text-yokai-lg) / var(--text-yokai-lg--line-height)
    var(--font-yokai);
}

@media (max-width: 34rem) {
  .conversation-title {
    padding-inline: 0.8rem;
  }
}
@media (max-height: 34rem) {
  .conversation-title {
    padding-top: 0.35rem;
  }
}
</style>
