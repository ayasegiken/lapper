<!-- 通過記録の一覧。光電管の反応 1 回ごとに、計測ロジックでの扱いを表示する（新しい順）。 -->
<script lang="ts">
  import type { Disposition } from './bindings/Disposition'
  import type { Run } from './bindings/Run'
  import type { RunId } from './bindings/RunId'
  import type { SessionInfo } from './bindings/SessionInfo'
  import type { PassageReport } from './bindings/PassageReport'
  import type { Snapshot } from './bindings/Snapshot'
  import { carLabel } from './car.svelte'
  import { formatClockMicros, formatTime, positionName } from './format'
  import { outbox } from './outbox.svelte'
  import RunCarDialog from './operate/RunCarDialog.svelte'

  let {
    session,
    snapshot,
    operating,
  }: { session: SessionInfo; snapshot: Snapshot; operating: boolean } = $props()

  /** 「修正」で開く、通過が割り当てられた走行の車番を直す画面。 */
  let runCar = $state<RunCarDialog>()

  /** 表示するゲート。空ならすべてのゲートを表示する。 */
  let shown = $state<number[]>([])
  /** このセッションのコースのゲート（コースの順、重複なし）。 */
  let gates = $derived([...new Set(session.config.course)])
  let passages = $derived(
    snapshot.outcome.passages
      .filter((p) => shown.length === 0 || shown.includes(p.gate))
      .toReversed(),
  )
  let runs = $derived(new Map<RunId, Run>(snapshot.outcome.runs.map((r) => [r.id, r])))
  /** 削除した走行（通過の割り当ては残っている）。 */
  let deleted = $derived(new Map<RunId, Run>(snapshot.outcome.deleted.map((r) => [r.id, r])))
  let positions = $derived(session.config.course.length)


  function toggle(gate: number) {
    shown = shown.includes(gate) ? shown.filter((g) => g !== gate) : [...shown, gate]
  }

  function gateName(gate: number): string {
    return session.gate_names[gate] ?? `ゲート ${gate}`
  }

  function describe(d: Disposition): string {
    switch (d.type) {
      case 'Assigned': {
        const removed = deleted.get(d.run)
        const car = (runs.get(d.run) ?? removed)?.car
        const who = car == null ? '車なし' : carLabel(car)
        return `${who} の${positionName(d.position, positions)}${removed ? '（削除した走行）' : ''}`
      }
      case 'Debounced':
        return `二重反応（No.${d.by} の直後）`
      case 'Void':
        return '無効'
      case 'Orphan':
        return '未割当'
      case 'Suspended':
        return '中断中（割り当てない）'
    }
  }

  function setVoid(p: PassageReport, value: boolean) {
    outbox.send(session.id, [{ event: { type: 'SetVoid', passage: p.id, void: value } }])
  }
</script>

<div class="filter" role="group" aria-label="表示するゲート">
  <span>ゲート</span>
  <button type="button" aria-pressed={shown.length === 0} onclick={() => (shown = [])}>すべて</button>
  {#each gates as gate (gate)}
    <button type="button" aria-pressed={shown.includes(gate)} onclick={() => toggle(gate)}>
      {gateName(gate)}
    </button>
  {/each}
</div>

<p class="help">
  2 つの時刻を引き算して 1/1000 秒未満を切り捨てると、タイムになります。薄い字の 3 桁は、この計算を合わせるためのもので、そこまで正確だという意味ではありません。
</p>

{#if snapshot.outcome.passages.length === 0}
  <p class="empty">通過記録はまだありません。</p>
{:else if passages.length === 0}
  <p class="empty">選んだゲートの通過記録はありません。</p>
{:else}
  <!-- 操作の列で幅が足りない画面では、表だけを横にスクロールさせる -->
  <div class="scroll">
    <table>
      <thead>
        <tr>
          <th>No.</th>
          <th>時刻</th>
          <th>ゲート</th>
          <th>扱い</th>
          {#if operating}<th>操作</th>{/if}
        </tr>
      </thead>
      <tbody>
        {#each passages as p (p.id)}
          <tr class={p.disposition.type}>
            <td class="num">{p.id}</td>
            <td class="num">
              {formatClockMicros(p.time).slice(0, -3)}<span class="micros">{formatClockMicros(p.time).slice(-3)}</span>
              {#if p.time !== p.raw_time}
                <small title="センサーの遅れを補正した量">−{formatTime(p.raw_time - p.time)}</small>
              {/if}
            </td>
            <td>
              {gateName(p.gate)}
              {#if p.source === 'Manual'}<small>手動</small>{/if}
            </td>
            <td class="disposition">{describe(p.disposition)}</td>
            {#if operating}
              {@const d = p.disposition}
              <td class="actions">
                {#if d.type === 'Void'}
                  <button type="button" onclick={() => setVoid(p, false)}>無効を取り消す</button>
                {:else}
                  <button type="button" onclick={() => setVoid(p, true)}>無効にする</button>
                {/if}
                {#if d.type === 'Assigned' && runs.has(d.run)}
                  <button
                    type="button"
                    title="この通過が割り当てられた走行の車を直す"
                    onclick={() => {
                      const run = runs.get(d.run)
                      if (run) runCar?.forRun(run)
                    }}>修正</button
                  >
                {/if}
              </td>
            {/if}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

{#if operating}
  <RunCarDialog bind:this={runCar} {session} {snapshot} />
{/if}

<style>
  .filter {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem;
    margin-bottom: 0.75rem;
  }
  .filter span {
    margin-right: 0.25rem;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .filter button[aria-pressed='true'] {
    border-color: var(--text);
    font-weight: bold;
  }
  .help {
    margin: 0 0 0.75rem;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .micros {
    font-size: 0.75em;
    color: var(--muted);
  }
  .scroll {
    overflow-x: auto;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 0.375rem 0.5rem;
    border-bottom: 1px solid var(--line);
    text-align: left;
  }
  th {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .num {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  small {
    margin-left: 0.25rem;
    color: var(--muted);
    white-space: nowrap;
  }
  /* 割り当てられなかった反応を目立たせる */
  tr.Debounced,
  tr.Void,
  tr.Suspended {
    color: var(--muted);
  }
  tr.Orphan td {
    background: var(--warn-surface);
  }
  /* 狭い列では、操作のボタンを折り返す（扱いの列をつぶさない） */
  .actions {
    min-width: 7rem;
  }
  .actions button {
    margin: 0.125rem 0.25rem 0.125rem 0;
    white-space: nowrap;
  }
  .disposition {
    min-width: 6rem;
  }
  .empty {
    color: var(--muted);
  }
</style>
