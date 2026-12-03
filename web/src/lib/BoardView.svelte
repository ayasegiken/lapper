<!--
  会場の大きな画面（`#board-start` と `#board-goal`）。テレビやモニターに全画面で出す。タブや見出しは出さない。
  - スタート用: 直近の結果を 1 行と、出走待ちの列の先頭から 3 台（車番、エントリー名、クラス）。
  - ゴール用: 直近の結果だけを、とても大きく。
  直近の結果は、車番、エントリー名、結果（ペナルティ込みのタイム、MC、DNF）、ペナルティ、トップとの差
  （クラスがあればクラスのトップ、なければ総合のトップ。この走行がトップなら 2 番手との差）。新しい結果が来たら少しの間目立たせる。
  中断中とつながっていないことは、下の端に小さく出す。
-->
<script lang="ts">
  import { latestResult, type Gap } from './board'
  import type { Snapshot } from './bindings/Snapshot'
  import { carLabel } from './car.svelte'
  import { entryOf } from './entries'
  import { formatTime } from './format'
  import { describePenalty } from './penalty.svelte'
  import { resultText } from './run'

  let { snapshot, kind, connected }: { snapshot: Snapshot; kind: 'start' | 'goal'; connected: boolean } = $props()

  /** スタート用に出す出走待ちの台数。 */
  const QUEUED = 3
  /** 新しい結果を目立たせる時間（ミリ秒）。 */
  const FRESH_MS = 4_000

  let latest = $derived(latestResult(snapshot))
  let latestEntry = $derived(latest ? entryOf(snapshot, latest.run.car) : undefined)
  let queued = $derived(snapshot.outcome.queue.slice(0, QUEUED))
  let suspended = $derived(snapshot.outcome.suspended_since != null)

  // 新しい結果が来たら、少しの間目立たせる（開いたときに出ていた結果は目立たせない）
  let seen: number | null | undefined = undefined
  let fresh = $state(false)
  let timer: ReturnType<typeof setTimeout> | undefined
  $effect(() => {
    const id = latest?.run.id ?? null
    if (seen !== undefined && id !== null && id !== seen) {
      fresh = true
      clearTimeout(timer)
      timer = setTimeout(() => (fresh = false), FRESH_MS)
    }
    seen = id
  })
  $effect(() => () => clearTimeout(timer))

  /** トップとの差の文。`short` なら、トップのときの 2 番手との差を短く書く（スタート用の 1 行に収めるため）。 */
  function gapText(gap: Gap, scope: string | null, short = false): string {
    const who = scope ? `${scope} ` : ''
    if (gap.kind === 'behind') return `${who}トップと +${formatTime(gap.gap)}`
    if (gap.lead === null) return `${who}トップ`
    return short ? `${who}トップ −${formatTime(gap.lead)}` : `${who}トップ（2 番手と −${formatTime(gap.lead)}）`
  }
</script>

<div class="board {kind}">
  {#if kind === 'start'}
    <section class="latest" class:fresh>
      {#if latest}
        <span class="number">{carLabel(latest.run.car!)}</span>
        <span class="name">{latestEntry?.name ?? ''}</span>
        <span class="result">{resultText(latest.run)}</span>
        <span class="penalty">{describePenalty(latest.run.penalty)}</span>
        <span class="gap">{latest.gap ? gapText(latest.gap, latest.scope, true) : ''}</span>
      {:else}
        <span class="empty">まだ結果はありません</span>
      {/if}
    </section>
    <ol class="queue">
      {#each { length: QUEUED } as _, i (i)}
        {@const car = queued[i]}
        {@const entry = car === undefined ? undefined : entryOf(snapshot, car)}
        <li>
          <span class="order">{i === 0 ? '次' : i + 1}</span>
          {#if car !== undefined}
            <span class="number">{carLabel(car)}</span>
            <span class="name">{entry?.name ?? ''}</span>
            <span class="class">{entry?.class ?? ''}</span>
          {/if}
        </li>
      {/each}
    </ol>
  {:else}
    <section class="latest" class:fresh>
      {#if latest}
        <p class="who">
          <span class="number">{carLabel(latest.run.car!)}</span>
          <span class="name">{latestEntry?.name ?? ''}</span>
        </p>
        <p class="result">{resultText(latest.run)}</p>
        <p class="detail">
          <span class="penalty">{describePenalty(latest.run.penalty)}</span>
          <span class="gap">{latest.gap ? gapText(latest.gap, latest.scope) : ''}</span>
        </p>
      {:else}
        <p class="empty">まだ結果はありません</p>
      {/if}
    </section>
  {/if}
  {#if suspended || !connected}
    <p class="status" role="status">
      {suspended ? '中断中' : ''}{suspended && !connected ? ' / ' : ''}{connected ? '' : 'サーバーとつながっていません'}
    </p>
  {/if}
</div>

<style>
  .board {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    font-variant-numeric: tabular-nums;
    color: var(--text);
    background: var(--background);
  }
  .number {
    font-weight: bold;
    white-space: nowrap;
  }
  .name,
  .class {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .class,
  .penalty {
    color: var(--muted);
  }
  .gap {
    white-space: nowrap;
  }
  .empty {
    color: var(--muted);
  }
  .fresh {
    background: var(--accent-surface);
  }
  .latest {
    transition: background-color 0.6s;
  }

  /* スタート用: 上に直近の結果を 1 行、下に出走待ちを 3 行 */
  .start .latest {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto auto;
    align-items: baseline;
    gap: 0 2vw;
    padding: 2vh 3vw;
    font-size: min(5vw, 9vh);
    border-bottom: 0.4vh solid var(--line);
  }
  .start .latest .result {
    font-weight: bold;
  }
  .start .latest .penalty,
  .start .latest .gap {
    font-size: 0.6em;
  }
  .start .latest .empty {
    grid-column: 1 / -1;
  }
  .queue {
    display: flex;
    flex: 1;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .queue li {
    display: grid;
    flex: 1;
    grid-template-columns: 1.6em auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0 3vw;
    padding: 0 3vw;
    font-size: min(7vw, 13vh);
    border-bottom: 1px solid var(--line);
  }
  .queue li:first-child {
    font-weight: bold;
  }
  .order {
    font-size: 0.6em;
    color: var(--muted);
  }
  .queue .class {
    font-size: 0.6em;
  }

  /* ゴール用: 直近の結果だけを、とても大きく */
  .goal .latest {
    display: flex;
    flex: 1;
    flex-direction: column;
    justify-content: center;
    padding: 2vh 4vw;
    text-align: center;
  }
  .goal p {
    margin: 0;
  }
  .goal .who {
    display: flex;
    justify-content: center;
    gap: 3vw;
    font-size: min(6vw, 10vh);
  }
  .goal .result {
    font-size: min(22vw, 40vh);
    font-weight: bold;
    line-height: 1.05;
  }
  .goal .detail {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0 4vw;
    font-size: min(5vw, 9vh);
  }
  .goal .empty {
    font-size: min(6vw, 10vh);
  }

  .status {
    position: absolute;
    right: 1vw;
    bottom: 1vh;
    margin: 0;
    padding: 0.2em 0.6em;
    border-radius: 0.3em;
    font-size: min(2.5vw, 4vh);
    font-weight: bold;
    color: var(--warn);
    background: var(--warn-surface);
  }
</style>
