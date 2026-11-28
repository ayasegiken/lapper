<!--
  タイム表の縮小版。直近の走行を、車番、本目、タイム、ペナルティ、結果だけで出す（新しい順）。
  行の「⋮」を押すと、その行の下にペナルティの入力と「手計測」を開く（もう一度押すか Esc で閉じる）。何度か続けて押せるよう、入力しても閉じない。
  走行中の車には DNF を出さない（コース上の車の欄と同じ。外すなら「コースアウト」）。
-->
<script lang="ts">
  import type { Run } from '../bindings/Run'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { formatTime } from '../format'
  import { carLabel } from '../car.svelte'
  import EntryName from '../EntryName.svelte'
  import { describePenalty } from '../penalty.svelte'
  import PenaltyEditor from '../PenaltyEditor.svelte'
  import { carName, resultText, withHeats } from '../run'
  import HandTimeDialog from './HandTimeDialog.svelte'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let positions = $derived(session.config.course.length)
  let handTime = $state<HandTimeDialog>()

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

  /** 走行と、その車の何本目か（新しい順）。 */
  let rows = $derived(withHeats(snapshot.outcome.runs, snapshot.outcome.dns).toReversed())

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
        switch (run.status.cause.type) {
          case 'Reported':
            return 'コースアウト'
          case 'Suspended':
            return '中断'
          case 'Closed':
            return '終了'
          default:
            return 'コースアウト（推定）'
        }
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
        <th class="more"><span class="visually-hidden">操作</span></th>
      </tr>
    </thead>
    <tbody>
      {#each rows as { run, heat } (run.id)}
        {@const time = total(run)}
        <tr class={run.status.type}>
          <td class="car">
            {run.car == null ? '—' : carLabel(run.car)}
            <EntryName {snapshot} car={run.car} />
          </td>
          <td class="num">{heat ?? '—'}</td>
          <td class="num">{time == null ? note(run) : formatTime(time)}</td>
          <td>{describePenalty(run.penalty)}</td>
          <td class="num result">{resultText(run)}</td>
          <td class="more">
            <button
              type="button"
              data-penalty-toggle={run.id}
              aria-label="{carName(run)} のペナルティ・手計測"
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
                <PenaltyEditor session={session.id} {run} dnf={run.status.type !== 'Running'} />
                <button
                  type="button"
                  title="光電管が反応しなかった通過を、ストップウォッチのタイムで足す"
                  onclick={() => handTime?.forRun(run)}>手計測</button
                >
              </div>
            </td>
          </tr>
        {/if}
      {/each}
    </tbody>
  </table>
{/if}

<HandTimeDialog bind:this={handTime} {session} {snapshot} />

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
  tr.Off,
  tr.Running {
    color: var(--muted);
  }
  .empty {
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
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
