<!-- タイム表の縮小版。直近の走行を、車番、本目、タイム、ペナルティ、結果だけで出す（新しい順）。 -->
<script lang="ts">
  import type { Run } from '../bindings/Run'
  import type { Snapshot } from '../bindings/Snapshot'
  import { formatTime } from '../format'
  import EntryName from '../EntryName.svelte'
  import { describePenalty } from '../penalty.svelte'
  import { resultText } from '../run'

  let { snapshot, positions }: { snapshot: Snapshot; positions: number } = $props()

  /** 走行と、その車の何本目か（スタートの順）。 */
  let rows = $derived.by(() => {
    const counts = new Map<number, number>()
    return snapshot.outcome.runs
      .map((run) => {
        if (run.car == null) return { run, heat: null }
        const heat = (counts.get(run.car) ?? 0) + 1
        counts.set(run.car, heat)
        return { run, heat }
      })
      .toReversed()
  })

  /** ペナルティなしのタイム（ゴールしていなければ `null`）。 */
  function total(run: Run): number | null {
    const finish = run.passes[positions - 1]
    return run.status.type === 'Finished' && finish?.type === 'Passed' ? finish.time - run.start_time : null
  }

  function note(run: Run): string {
    switch (run.status.type) {
      case 'Running':
        return '走行中'
      case 'Finished':
        return ''
      case 'Off':
        return run.status.cause.type === 'Reported' ? 'コースアウト' : 'コースアウト（推定）'
    }
  }
</script>

{#if rows.length === 0}
  <p class="empty">走行はまだありません。</p>
{:else}
  <table>
    <thead>
      <tr>
        <th>車番</th>
        <th class="num">本目</th>
        <th class="num">タイム</th>
        <th>ペナルティ</th>
        <th class="num">結果</th>
      </tr>
    </thead>
    <tbody>
      {#each rows as { run, heat } (run.id)}
        {@const time = total(run)}
        <tr class={run.status.type}>
          <td class="car">
            {run.car == null ? '—' : `#${run.car}`}
            <EntryName {snapshot} car={run.car} />
          </td>
          <td class="num">{heat ?? '—'}</td>
          <td class="num">{time == null ? note(run) : formatTime(time)}</td>
          <td>{describePenalty(run.penalty)}</td>
          <td class="num result">{resultText(run)}</td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}

<style>
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 0.25rem 0.375rem;
    border-bottom: 1px solid var(--line);
    text-align: left;
    white-space: nowrap;
  }
  th {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .num {
    font-variant-numeric: tabular-nums;
    text-align: right;
  }
  .car,
  .result {
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  tr.Off,
  tr.Running {
    color: var(--muted);
  }
  .empty {
    color: var(--muted);
  }
</style>
