<!-- 通過記録の一覧。光電管の反応 1 回ごとに、計測ロジックでの扱いを表示する（新しい順）。 -->
<script lang="ts">
  import type { Disposition } from './bindings/Disposition'
  import type { Run } from './bindings/Run'
  import type { RunId } from './bindings/RunId'
  import type { SessionInfo } from './bindings/SessionInfo'
  import type { CarChoice } from './bindings/CarChoice'
  import type { PassageReport } from './bindings/PassageReport'
  import type { Snapshot } from './bindings/Snapshot'
  import { carLabel, normalizeNumber, resolveCar } from './car.svelte'
  import { formatClock, formatTime, positionName } from './format'
  import { outbox } from './outbox.svelte'
  import HandTimeDialog from './operate/HandTimeDialog.svelte'
  import { carName } from './run'

  let {
    session,
    snapshot,
    operating,
  }: { session: SessionInfo; snapshot: Snapshot; operating: boolean } = $props()

  /** 修正している通過記録（その通過が割り当てられた走行の車番を直す）。 */
  let editing = $state<{ passage: number; run: RunId } | null>(null)
  let carInput = $state('')
  let carError = $state<string | null>(null)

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
  let positions = $derived(session.config.course.length)
  let handTime = $state<HandTimeDialog>()


  function toggle(gate: number) {
    shown = shown.includes(gate) ? shown.filter((g) => g !== gate) : [...shown, gate]
  }

  function gateName(gate: number): string {
    return session.gate_names[gate] ?? `ゲート ${gate}`
  }

  function describe(d: Disposition): string {
    switch (d.type) {
      case 'Assigned': {
        const car = runs.get(d.run)?.car
        const who = car == null ? '車なし' : carLabel(car)
        return `${who} の${positionName(d.position, positions)}`
      }
      case 'Debounced':
        return `二重反応（No.${d.by} の直後）`
      case 'Void':
        return '無効'
      case 'Orphan':
        return '未割当'
      case 'Suspended':
        return '中断中（割り当てない）'
      case 'Closed':
        return 'セッションを終えた後（割り当てない）'
    }
  }

  function describeCar(run: Run): string {
    switch (run.car_source) {
      case 'Queue':
        return `${carName(run)}（出走待ちの列から）`
      case 'Manual':
        return run.car == null ? '車なし（指定）' : `${carLabel(run.car)}（指定）`
      case 'Unassigned':
        return '車なし'
    }
  }

  function setVoid(p: PassageReport, value: boolean) {
    outbox.send(session.id, [{ event: { type: 'SetVoid', passage: p.id, void: value } }])
  }

  function edit(p: PassageReport, run: RunId) {
    editing = { passage: p.id, run }
    carInput = ''
    carError = null
  }

  function setCar(car: CarChoice) {
    if (editing === null) return
    outbox.send(session.id, [{ event: { type: 'SetCar', run: editing.run, car } }])
    editing = null
  }

  async function setCarFromInput(event: SubmitEvent) {
    event.preventDefault()
    carError = null
    try {
      setCar({ type: 'Car', car: await resolveCar(session.id, carInput) })
    } catch (e) {
      carError = e instanceof Error ? e.message : String(e)
    }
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
              {formatClock(p.time)}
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
                {#if d.type === 'Assigned'}
                  <button type="button" onclick={() => edit(p, d.run)}>修正</button>
                {/if}
                {#if d.type === 'Orphan'}
                  <button
                    type="button"
                    title="スタートの光電管が反応しなかったとき、この通過までのストップウォッチのタイムでスタートを足す"
                    onclick={() => handTime?.forStart(p)}>スタートを手計測</button
                  >
                {/if}
              </td>
            {/if}
          </tr>
          {#if operating && editing?.passage === p.id}
            {@const run = runs.get(editing.run)}
            <tr class="editor">
              <td colspan="5">
                <form onsubmit={setCarFromInput}>
                  <span>走行 No.{editing.run} の車番（いま: {run ? describeCar(run) : '不明'}）</span>
                  <input
                    type="text"
                    autocomplete="off"
                    placeholder="車番"
                    aria-label="この走行の車番"
                    bind:value={carInput}
                  />
                  <button disabled={normalizeNumber(carInput) === ''}>この車にする</button>
                  <button type="button" onclick={() => setCar({ type: 'NoCar' })}>車なし</button>
                  <button type="button" onclick={() => setCar({ type: 'Auto' })}>自動割当てに戻す</button>
                  <button type="button" onclick={() => (editing = null)}>やめる</button>
                </form>
                {#if carError}<p class="car-error" role="alert">{carError}</p>{/if}
              </td>
            </tr>
          {/if}
        {/each}
      </tbody>
    </table>
  </div>
{/if}

{#if operating}<HandTimeDialog bind:this={handTime} {session} {snapshot} />{/if}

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
  tr.editor td {
    background: var(--surface);
  }
  .editor form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }
  .editor input {
    width: 6rem;
  }
  .car-error {
    margin: 0.25rem 0 0;
    color: var(--warn);
  }
  .empty {
    color: var(--muted);
  }
</style>
