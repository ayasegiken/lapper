<!--
  見る人向けの画面の速報。新しくゴールした走行が総合ベストかクラスベストを更新したら、画面の下に 15 秒出す。
  - ゴールしてから少し待ってから（SETTLE_MS）、そのときの結果で比べる（ゴールの直後に入れたペナルティを含めるため）。
  - 比べるのは、ペナルティ込みの結果（順位と同じ）。同じタイムは更新にしない。最初のタイムは、短縮の秒数なしで出す。
  - 運営の訂正でベストが変わっても出さない（新しくゴールした走行だけ）。出した知らせは、後で訂正されても取り消さない。
  - 続けて更新されたら、新しいものを上に積む（それぞれ 15 秒で消える）。画面を開いた時点でゴールしていた走行は出さない。
-->
<script lang="ts">
  import type { Run } from './bindings/Run'
  import type { Snapshot } from './bindings/Snapshot'
  import { judgeBest, type BestFlash } from './bestFlash'
  import { carLabel } from './car.svelte'
  import { formatTime } from './format'
  import { NO_CLASS } from './standings'

  let { snapshot }: { snapshot: Snapshot } = $props()

  /** ゴールしてから比べるまで待つ時間（ミリ秒）。 */
  const SETTLE_MS = 5_000
  /** 出しておく時間（ミリ秒）。 */
  const SHOW_MS = 15_000
  /** 一度に出す数。 */
  const MAX_SHOWN = 3

  // どれも $state にしない（結果が届くたびに読み書きする）
  let session: number | null = null
  /** 比べる相手に数えた走行（ゴールして比べ終えたもの、画面を開いた時点でゴールしていたもの）。 */
  let counted = new Set<number>()
  /** ゴールして、比べるのを待っている走行と、そのタイマー。 */
  let pending = new Map<number, ReturnType<typeof setTimeout>>()
  /** 最後に届いた結果（比べるときに使う）。 */
  let latest: Snapshot | null = null
  let nextKey = 1

  let shown = $state<BestFlash[]>([])

  /** ゴールした走行か、手で入れた走行（どちらも新しい結果として比べる）。 */
  function hasFinished(run: Run): boolean {
    return run.status.type === 'Finished' || run.status.type === 'Manual'
  }

  function reset(next: Snapshot) {
    for (const timer of pending.values()) clearTimeout(timer)
    pending = new Map()
    session = next.session
    counted = new Set(next.outcome.runs.filter(hasFinished).map((r) => r.id))
    shown = []
  }

  function settle(id: number) {
    pending.delete(id)
    if (!latest) return
    const flash = judgeBest(latest, counted, id, nextKey++)
    counted.add(id)
    if (!flash) return
    shown = [flash, ...shown].slice(0, MAX_SHOWN)
    setTimeout(() => (shown = shown.filter((f) => f.key !== flash.key)), SHOW_MS)
  }

  $effect(() => {
    latest = snapshot
    if (snapshot.session !== session) {
      reset(snapshot)
      return
    }
    for (const run of snapshot.outcome.runs) {
      if (!hasFinished(run) || counted.has(run.id) || pending.has(run.id)) continue
      const id = run.id
      pending.set(
        id,
        setTimeout(() => settle(id), SETTLE_MS),
      )
    }
  })

  $effect(() => () => {
    for (const timer of pending.values()) clearTimeout(timer)
  })

  function headline(flash: BestFlash): string {
    if (flash.kind === 'overall') return '総合ベスト'
    return flash.class === NO_CLASS ? 'クラスなしのベスト' : `${flash.class} クラスベスト`
  }
</script>

{#if shown.length > 0}
  <div class="flashes" role="status" aria-live="polite">
    {#each shown as flash (flash.key)}
      <div class="flash" class:overall={flash.kind === 'overall'}>
        <span class="line">
          <span class="kind">{headline(flash)}{flash.gain === null ? '' : '更新'}</span>
          <span class="car">{carLabel(flash.car)}</span>
          {#if flash.name}<span class="name">{flash.name}</span>{/if}
          {#if flash.class && flash.kind === 'overall'}<span class="class">{flash.class}</span>{/if}
        </span>
        <span class="line">
          <span class="time">{formatTime(flash.time)}</span>
          {#if flash.gain !== null}<span class="gain">−{formatTime(flash.gain)}</span>{/if}
        </span>
        <button type="button" aria-label="閉じる" onclick={() => (shown = shown.filter((f) => f.key !== flash.key))}
          >×</button
        >
      </div>
    {/each}
  </div>
{/if}

<style>
  /* 画面の下に重ねて出す（表を押し下げない） */
  .flashes {
    position: fixed;
    left: 0.75rem;
    right: 0.75rem;
    bottom: calc(0.75rem + env(safe-area-inset-bottom));
    z-index: 10;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.5rem;
    pointer-events: none;
  }
  /* 1 行目に何のベストかと誰か、2 行目にタイムと短縮。右に「×」 */
  .flash {
    pointer-events: auto;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    column-gap: 0.5rem;
    box-sizing: border-box;
    width: min(40rem, 100%);
    padding: 0.375rem 0.375rem 0.375rem 0.75rem;
    border: 2px solid var(--accent);
    border-radius: 0.5rem;
    color: var(--text);
    background: var(--accent-surface);
    box-shadow: 0 0.25rem 1rem rgb(0 0 0 / 0.4);
    animation: in 0.25s ease-out;
  }
  .flash.overall {
    border-color: var(--ok);
  }
  .kind {
    flex: none;
    font-weight: bold;
    color: var(--accent);
  }
  .overall .kind {
    color: var(--ok);
  }
  .line {
    grid-column: 1;
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
    min-width: 0;
    white-space: nowrap;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .car {
    flex: none;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .class {
    flex: none;
    padding: 0 0.3rem;
    border-radius: 0.25rem;
    font-size: 0.875rem;
    background: var(--surface);
  }
  .time {
    font-size: 1.25rem;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .gain {
    font-weight: bold;
    font-variant-numeric: tabular-nums;
    color: var(--ok);
  }
  button {
    grid-column: 2;
    grid-row: 1 / 3;
    min-width: 2.75rem;
    min-height: 2.75rem;
    font: inherit;
  }
  /* スマートフォンの幅では、2 件まで（表を覆いすぎないように） */
  @media (max-width: 30rem) {
    .flash:nth-child(n + 3) {
      display: none;
    }
  }
  @keyframes in {
    from {
      opacity: 0;
      transform: translateY(0.5rem);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .flash {
      animation: none;
    }
  }
</style>
