<!--
  1 走行のペナルティの入力。パイロンタッチの回数を −/＋ で増減し、ミスコースと DNF を切り替える。
  `dnf` が `false` なら DNF を出さない（コース上の車では、DNF を押しても車はコースに残るので、外すなら「リタイア（DNF）」を使う）。
-->
<script lang="ts">
  import type { Run } from './bindings/Run'
  import { penalties } from './penalty.svelte'
  import { carLabel } from './car.svelte'

  let { session, run, dnf = true }: { session: number; run: Run; dnf?: boolean } = $props()

  let penalty = $derived(penalties.current(session, run))
  let car = $derived(run.car == null ? '車番なしの走行' : carLabel(run.car))

  $effect(() => penalties.sync(session, run))

  function pylons(delta: number) {
    penalties.set(session, run, { ...penalty, pylons: Math.max(0, penalty.pylons + delta) })
  }
</script>

<span class="penalty">
  <span class="pylons">
    <span class="label">パイロン</span>
    <button
      type="button"
      aria-label="{car} のパイロンタッチを 1 回減らす"
      disabled={penalty.pylons === 0}
      onclick={() => pylons(-1)}>−</button
    >
    <span class="count" aria-label="パイロンタッチの回数">{penalty.pylons}</span>
    <button type="button" aria-label="{car} のパイロンタッチを 1 回増やす" onclick={() => pylons(1)}>＋</button>
  </span>
  <button
    type="button"
    title="ミスコース"
    aria-pressed={penalty.miss_course}
    onclick={() => penalties.set(session, run, { ...penalty, miss_course: !penalty.miss_course })}>MC</button
  >
  {#if dnf}
    <button
      type="button"
      title="完走していても未完走にする（失格など）"
      aria-pressed={penalty.dnf}
      onclick={() => penalties.set(session, run, { ...penalty, dnf: !penalty.dnf })}>DNF</button
    >
  {/if}
</span>

<style>
  .penalty {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.5rem;
  }
  .pylons {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
  }
  .label {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .count {
    min-width: 1.5rem;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
    text-align: center;
  }
  button {
    min-width: 2.25rem;
  }
  button[aria-pressed='true'] {
    border-color: var(--warn);
    color: var(--warn);
    font-weight: bold;
    background: var(--warn-surface);
  }
</style>
