<!-- 車番に添える、エントリー名とクラス。エントリーリストにない車なら何も出さない。 -->
<script lang="ts">
  import type { Snapshot } from './bindings/Snapshot'
  import { entryOf } from './entries'

  let {
    snapshot,
    car,
    large = false,
  }: { snapshot: Snapshot; car: number | null | undefined; large?: boolean } = $props()

  let entry = $derived(entryOf(snapshot, car))
</script>

{#if entry && (entry.name || entry.class)}
  <span class="entry" class:large>
    {#if entry.class}<span class="class">{entry.class}</span>{/if}
    {#if entry.name}<span class="name">{entry.name}</span>{/if}
  </span>
{/if}

<style>
  .entry {
    display: inline-flex;
    align-items: baseline;
    gap: 0.375rem;
    min-width: 0;
    font-size: 0.875rem;
    font-weight: normal;
    line-height: 1.3;
  }
  .entry.large {
    font-size: 1.5rem;
  }
  .large .class {
    font-size: 1rem;
  }
  .class {
    flex: none;
    padding: 0 0.3rem;
    border: 1px solid var(--line);
    border-radius: 0.25rem;
    font-size: 0.75rem;
    color: var(--muted);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
