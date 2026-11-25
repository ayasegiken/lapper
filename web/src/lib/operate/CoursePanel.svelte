<!--
  コース上の車。走行中の車ごとに、進むタイム（0.1 秒単位）、通過したポジションのタイム、ペナルティ、コースアウトの報告。
  DNF はここでは出さない（押しても車はコースに残り、後続の車の通過を受け取ってしまう）。失格はゴールの後に「最近ゴールした車」で付ける。
  先にスタートした車（先にゴールするはずの車）を上に出す。
-->
<script lang="ts">
  import type { Run } from '../bindings/Run'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { courseClock } from '../clock.svelte'
  import { formatClock, formatTenths, formatTime, positionName } from '../format'
  import EntryName from '../EntryName.svelte'
  import PenaltyEditor from '../PenaltyEditor.svelte'
  import { carName } from '../run'
  import { reportOff } from './actions'
  import { keyboard } from './keyboard.svelte'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let positions = $derived(session.config.course.length)
  let running = $derived(snapshot.outcome.runs.filter((r) => r.status.type === 'Running'))
  /** キーボードで選んでいる走行。 */
  let selected = $derived(keyboard.shown ? keyboard.courseRun(running) : null)

  /** 通過したポジション（スタートを除く）と、スタートからのタイム。 */
  function splits(run: Run): { position: number; time: number }[] {
    return run.passes.flatMap((slot, position) =>
      position > 0 && slot.type === 'Passed' ? [{ position, time: slot.time - run.start_time }] : [],
    )
  }

</script>

{#if running.length === 0}
  <p class="empty">走行中の車はありません。</p>
{:else}
  <ul>
    {#each running as run (run.id)}
      <li class:kb-selected={selected === run} class:kb-active={selected === run && keyboard.area === 'course'}>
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
          <PenaltyEditor session={session.id} {run} dnf={false} />
          <button type="button" class="off" onclick={() => reportOff(session, run)}>コースアウト</button>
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
  /* キーボードで選んでいる車。選ぶ対象がコース上の車なら実線、そうでなければ破線 */
  li.kb-selected {
    margin: 0 -0.375rem;
    padding: 0.5rem 0.375rem;
    border-radius: 0.375rem;
    outline: 2px dashed var(--focus);
    outline-offset: -2px;
  }
  li.kb-active {
    outline-style: solid;
  }
</style>
