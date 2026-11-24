<!--
  コース上の車。走行中の車ごとに、進むタイム（0.1 秒単位）、通過したポジションのタイム、ペナルティ、コースアウトの報告。
  先にスタートした車（先にゴールするはずの車）を上に出す。
-->
<script lang="ts">
  import type { Run } from '../bindings/Run'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { courseClock } from '../clock.svelte'
  import { formatClock, formatTenths, formatTime, positionName } from '../format'
  import { outbox } from '../outbox.svelte'
  import EntryName from '../EntryName.svelte'
  import PenaltyEditor from '../PenaltyEditor.svelte'
  import { carName, lastPosition } from '../run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let positions = $derived(session.config.course.length)
  let running = $derived(snapshot.outcome.runs.filter((r) => r.status.type === 'Running'))

  /** 通過したポジション（スタートを除く）と、スタートからのタイム。 */
  function splits(run: Run): { position: number; time: number }[] {
    return run.passes.flatMap((slot, position) =>
      position > 0 && slot.type === 'Passed' ? [{ position, time: slot.time - run.start_time }] : [],
    )
  }

  function reportOff(run: Run) {
    const last = lastPosition(run)
    const where = positionName(last, positions)
    if (!confirm(`${carName(run)} を、${where}の後でコースアウト / リタイアしたと報告しますか？`)) return
    outbox.send(session.id, [
      { event: { type: 'ReportOff', run: run.id, last_position: last, at: 0 }, atNow: true },
    ])
  }
</script>

{#if running.length === 0}
  <p class="empty">走行中の車はありません。</p>
{:else}
  <ul>
    {#each running as run (run.id)}
      <li>
        <div class="head">
          <span class="who">
            <span class="car">{carName(run)}</span>
            <EntryName {snapshot} car={run.car} />
          </span>
          <span class="elapsed" aria-label="走行中のタイム">
            {courseClock.now === null ? '—' : formatTenths(courseClock.now - run.start_time)}
          </span>
        </div>
        <div class="splits">
          <span>{formatClock(run.start_time)} スタート</span>
          {#each splits(run) as { position, time } (position)}
            <span>{positionName(position, positions)} {formatTime(time)}</span>
          {/each}
        </div>
        <div class="actions">
          <PenaltyEditor session={session.id} {run} />
          <button type="button" class="off" onclick={() => reportOff(run)}>コースアウト</button>
        </div>
      </li>
    {/each}
  </ul>
{/if}

<style>
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    padding: 0.5rem 0;
    border-bottom: 1px solid var(--line);
  }
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 1rem;
  }
  .who {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0 0.5rem;
    min-width: 0;
  }
  .car {
    font-size: 1.75rem;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .elapsed {
    font-size: 2rem;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .splits {
    display: flex;
    flex-wrap: wrap;
    gap: 0 1rem;
    font-size: 0.875rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .actions button,
  .actions :global(button) {
    min-height: 2.75rem;
  }
  .empty {
    color: var(--muted);
  }
</style>
