<!--
  キーボードの「列に追加」モードの箱。打った車番と、エントリーリスト（↑↓ で選ぶ）を出す。
  キーの扱いは keyboard.svelte.ts。
-->
<script lang="ts">
  import type { Snapshot } from '../bindings/Snapshot'
  import { carNumbers } from '../car.svelte'
  import { keyboard } from './keyboard.svelte'

  let { snapshot }: { snapshot: Snapshot } = $props()

  let entries = $derived(snapshot.entries)
  let queued = $derived(new Set(snapshot.outcome.queue))
  /** 打った車番のエントリー（リストになければ `undefined`）。 */
  let match = $derived(entries[keyboard.typedEntry(entries)])
  let selected = $derived(keyboard.typed !== '' && !match ? -1 : Math.min(keyboard.entryAt, entries.length - 1))
</script>

<section class="add" aria-label="列に追加">
  <div class="top">
    <strong>列に追加</strong>
    <span class="typed" aria-label="打った車番">{keyboard.typed}<span class="caret"></span></span>
    {#if keyboard.typed !== '' && !match}
      <span class="note">エントリーリストにない車番です（Enter でそのまま入れます）</span>
    {/if}
  </div>
  {#if entries.length > 0}
    <ol>
      {#each entries as entry, i (entry.car)}
        <li class:kb-active={i === selected}>
          <span class="car">{carNumbers.label(entry.car)}</span>
          {#if entry.class}<span class="class">{entry.class}</span>{/if}
          <span class="name">{entry.name}</span>
          {#if queued.has(entry.car)}<span class="badge">列</span>{/if}
        </li>
      {/each}
    </ol>
  {/if}
  <p class="hint">数字・英字: 車番 / ↑↓: リストから選ぶ / Enter: 列の最後に入れる / Esc: 戻る</p>
</section>

<style>
  .add {
    position: fixed;
    left: 50%;
    bottom: 9rem;
    z-index: 10;
    transform: translateX(-50%);
    display: flex;
    flex-direction: column;
    width: min(28rem, calc(100vw - 2rem));
    max-height: 60dvh;
    padding: 0.75rem 1rem;
    border: 2px solid var(--focus);
    border-radius: 0.75rem;
    background: var(--background);
    box-shadow: 0 0.5rem 1.5rem rgb(0 0 0 / 0.3);
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.25rem 0.75rem;
  }
  .typed {
    min-width: 4rem;
    font-size: 2rem;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .caret {
    display: inline-block;
    width: 2px;
    height: 1.75rem;
    margin-left: 2px;
    vertical-align: -0.2rem;
    background: var(--focus);
  }
  .note {
    font-size: 0.875rem;
    color: var(--warn);
  }
  ol {
    flex: 1;
    min-height: 0;
    margin: 0.5rem 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }
  li {
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
    padding: 0.125rem 0.5rem;
    border-radius: 0.375rem;
    font-variant-numeric: tabular-nums;
  }
  li.kb-active {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
    background: var(--surface);
  }
  .car {
    min-width: 2.5rem;
    font-weight: bold;
  }
  .class {
    padding: 0 0.3rem;
    border: 1px solid var(--line);
    border-radius: 0.25rem;
    font-size: 0.75rem;
    color: var(--muted);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge {
    padding: 0 0.3rem;
    border-radius: 0.25rem;
    font-size: 0.75rem;
    background: var(--warn-surface);
  }
  .hint {
    margin: 0;
    font-size: 0.75rem;
    color: var(--muted);
  }
</style>
