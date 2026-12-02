<!--
  走行の車番を直す（列と違う順でスタートしたときなど）。タイム表（縮小版・全部の列）の「車番を直す」と、通過記録の「修正」から開く。
  - 直すのは走行の車だけ。通過の割り当て（どの通過がどの走行のものか）は変えない。
  - 「車なし」はその走行を誰の走行にもしない。「自動割当てに戻す」は、出走待ちの列から決まる車に戻す。
-->
<script lang="ts">
  import type { CarChoice } from '../bindings/CarChoice'
  import type { Run } from '../bindings/Run'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { carLabel, normalizeNumber, resolveCar } from '../car.svelte'
  import { formatClock } from '../format'
  import { outbox } from '../outbox.svelte'
  import { carName } from '../run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let dialog: HTMLDialogElement
  let input = $state<HTMLInputElement>()
  let target = $state<number | null>(null)
  let text = $state('')
  let error = $state<string | null>(null)
  let busy = $state(false)

  // 開いている間に結果が変わっても、最新の走行を見る
  let run = $derived(target === null ? undefined : snapshot.outcome.runs.find((r) => r.id === target))

  function describeCar(r: Run): string {
    switch (r.car_source) {
      case 'Queue':
        return `${carName(r)}（出走待ちの列から）`
      case 'Manual':
        return r.car == null ? '車なし（指定）' : `${carLabel(r.car)}（指定）`
      case 'Unassigned':
        return '車なし'
    }
  }

  /** 走行の車番を直す画面を開く。 */
  export function forRun(r: Run) {
    target = r.id
    text = ''
    error = null
    dialog.showModal()
    input?.focus()
  }

  function setCar(car: CarChoice) {
    if (!run) return
    outbox.send(session.id, [{ event: { type: 'SetCar', run: run.id, car } }])
    dialog.close()
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!run || normalizeNumber(text) === '') return
    error = null
    busy = true
    try {
      setCar({ type: 'Car', car: await resolveCar(session.id, text) })
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<dialog bind:this={dialog} onclose={() => (target = null)} aria-labelledby="run-car-title">
  <div class="top">
    <h2 id="run-car-title">車番を直す</h2>
    <button type="button" onclick={() => dialog.close()}>閉じる</button>
  </div>

  {#if target !== null && !run}
    <p class="error">走行が見つかりません（無効にされたなど）。</p>
  {/if}

  <form onsubmit={submit}>
    {#if run}
      <p class="what">
        走行 No.{run.id}（スタート {formatClock(run.start_time)}）の車番。いま: <strong>{describeCar(run)}</strong>
      </p>
    {/if}
    <label class="number">
      <span>この走行の車番</span>
      <input bind:this={input} type="text" autocomplete="off" placeholder="車番" bind:value={text} />
    </label>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="actions">
      <button type="button" disabled={!run} onclick={() => setCar({ type: 'NoCar' })}>車なし</button>
      <button type="button" disabled={!run} onclick={() => setCar({ type: 'Auto' })}>自動割当てに戻す</button>
      <span class="spacer"></span>
      <button type="button" onclick={() => dialog.close()}>やめる</button>
      <button class="primary" disabled={!run || busy || normalizeNumber(text) === ''}>この車にする</button>
    </div>
  </form>
  <p class="muted">
    走行の車だけを直します。通過の割り当て、タイム、ほかの走行は変えません。「自動割当てに戻す」は、出走待ちの列から決まる車に戻します。
  </p>
</dialog>

<style>
  dialog {
    width: min(32rem, calc(100vw - 2rem));
    max-height: calc(100dvh - 2rem);
    padding: 1rem 1.25rem;
    border: 1px solid var(--line);
    border-radius: 0.75rem;
    color: var(--text);
    background: var(--background);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.4);
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 0.5rem;
  }
  h2 {
    margin: 0;
    font-size: 1.25rem;
  }
  .what {
    margin: 0 0 0.75rem;
  }
  .number {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }
  .number span {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .number input {
    min-height: 2.75rem;
    font-size: 1.25rem;
  }
  .error {
    margin: 0.5rem 0 0;
    color: var(--warn);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    margin-top: 0.75rem;
  }
  .actions button {
    min-height: 2.75rem;
  }
  .spacer {
    flex: 1;
  }
  .primary {
    font-weight: bold;
  }
  .muted {
    margin: 0.75rem 0 0;
    font-size: 0.8125rem;
    color: var(--muted);
  }
</style>
