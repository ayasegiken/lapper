<!--
  出走待ちの列。先頭（次にスタートする車）を大きく表示し、スタート地点の表示を兼ねる。
  運営の画面では縦の一覧にして、車を外す・並べ替える（取っ手をつかんで動かす）。車を入れるのは、欄の見出しの
  「割り込み」（operate/CutInDialog）、エントリーリスト、キーボードから。
-->
<script lang="ts">
  import type { SessionInfo } from './bindings/SessionInfo'
  import type { Snapshot } from './bindings/Snapshot'
  import EntryName from './EntryName.svelte'
  import { carLabel, carNumbers } from './car.svelte'
  import { edgeScroll, scrollParent } from './dragScroll'
  import { dequeue } from './operate/actions'
  import { keyboard } from './operate/keyboard.svelte'
  import { movable as movableIn, queueOrder } from './queueOrder.svelte'
  import { rerunCars } from './run'

  let {
    session,
    snapshot,
    operating,
  }: { session: SessionInfo; snapshot: Snapshot; operating: boolean } = $props()

  /** 運営の画面では、並べ替えを送ってから結果に反映されるまでの間、送った後の列を出す（queueOrder）。 */
  let queue = $derived(operating ? queueOrder.current(snapshot.outcome.queue) : snapshot.outcome.queue)
  /** 本人が並んだと知らせた車（練習会で本人の申告を受け付けているときだけ。運営の画面に「本人」と付ける）。 */
  let selfQueued = $derived(new Set(snapshot.practice?.self_queued ?? []))
  /** 再出走を待っている車と、列の中のその位置（同じ車が 2 回以上いれば先のほう）。 */
  let reruns = $derived(rerunCars(snapshot))
  function isRerun(i: number): boolean {
    const car = queue[i]
    return car !== undefined && reruns.has(car) && queue.indexOf(car) === i
  }
  /** キーボードで選んでいる位置。 */
  let selected = $derived(operating && keyboard.shown ? keyboard.queueIndex(queue) : -1)

  /** 列の `from` 番目の車を、`to` 番目（その車を除いた列での位置）に移す。 */
  function move(from: number, to: number) {
    queueOrder.move(session, queue, from, to)
  }

  function movable(i: number): boolean {
    return movableIn(queue, i)
  }

  // ---- 取っ手をつかんで動かす

  let list = $state<HTMLOListElement>()
  let drag = $state<{
    from: number
    pointer: number
    startY: number
    /** 指の今の縦の位置。 */
    clientY: number
    /** つかんだ時点からの縦のずれ（指の動きと、欄のスクロールの分）。 */
    dy: number
    /** つかんだ時点の、各行の縦の中心。 */
    centers: number[]
    /** ほかの行をずらす量（つかんだ行の高さと行の間隔）。 */
    shift: number
    /** 列を囲むスクロールする欄と、つかんだ時点のスクロールの位置。 */
    scroller: HTMLElement
    startScroll: number
  } | null>(null)

  /** 落とす位置（つかんだ車を除いた列での位置）。 */
  let dropAt = $derived.by(() => {
    if (!drag) return null
    const { from, centers, dy } = drag
    const y = centers[from]! + dy
    return centers.filter((c, j) => j !== from && c < y).length
  })

  function grab(event: PointerEvent, i: number) {
    if (!list || event.button !== 0 || !movable(i)) return
    event.preventDefault()
    const rows = [...list.children] as HTMLElement[]
    const rects = rows.map((r) => r.getBoundingClientRect())
    const gap = parseFloat(getComputedStyle(list).rowGap) || 0
    const scroller = scrollParent(list)
    drag = {
      from: i,
      pointer: event.pointerId,
      startY: event.clientY,
      clientY: event.clientY,
      dy: 0,
      centers: rects.map((r) => r.top + r.height / 2),
      shift: rects[i]!.height + gap,
      scroller,
      startScroll: scroller.scrollTop,
    }
    ;(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId)
    stopScroll?.()
    stopScroll = edgeScroll(scroller, () => drag?.clientY ?? 0, updateOffset)
  }

  function follow(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return
    drag.clientY = event.clientY
    updateOffset()
  }

  function updateOffset() {
    if (!drag) return
    drag.dy = drag.clientY - drag.startY + (drag.scroller.scrollTop - drag.startScroll)
  }

  /** 指が欄の端の近くにある間のスクロールを止める。 */
  let stopScroll: (() => void) | null = null
  $effect(() => () => stopScroll?.())

  function drop(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return
    const { from } = drag
    const to = dropAt
    drag = null
    stopScroll?.()
    if (to !== null && to !== from) move(from, to)
  }

  function cancel() {
    drag = null
    stopScroll?.()
  }

  /** 行の縦のずれ。つかんだ行は指に付いていき、間の行は 1 行ぶん詰める。 */
  function offset(j: number): number {
    if (!drag || dropAt === null) return 0
    const { from, dy, shift } = drag
    if (j === from) return dy
    if (j > from && j <= dropAt) return -shift
    if (j < from && j >= dropAt) return shift
    return 0
  }
</script>

{#if operating}
  {#if queue.length === 0}
    <p class="empty">
      出走待ちの車はありません。{#if snapshot.practice?.next_auto_number}フルオートなので、次のスタートは
        {snapshot.practice.next_auto_number} として記録します。{/if}
    </p>
  {:else}
    <ol class="rows" class:dragging={drag !== null} bind:this={list}>
      {#each queue as car, i (i)}
        <li
          class:head={i === 0}
          class:grabbed={drag?.from === i}
          class:kb-selected={selected === i}
          class:kb-active={selected === i && keyboard.area === 'queue'}
          style:transform="translateY({offset(i)}px)"
        >
          <button
            type="button"
            class="handle"
            aria-label="{carLabel(car)} をつかんで動かす"
            title={movable(i) ? 'つかんで上下に動かす' : '同じ車が先にいるので動かせません'}
            disabled={!movable(i)}
            onpointerdown={(e) => grab(e, i)}
            onpointermove={follow}
            onpointerup={drop}
            onpointercancel={cancel}
            onlostpointercapture={cancel}>⠿</button
          >
          <span class="order">{i === 0 ? '次' : i + 1}</span>
          <span class="who">
            <span class="car"
              >{carNumbers.label(car)}{#if isRerun(i)}<span class="rerun">再出走</span>{:else if selfQueued.has(car)}<span
                  class="self"
                  title="本人が自分の端末から、列に並んだと知らせました">本人</span
                >{/if}</span
            >
            <EntryName {snapshot} {car} />
          </span>
          <span class="actions">
            <button type="button" class="remove" aria-label="{carLabel(car)} を列から外す" onclick={() => dequeue(session, car)}
              >×</button
            >
          </span>
        </li>
      {/each}
    </ol>
    <p class="count">{queue.length} 台待ち</p>
  {/if}
{:else if queue.length === 0}
  <p class="empty">出走待ちの車はありません。</p>
{:else}
  <section class="next" aria-label="次の車">
    <span class="label">次</span>
    <span class="car">{queue[0]}</span>
    {#if isRerun(0)}<span class="rerun large">再出走</span>{/if}
    <EntryName {snapshot} car={queue[0]} large />
  </section>
  {#if queue.length > 1}
    <ol class="chips" start="2">
      {#each queue.slice(1) as car, i (i)}
        <li>
          <span>{carNumbers.label(car)}</span>
          {#if isRerun(i + 1)}<span class="rerun">再出走</span>{/if}
          <EntryName {snapshot} {car} />
        </li>
      {/each}
    </ol>
  {/if}
  <p class="count">{queue.length} 台待ち</p>
{/if}

<style>
  /* 見る人向け */
  .next {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 1rem;
    padding: 1rem 1.5rem;
    border-radius: 0.75rem;
    background: var(--surface);
  }
  .label {
    font-size: 1.5rem;
    color: var(--muted);
  }
  .next .car {
    font-size: clamp(3rem, 20cqi, 10rem);
    font-weight: bold;
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    padding: 0;
    list-style: none;
  }
  .chips li {
    display: flex;
    flex-direction: column;
    align-items: center;
    max-width: 12rem;
    min-width: 3.5rem;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    font-size: 1.75rem;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  /* 運営の画面 */
  .rows {
    display: flex;
    flex-direction: column;
    gap: 0.375rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  /* 取っ手、順番、車番、操作を 1 行目に、エントリー名を車番の下に置く */
  .rows li {
    display: grid;
    grid-template-columns: auto auto 1fr auto;
    align-items: center;
    gap: 0 0.5rem;
    padding: 0.25rem 0.375rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--background);
    font-variant-numeric: tabular-nums;
  }
  .rows.dragging li {
    transition: transform 0.15s;
  }
  .rows li.grabbed {
    position: relative;
    z-index: 1;
    transition: none;
    box-shadow: 0 0.25rem 0.75rem rgb(0 0 0 / 0.25);
  }
  .rows li.head {
    background: var(--surface);
  }
  /* キーボードで選んでいる車。選ぶ対象がこの列なら実線、そうでなければ破線 */
  .rows li.kb-selected {
    outline: 2px dashed var(--focus);
    outline-offset: 1px;
  }
  .rows li.kb-active {
    outline-style: solid;
  }
  .rows button {
    min-width: 2.75rem;
    min-height: 2.75rem;
    padding: 0;
  }
  .handle {
    /* 取っ手の上では、指で動かしても画面をスクロールしない */
    touch-action: none;
    cursor: grab;
    font-size: 1.25rem;
    color: var(--muted);
    border: none;
    background: none;
  }
  .grabbed .handle {
    cursor: grabbing;
  }
  .order {
    min-width: 1.5rem;
    color: var(--muted);
    text-align: right;
  }
  .who {
    display: contents;
  }
  .who > :global(.entry) {
    grid-column: 3 / 5;
    grid-row: 2;
  }
  .handle,
  .order {
    grid-row: 1 / 3;
  }
  .rows .car {
    font-size: 1.75rem;
    font-weight: bold;
  }
  .rows .head .car {
    font-size: clamp(1.75rem, 12cqi, 4rem);
    line-height: 1.1;
  }
  .actions {
    display: flex;
    gap: 0.25rem;
  }
  /* 中断で止まって走り直す車 */
  .rerun {
    margin-left: 0.375rem;
    padding: 0 0.3rem;
    border-radius: 0.25rem;
    font-size: 0.75rem;
    font-weight: bold;
    vertical-align: middle;
    color: var(--text);
    background: var(--warn-surface);
  }
  .self {
    margin-left: 0.375rem;
    padding: 0 0.3rem;
    border-radius: 0.25rem;
    font-size: 0.75rem;
    vertical-align: middle;
    color: var(--text);
    background: var(--accent-surface);
  }
  .rerun.large {
    margin-left: 0;
    font-size: 1.25rem;
  }
  .chips .rerun {
    margin-left: 0;
  }
  .count,
  .empty {
    color: var(--muted);
  }
</style>
