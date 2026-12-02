<!--
  見る人向けの、コース上の車。走行中の車ごとに、進むタイム（0.1 秒単位）、通過したポジションのタイム、その車のこれまでのベスト。
  先にスタートした車（先にゴールするはずの車）を上に出す。操作はない（運営の画面の operate/CoursePanel と同じ中身を見るだけ）。
  進むタイムは、サーバーの合図で合わせたコースの時計（clock.svelte）から出すので、通信の遅れの分（数十ミリ秒）ずれる。
-->
<script lang="ts">
  import type { SessionInfo } from './bindings/SessionInfo'
  import type { Snapshot } from './bindings/Snapshot'
  import { courseClock } from './clock.svelte'
  import EntryName from './EntryName.svelte'
  import { formatTenths, formatTime, positionName } from './format'
  import { carName, passedSplits } from './run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let positions = $derived(session.config.course.length)
  let running = $derived(snapshot.outcome.runs.filter((r) => r.status.type === 'Running'))
  /** 車ごとのベスト（ペナルティ込み）。 */
  let bests = $derived(new Map(snapshot.standings.flatMap((s) => (s.best ? [[s.car, s.best[1]] as const] : []))))
</script>

{#if running.length === 0}
  <p class="empty">走行中の車はありません。</p>
{:else}
  <ul>
    {#each running as run (run.id)}
      {@const best = run.car == null ? undefined : bests.get(run.car)}
      <li>
        <div class="head">
          <span class="who">
            <span class="car">{carName(run)}</span>
            <EntryName {snapshot} car={run.car} large />
          </span>
          <span class="elapsed" aria-label="走行中のタイム">
            {courseClock.now === null ? '—' : formatTenths(Math.max(0, courseClock.now - run.start_time))}
          </span>
        </div>
        <div class="splits">
          {#each passedSplits(run) as { position, time } (position)}
            <span>{positionName(position, positions)} {formatTime(time)}</span>
          {/each}
          {#if best !== undefined}<span class="best">ベスト {formatTime(best)}</span>{/if}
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
    padding: 0.75rem 0;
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
    font-size: 2rem;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .elapsed {
    font-size: 2.5rem;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .splits {
    display: flex;
    flex-wrap: wrap;
    gap: 0 1rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .best {
    margin-left: auto;
  }
  .empty {
    color: var(--muted);
  }
</style>
