<!--
  中断中に運営の画面の上に出す帯。中断した時点でコース上にいた車ごとに、再出走の処理をする。
  「列に戻す」は列の先頭（先に戻した再出走の車の後ろ）に入れ、「再出走なし」はコースアウトの報告として DNF にする
  （「取り消す」で報告を取り消すと、処理の前に戻る）。
  処理が終わっていない車があるうちは、再開できない（下の帯の「再開する」）。
-->
<script lang="ts">
  import type { Run } from '../bindings/Run'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import EntryName from '../EntryName.svelte'
  import { formatClock, positionName } from '../format'
  import { outbox } from '../outbox.svelte'
  import { carName, lastPosition, stoppedRuns } from '../run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let since = $derived(snapshot.outcome.suspended_since)
  let stopped = $derived(stoppedRuns(snapshot).filter((r) => r.car != null))
  let waiting = $derived(stopped.filter((r) => !requeued(r) && !noRerun(r)))
  let positions = $derived(session.config.course.length)

  /** 処理を送って、結果に反映されるのを待っている走行（二重に押さないように）。送り終えたら空にする。 */
  let sent = $state.raw(new Set<number>())
  $effect(() => {
    if (outbox.pending === 0) sent = new Set()
  })

  function requeued(run: Run): boolean {
    return run.status.type === 'Off' && run.status.cause.type === 'Suspended' && run.status.cause.requeued
  }

  /** 再出走にしなかった（コースアウトを報告した）。 */
  function noRerun(run: Run): boolean {
    return run.status.type === 'Off' && run.status.cause.type === 'Reported'
  }

  /** 列の先頭に戻す。先に戻した再出走の車がいれば、その後ろ（スタートの順を保つ）。 */
  function requeue(run: Run) {
    const car = run.car
    if (car == null) return
    const back = new Set(stopped.filter(requeued).map((r) => r.car))
    const before = snapshot.outcome.queue.find((c) => !back.has(c)) ?? null
    sent = new Set([...sent, run.id])
    outbox.send(session.id, [
      { event: { type: 'Enqueue', car, at: 0 }, atNow: true },
      ...(before === null ? [] : [{ event: { type: 'MoveInQueue' as const, car, before, at: 0 }, atNow: true }]),
    ])
  }

  function skipRerun(run: Run) {
    if (!confirm(`${carName(run)} を再出走にせず、コースアウト（DNF）にしますか？`)) return
    sent = new Set([...sent, run.id])
    outbox.send(session.id, [
      { event: { type: 'ReportOff', run: run.id, last_position: lastPosition(run), at: 0 }, atNow: true },
    ])
  }

  /** 再出走なしを取り消して、処理の前に戻す。 */
  function cancelSkip(run: Run) {
    sent = new Set([...sent, run.id])
    outbox.send(session.id, [{ event: { type: 'CancelReport', run: run.id } }])
  }
</script>

{#if since !== null}
  <section class="banner" aria-label="中断中">
    <p class="title">
      <strong>中断中</strong>（{formatClock(since)} から）。反応は記録だけ残し、どの車にも割り当てません。
    </p>
    {#if stopped.length > 0}
      <p class:warn={waiting.length > 0}>
        {#if waiting.length > 0}
          中断した時点でコース上にいた車の再出走の処理が、{waiting.length} 台終わっていません。処理が終わるまで再開できません。
        {:else}
          コース上にいた車の処理は終わりました。
        {/if}
      </p>
      <ul>
        {#each stopped as run (run.id)}
          <li>
            <span class="car">{carName(run)}</span>
            <EntryName {snapshot} car={run.car} />
            <span class="where">{positionName(lastPosition(run), positions)}の後で中断</span>
            {#if requeued(run)}
              <span class="done">列に戻しました（再出走）</span>
            {:else if noRerun(run)}
              <span class="done">再出走なし（DNF）</span>
              <span class="actions">
                <button type="button" disabled={sent.has(run.id)} onclick={() => cancelSkip(run)}>取り消す</button>
              </span>
            {:else}
              <span class="actions">
                <button type="button" class="primary" disabled={sent.has(run.id)} onclick={() => requeue(run)}
                  >列に戻す（再出走）</button
                >
                <button type="button" disabled={sent.has(run.id)} onclick={() => skipRerun(run)}>再出走なし（DNF）</button>
              </span>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/if}

<style>
  .banner {
    padding: 0.5rem 1rem;
    border-bottom: 2px solid var(--warn);
    background: var(--warn-surface);
  }
  p {
    margin: 0.25rem 0;
  }
  .title strong {
    font-size: 1.25rem;
    color: var(--warn);
  }
  .warn {
    font-weight: bold;
    color: var(--warn);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin: 0.25rem 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.75rem;
  }
  .car {
    font-size: 1.5rem;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .where {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .done {
    font-weight: bold;
  }
  .actions {
    display: flex;
    gap: 0.5rem;
    margin-left: auto;
  }
  button {
    min-height: 2.75rem;
  }
  .primary {
    font-weight: bold;
  }
</style>
