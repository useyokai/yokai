<script lang="ts">
import type { ViewSnapshot } from '../generated/desktop-contract';
import { pendingLabel } from '../view';
import Avatar from './Avatar.svelte';
import Bubble from './Bubble.svelte';
import CopyMessage from './CopyMessage.svelte';
import Marker from './Marker.svelte';
import Message from './Message.svelte';
import MessageScroller from './MessageScroller.svelte';

let { snapshot }: { snapshot: ViewSnapshot | null } = $props();
const conversation = $derived(snapshot?.conversation);
const pending = $derived(snapshot?.pending);
</script>

{#snippet avatar()}
  <Avatar size="sm">
    <span class="yokai-mark avatar-mark" aria-hidden="true"></span>
  </Avatar>
{/snippet}

<MessageScroller labelledBy="conversation-title">
  <div class="chat-column transcript">
    {#if conversation && (!conversation.at_history_end || conversation.history_trimmed)}
      <Marker variant="separator"
        >This view shows part of the conversation history.</Marker
      >
    {/if}
    {#each conversation?.committed ?? [] as turn (turn.message_id)}
      {@const status = turn.failed ? 'Failed' : 'Cancelled'}
      <div class="turn" role="group" aria-label={turn.reply === null ? `${status} exchange` : 'Committed exchange'}>
        <Message align="end" speaker="You">
          <Bubble><p class="message-text">{turn.prompt}</p></Bubble>
          {#snippet footer()}
            <CopyMessage text={turn.prompt} />
          {/snippet}
        </Message>
        {#if turn.reply !== null}
          {@const reply = turn.reply}
          <Message speaker="Yokai" {avatar}>
            <p class="message-text reply-text">{reply}</p>
            {#snippet footer()}
              <CopyMessage text={reply} />
            {/snippet}
          </Message>
        {:else}
          <p class="pending-phase">{status}</p>
        {/if}
        {#if turn.truncated}
          <p class="pending-phase">Preview shortened</p>
        {/if}
      </div>
    {/each}
    {#if pending}
      <div class="turn" role="group" aria-label="Original pending exchange">
        <Message align="end" speaker="You">
          <Bubble variant="outline"
            ><p class="message-text">{pending.prompt}</p></Bubble
          >
          {#snippet footer()}
            <span class="pending-phase">{pendingLabel[pending.phase]}</span>
          {/snippet}
        </Message>
        {#if pending.provisional_reply !== null}
          <Message speaker="Yokai" {avatar}>
            <div class="provisional-reply">
              <p class="provisional-label">Provisional response</p>
              <p class="message-text reply-text">{pending.provisional_reply}</p>
            </div>
          </Message>
        {/if}
      </div>
    {:else if !conversation?.committed.length}
      <div class="empty">
        <h2>Start a conversation</h2>
      </div>
    {/if}
  </div>
</MessageScroller>

<style>
.transcript,
.turn {
  display: grid;
  gap: 1.1rem;
}
.transcript {
  padding-block: 1.05rem 1.4rem;
}
.message-text {
  white-space: pre-wrap;
}
.reply-text {
  line-height: 1.55;
}
.pending-phase {
  color: var(--yokai-accent-amber);
}
.provisional-reply {
  border-inline-start: var(--yokai-stroke-thin) solid var(--yokai-line);
  padding-inline-start: 0.75rem;
}
.provisional-label {
  margin-block-end: 0.25rem;
  color: var(--yokai-accent-amber);
  font-size: var(--text-yokai-xs);
}
.avatar-mark {
  width: 1.15rem;
}
.empty {
  margin-block-start: 2rem;
}
.empty h2 {
  font:
    italic 900 var(--text-yokai-xl) / var(--text-yokai-xl--line-height)
    var(--font-yokai);
}
</style>
