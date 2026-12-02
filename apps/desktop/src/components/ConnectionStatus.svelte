<script lang="ts">
import type {
  ConnectionState,
  ViewSnapshot,
} from '../generated/desktop-contract';
import { failureText, pendingLabel } from '../view';
import Badge from './Badge.svelte';
import Button from './Button.svelte';

let {
  snapshot,
  nativeAvailable,
  degraded,
  actionBusy,
  onconnect,
  onreconcile,
}: {
  snapshot: ViewSnapshot | null;
  nativeAvailable: boolean;
  degraded: boolean;
  actionBusy: boolean;
  onconnect: () => void;
  onreconcile: () => void;
} = $props();

const labels: Record<ConnectionState, string> = {
  disconnected: 'Disconnected · Runtime work may continue',
  connecting: 'Connecting',
  connected: 'Connected',
  supervision_unavailable: 'Connected · Supervision unavailable',
  runtime_stopped: 'Runtime stopped',
  blocked: 'Connection blocked',
};
const phase = $derived(snapshot?.pending?.phase);
const status = $derived(
  !nativeAvailable
    ? 'Native host unavailable'
    : degraded
      ? 'Host status unavailable · Showing last known data'
      : snapshot
        ? labels[snapshot.connection]
        : 'Waiting for host status',
);
const failure = $derived(failureText(snapshot));
const tone = $derived(
  degraded ||
    snapshot?.connection === 'blocked' ||
  snapshot?.connection === 'supervision_unavailable' ||
    snapshot?.connection === 'disconnected'
    ? 'attention'
    : snapshot?.connection === 'connected'
      ? 'ready'
      : 'neutral',
);
</script>

<section class="connection" aria-label="Connection">
  <div role="status" aria-live="polite" aria-atomic="true">
    <div class="status-line">
      <Badge {tone}>{status}</Badge>
      {#if phase}
        <span class="quiet">{pendingLabel[phase]}</span>
      {/if}
    </div>
    {#if failure}
      <p class="quiet">{failure}</p>
    {/if}
  </div>
  <div class="actions">
    {#if snapshot?.availability.connect && !degraded}
      <Button disabled={actionBusy} onclick={onconnect}>
        {snapshot.epoch ? 'Reconnect' : 'Connect'}
      </Button>
    {/if}
    {#if snapshot?.availability.reconcile && !degraded}
      <Button disabled={actionBusy} onclick={onreconcile}
        >Check original message</Button
      >
    {/if}
  </div>
</section>

<style>
.connection,
.status-line,
.actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.4rem 0.85rem;
}
.connection {
  justify-content: space-between;
  min-height: 2.75rem;
  margin-bottom: 0.45rem;
}
.connection > div {
  min-width: 0;
}
.connection p {
  margin-block-start: 0.35rem;
}
.actions:empty {
  display: none;
}
</style>
