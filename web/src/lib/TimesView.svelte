<!--
  タイム表。走行ごとに、区間タイム、タイム、ペナルティ、結果、状態を表示する（新しい順）。
  タイムを入れた走行は、タイムに「手入力」と出し、状態の欄に通過記録のタイムを出す。
  運営の画面では、行ごとにペナルティの入力、「タイムを入れる」、「車番を直す」を出す。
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
  import RunCarDialog from './operate/RunCarDialog.svelte'
  import PenaltyEditor from './PenaltyEditor.svelte'
  import { flagText, rawTime, recordedTime, resultText, segmentTime, shownFlags, statusText, withHeats } from './run'

  let {
    session,
    snapshot,
    operating,
  }: { session: SessionInfo; snapshot: Snapshot; operating: boolean } = $props()

  let course = $derived(session.config.course)
  let positions = $derived(course.length)
  let segments = $derived(course.slice(1).map((gate, i) => `${gateName(course[i])}–${gateName(gate)}`))

  /** 走行と、その車の何本目か（新しい順）。 */
  let rows = $derived(withHeats(snapshot.outcome.runs, snapshot.outcome.dns).toReversed())
  let enteredTime = $state<EnteredTimeDialog>()
  let runCar = $state<RunCarDialog>()

  function gateName(gate: number): string {
    return session.gate_names[gate] ?? `ゲート ${gate}`
  }

  /** 確認が必要な走行か（推定による状態、または表に出す目印がある）。 */
  function needsReview(run: Run): boolean {
    const cause = run.status.type === 'Off' ? run.status.cause.type : null
    return cause === 'PushedOut' || cause === 'TimedOut' || shownFlags(run).length > 0
  }
</script>

<p class="help">
  タイムはスタートからゴールまで、結果はペナルティ込み（パイロンタッチ 1 回 {session.config.pylon_penalty / 1_000_000}
  秒）です。{#if operating}ペナルティは走行中にも入れられます。{/if}
</p>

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
        {#each rows as { run, heat } (run.id)}
          {@const entry = entryOf(snapshot, run.car)}
          {@const total = rawTime(run, positions)}
          <tr class={run.status.type} class:entered={run.entered_time !== null}>
            <td class="num">{run.id}</td>
            <td class="car">{run.car == null ? '—' : carLabel(run.car)}</td>
            <td>{entry?.class ?? ''}</td>
            <td class="entry">{entry?.name ?? ''}</td>
            <td class="num">{heat ?? '—'}</td>
            <td class="num">{formatClock(run.start_time)}</td>
            {#each segments as _, i (i)}
              {@const time = segmentTime(run, i)}
              <td class="num">{time == null ? '' : formatTime(time)}</td>
            {/each}
            <td class="num">
              {total == null ? '' : formatTime(total)}
              {#if run.entered_time !== null}<small class="entered-mark">手入力</small>{/if}
            </td>
            <td>
              {#if operating}
                <PenaltyEditor session={session.id} {run} />
              {:else}
                {describePenalty(run.penalty)}
              {/if}
            </td>
            <td class="num result">{resultText(run)}</td>
            <td class:review={needsReview(run)}>
              {statusText(run)}
              {#each shownFlags(run) as flag, i (i)}
                <small>{flagText(flag, positions)}</small>
              {/each}
              {#if run.entered_time !== null}
                {@const recorded = recordedTime(run, positions)}
                <small>通過記録のタイム: {recorded === null ? 'なし' : formatTime(recorded)}</small>
              {/if}
            </td>
            {#if operating}
              <td class="actions">
                <button
                  type="button"
                  title="ストップウォッチなどで計ったタイムを、この走行のタイムにする"
                  onclick={() => enteredTime?.forRun(run)}>タイムを入れる</button
                >
                <button type="button" title="この走行の車を直す" onclick={() => runCar?.forRun(run)}>車番を直す</button>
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
  <RunCarDialog bind:this={runCar} {session} {snapshot} />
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
