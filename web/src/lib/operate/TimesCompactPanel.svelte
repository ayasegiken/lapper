<!--
  タイム表の縮小版。直近の走行を、車番、本目、タイム、ペナルティ、結果だけで出す（新しい順）。
  狭い列では、ペナルティを結果の下に小さく出す。
  行の「⋮」を押すと、その行の下にペナルティの入力、「タイムを変更」、「リタイアにする」（ゴール済みの走行。リタイアを報告した走行なら「リタイアを取り消す」）、
  「削除」を開く（もう一度押すか Esc で閉じる）。何度か続けて押せるよう、入力しても閉じない。
  走行中の車には DNF と「削除」を出さない（コース上の車の欄と同じ。外すなら「リタイア（DNF）」）。
  削除した走行も薄く出し、「⋮」から「元に戻す」で戻せる。上の「記録を手で入れる」で、通過記録なしの走行を足す。
-->
<script lang="ts">
  import type { Run } from '../bindings/Run'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { formatTime } from '../format'
  import { carLabel } from '../car.svelte'
  import EntryName from '../EntryName.svelte'
  import { outbox } from '../outbox.svelte'
  import { describePenalty } from '../penalty.svelte'
  import PenaltyEditor from '../PenaltyEditor.svelte'
  import { canRetire, carName, deleteQuestion, isReportedOff, rawTime, resultText, timeMark, timingRows } from '../run'
  import { cancelReport } from './actions'
  import EnteredTimeDialog from './EnteredTimeDialog.svelte'
  import ManualRunDialog from './ManualRunDialog.svelte'
  import RetireDialog from './RetireDialog.svelte'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let positions = $derived(session.config.course.length)
  let enteredTime = $state<EnteredTimeDialog>()
  let manualRun = $state<ManualRunDialog>()
  let retire = $state<RetireDialog>()

  /** ペナルティの入力を開いている走行。 */
  let open = $state<number | null>(null)

  function closeOnEscape(event: KeyboardEvent) {
    if (event.key !== 'Escape' || open === null) return
    // 運営の画面のキーボードの操作には渡さない
    event.stopPropagation()
    const id = open
    open = null
    document.querySelector<HTMLElement>(`[data-penalty-toggle="${id}"]`)?.focus()
  }

  /** 走行と、その車の何本目か（新しい順。削除した走行を含む）。 */
  let rows = $derived(timingRows(snapshot, true))

  function setDeleted(run: Run, deleted: boolean) {
    if (deleted && !confirm(deleteQuestion(run))) return
    outbox.send(session.id, [{ event: { type: 'SetDeleted', run: run.id, deleted } }])
    open = null
  }

  function note(run: Run): string {
    switch (run.status.type) {
      case 'Running':
        return '走行中'
      case 'Finished':
        return ''
      case 'Manual':
        return '手入力'
      case 'Off':
        switch (run.status.cause.type) {
          case 'Reported':
            return 'リタイア'
          case 'Suspended':
            return '中断'
          default:
            return 'リタイア（推定）'
        }
    }
  }
</script>

<div class="tools">
  <button type="button" title="通過記録なしで、車番とタイムから走行を足す" onclick={() => manualRun?.open()}
    >記録を手で入れる</button
  >
</div>

{#if rows.length === 0}
  <p class="empty">走行はまだありません。</p>
{:else}
  <table>
    <thead>
      <tr>
        <th><span class="car-head">車番</span></th>
        <th class="num">本目</th>
        <th class="num">タイム</th>
        <th class="penalty">ペナルティ</th>
        <th class="num">結果</th>
        <th class="more"><span class="visually-hidden">操作</span></th>
      </tr>
    </thead>
    <tbody>
      {#each rows as { run, heat, deleted } (run.id)}
        {@const time = rawTime(run, positions)}
        {@const penalty = describePenalty(run.penalty)}
        {@const result = deleted ? '削除' : resultText(run)}
        <tr class={run.status.type} class:entered={run.entered_time !== null} class:deleted>
          <td class="car">
            <div class="who">
              <span>{run.car == null ? '—' : carLabel(run.car)}</span>
              <EntryName {snapshot} car={run.car} />
            </div>
          </td>
          <td class="num">{heat ?? '—'}</td>
          <td class="num time">
            {time == null ? note(run) : formatTime(time)}
            {#if timeMark(run)}<small class="time-mark">{timeMark(run)}</small>{/if}
          </td>
          <td class="penalty">{penalty}</td>
          <td class="num result">
            {result}
            {#if penalty !== '' && penalty !== result}<small class="penalty-note">{penalty}</small>{/if}
          </td>
          <td class="more">
            <button
              type="button"
              data-penalty-toggle={run.id}
              aria-label={deleted ? `削除した ${carName(run)} の走行を元に戻す` : `${carName(run)} のペナルティ・タイム・リタイア・削除`}
              aria-expanded={open === run.id}
              aria-controls="penalty-{run.id}"
              onkeydown={closeOnEscape}
              onclick={() => (open = open === run.id ? null : run.id)}>⋮</button
            >
          </td>
        </tr>
        {#if open === run.id}
          <tr class="menu" id="penalty-{run.id}" onkeydown={closeOnEscape}>
            <td colspan="6">
              <div class="menu-row">
                {#if deleted}
                  <span class="muted">削除した走行です（結果に入りません）。</span>
                  <button type="button" onclick={() => setDeleted(run, false)}>元に戻す</button>
                {:else}
                  <PenaltyEditor session={session.id} {run} dnf={run.status.type !== 'Running'} />
                  <span class="times">
                    <button
                      type="button"
                      title="ストップウォッチなどで計ったタイムを、この走行のタイムにする"
                      onclick={() => enteredTime?.forRun(run)}>タイムを変更</button
                    >
                    {#if canRetire(run)}
                      <button
                        type="button"
                        title="ゴールの反応が抜けた、途中でリタイアしたなど。後ろの車のタイムを計算し直す"
                        onclick={() => retire?.forRun(run)}>リタイアにする</button
                      >
                    {:else if isReportedOff(run)}
                      <button type="button" onclick={() => cancelReport(session, run)}>リタイアを取り消す</button>
                    {/if}
                    {#if run.status.type !== 'Running'}
                      <button type="button" title="この走行を結果から外す" onclick={() => setDeleted(run, true)}
                        >削除</button
                      >
                    {/if}
                  </span>
                {/if}
              </div>
            </td>
          </tr>
        {/if}
      {/each}
    </tbody>
  </table>
{/if}

<EnteredTimeDialog bind:this={enteredTime} {session} {snapshot} />
<ManualRunDialog bind:this={manualRun} {session} {snapshot} />
<RetireDialog bind:this={retire} {session} {snapshot} />

<style>
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 0.25rem;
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
  /* 名前が長くても結果と「⋮」が欄の外に出ないよう、車番の列はほかの列の残りの幅にして、入らない名前は「…」で切る */
  .car {
    width: 100%;
    max-width: 0;
  }
  .car-head {
    display: inline-block;
    min-width: 5rem;
  }
  .who {
    display: flex;
    align-items: baseline;
    gap: 0.25rem;
    min-width: 0;
  }
  .penalty-note {
    display: none;
    font-size: 0.75rem;
    font-weight: normal;
  }
  /* 狭い列では、名前を車番の下に、ペナルティを結果の下に置く（「⋮」の高さがあるので、行はほとんど高くならない） */
  @container (max-width: 26rem) {
    .who {
      flex-direction: column;
      align-items: stretch;
      gap: 0;
    }
    .penalty {
      display: none;
    }
    .penalty-note {
      display: block;
    }
    /* 「リタイア（推定）」は「（」の前で折る */
    .time {
      white-space: normal;
      word-break: keep-all;
    }
  }
  tr.Off,
  tr.Running {
    color: var(--muted);
  }
  /* タイムを入れた走行は、ゴールの記録がなくても結果があるので薄くしない */
  tr.Off.entered,
  tr.Running.entered {
    color: var(--text);
  }
  /* 削除した走行は薄くして線を引く（元に戻せるように表には残す） */
  tr.deleted td:not(.more) {
    color: var(--muted);
    text-decoration: line-through;
  }
  tr.deleted .result {
    text-decoration: none;
  }
  .tools {
    display: flex;
    justify-content: flex-end;
    margin-bottom: 0.25rem;
  }
  .tools button {
    min-height: 2.75rem;
  }
  .empty,
  .muted {
    color: var(--muted);
  }
  .time-mark {
    display: block;
    font-size: 0.75rem;
    color: var(--muted);
  }
  .more {
    /* 見出しの隠した文字の位置の基準（ページの端を広げないように） */
    position: relative;
    width: 1%;
    padding: 0;
    text-align: right;
  }
  /* 狭い列でも表が収まるよう、幅は詰める（押しやすさは高さで保つ） */
  .more button {
    min-width: 2rem;
    min-height: 2.75rem;
    padding: 0;
    font-size: 1.25rem;
    line-height: 1;
    border: none;
    background: none;
    color: var(--muted);
  }
  .more button[aria-expanded='true'] {
    color: var(--text);
    background: var(--surface);
  }
  tr.menu td {
    padding: 0.375rem 0.5rem 0.5rem;
    white-space: normal;
    color: var(--text);
    background: var(--surface);
  }
  .menu-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .times {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .times button {
    white-space: nowrap;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
