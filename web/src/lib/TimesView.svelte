<!--
  タイム表。走行ごとに、区間タイム、タイム、ペナルティ、結果、状態を表示する（新しい順）。
  タイムを入れた走行は、タイムに「手入力」と出し、状態の欄に通過記録のタイムを出す。
  手動の通過で計ったタイムと区間タイムには「手押し」と出し、状態の欄にどこの通過かを出す。
  運営の画面では、行ごとにペナルティの入力、「タイムを変更」、「リタイアにする」（ゴール済みの走行。リタイアを報告した走行なら
  「リタイアを取り消す」）、「削除」（走行中の車には出さない）を出し、上に「記録を手で入れる」を出す。
  削除した走行は、運営の画面だけに薄く出し、「元に戻す」で戻せる（見る人の画面には出さない）。
-->
<script lang="ts">
  import type { Run } from './bindings/Run'
  import type { SessionInfo } from './bindings/SessionInfo'
  import type { Snapshot } from './bindings/Snapshot'
  import { entryOf } from './entries'
  import { carLabel } from './car.svelte'
  import { formatClock, formatTime } from './format'
  import { describePenalty } from './penalty.svelte'
  import EnteredTimeDialog from './operate/EnteredTimeDialog.svelte'
  import ManualRunDialog from './operate/ManualRunDialog.svelte'
  import RetireDialog from './operate/RetireDialog.svelte'
  import { cancelReport } from './operate/actions'
  import { outbox } from './outbox.svelte'
  import PenaltyEditor from './PenaltyEditor.svelte'
  import {
    canRetire,
    deleteQuestion,
    flagText,
    isManualSegment,
    isReportedOff,
    rawTime,
    recordedTime,
    resultText,
    segmentTime,
    shownFlags,
    statusText,
    timeMark,
    timingRows,
  } from './run'

  let {
    session,
    snapshot,
    operating,
  }: { session: SessionInfo; snapshot: Snapshot; operating: boolean } = $props()

  let course = $derived(session.config.course)
  let positions = $derived(course.length)
  let segments = $derived(course.slice(1).map((gate, i) => `${gateName(course[i]!)}–${gateName(gate)}`))

  /** 走行と、その車の何本目か（新しい順。運営の画面では削除した走行を含む）。 */
  let rows = $derived(timingRows(snapshot, operating))
  let enteredTime = $state<EnteredTimeDialog>()
  let manualRun = $state<ManualRunDialog>()
  let retire = $state<RetireDialog>()

  function setDeleted(run: Run, deleted: boolean) {
    if (deleted && !confirm(deleteQuestion(run))) return
    outbox.send(session.id, [{ event: { type: 'SetDeleted', run: run.id, deleted } }])
  }

  function gateName(gate: number): string {
    return session.gate_names[gate] ?? `ゲート ${gate}`
  }

  /** 確認が必要な走行か（推定による状態、または表に出す目印がある。手動の通過は、割り当ての疑いではないので除く）。 */
  function needsReview(run: Run): boolean {
    const cause = run.status.type === 'Off' ? run.status.cause.type : null
    return cause === 'PushedOut' || cause === 'TimedOut' || shownFlags(run).some((flag) => flag.type !== 'ManualPass')
  }
</script>

<p class="help">
  タイムはスタートからゴールまで、結果はペナルティ込み（パイロンタッチ 1 回 {session.config.pylon_penalty / 1_000_000}
  秒）です。{#if operating}ペナルティは走行中にも入れられます。{/if}
</p>
{#if operating}
  <p class="tools">
    <button type="button" title="通過記録なしで、車番とタイムから走行を足す" onclick={() => manualRun?.open()}
      >記録を手で入れる</button
    >
  </p>
{/if}

{#if rows.length === 0}
  <p class="empty">走行はまだありません。</p>
{:else}
  <!-- 区間とペナルティの列で幅が足りない画面では、表だけを横にスクロールさせる -->
  <div class="scroll">
    <table>
      <thead>
        <tr>
          <th>No.</th>
          <th>車番</th>
          <th>クラス</th>
          <th>エントリー名</th>
          <th>本目</th>
          <th>スタート</th>
          {#each segments as name, i (i)}
            <th class="num">{name}</th>
          {/each}
          <th class="num">タイム</th>
          <th>ペナルティ</th>
          <th class="num">結果</th>
          <th>状態</th>
          {#if operating}<th><span class="visually-hidden">操作</span></th>{/if}
        </tr>
      </thead>
      <tbody>
        {#each rows as { run, heat, deleted } (run.id)}
          {@const entry = entryOf(snapshot, run.car)}
          {@const total = rawTime(run, positions)}
          <tr class={run.status.type} class:entered={run.entered_time !== null} class:deleted>
            <td class="num">{run.id}</td>
            <td class="car">{run.car == null ? '—' : carLabel(run.car)}</td>
            <td>{entry?.class ?? ''}</td>
            <td class="entry">{entry?.name ?? ''}</td>
            <td class="num">{heat ?? '—'}</td>
            <td class="num">{formatClock(run.start_time)}</td>
            {#each segments as _, i (i)}
              {@const time = segmentTime(run, i)}
              <td class="num">
                {time == null ? '' : formatTime(time)}
                {#if time != null && isManualSegment(run, i)}<small>手押し</small>{/if}
              </td>
            {/each}
            <td class="num">
              {total == null ? '' : formatTime(total)}
              {#if timeMark(run)}<small>{timeMark(run)}</small>{/if}
            </td>
            <td>
              {#if operating && !deleted}
                <PenaltyEditor session={session.id} {run} />
              {:else}
                {describePenalty(run.penalty)}
              {/if}
            </td>
            <td class="num result">{deleted ? '削除' : resultText(run)}</td>
            <td class:review={!deleted && needsReview(run)}>
              {deleted ? `削除した走行（${statusText(run)}）` : statusText(run)}
              {#each shownFlags(run) as flag, i (i)}
                <small>{flagText(flag, positions)}</small>
              {/each}
              {#if run.entered_time !== null && run.status.type !== 'Manual'}
                {@const recorded = recordedTime(run, positions)}
                <small>通過記録のタイム: {recorded === null ? 'なし' : formatTime(recorded)}</small>
              {/if}
            </td>
            {#if operating}
              <td class="actions">
                {#if deleted}
                  <button type="button" onclick={() => setDeleted(run, false)}>元に戻す</button>
                {:else}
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
                    <button type="button" title="この走行を結果から外す" onclick={() => setDeleted(run, true)}>削除</button>
                  {/if}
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
  <EnteredTimeDialog bind:this={enteredTime} {session} {snapshot} />
  <ManualRunDialog bind:this={manualRun} {session} {snapshot} />
  <RetireDialog bind:this={retire} {session} {snapshot} />
{/if}

<style>
  .help {
    margin-top: 0;
    color: var(--muted);
  }
  .scroll {
    /* 見出しの隠した文字の位置の基準（表の外に出てページの端を広げ、画面ごと横にずれないように） */
    position: relative;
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
  .car {
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .entry {
    max-width: 14rem;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .result {
    font-weight: bold;
  }
  tr.Off {
    color: var(--muted);
  }
  /* タイムを入れた走行は、ゴールの記録がなくても結果があるので薄くしない */
  tr.Off.entered {
    color: var(--text);
  }
  td.review {
    background: var(--warn-surface);
  }
  /* 削除した走行は薄くして線を引く（元に戻せるように表には残す） */
  tr.deleted td:not(.actions) {
    color: var(--muted);
    text-decoration: line-through;
  }
  tr.deleted .result {
    text-decoration: none;
  }
  .tools {
    margin: 0 0 0.5rem;
  }
  .tools button {
    min-height: 2.75rem;
  }
  small {
    display: block;
    color: var(--muted);
  }
  .empty {
    color: var(--muted);
  }
  .actions button + button {
    margin-left: 0.25rem;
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
