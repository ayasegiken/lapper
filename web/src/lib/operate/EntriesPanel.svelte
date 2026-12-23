<!--
  運営の画面の「エントリーリスト」。自動の列入れの状態（何本目か、次に入れる車）と、エントリーの一覧。
  一覧の中の「ここから列に入れる」の棒が、自動の列入れで次に見る位置。自動で列に入れると 1 つずつ下がり、
  取っ手をつかんで上下に動かすと、どこから入れるかを手で変えられる。一覧から車を手で列に入れることもできる。
  棒が下がると、欄をスクロールしてついていく（運営が欄をスクロールして別のところを見ているときは除く。下の「ついていく」）。
  「DNS」で、その車の次の本目を DNS（出走しない）にする（列にいれば外す）。中断で止まって再出走を待っている車なら、
  その本目を DNS にする（再出走を決める前はできない）。DNS にした本目の印を押すと取り消せる。
  練習会で本人の申告を受け付けていれば、本人が知らせた列と DNS に「本人」と付ける。今日はもう走らない車には
  「今日は終わり」と付け（自動の列入れは飛ばす）、押すと取り消せる。
  自動の列入れの切り替えとエントリーリストの編集は、設定（AutoQueueSettings、EntriesDialog）で行う。
-->
<script lang="ts">
  import { tick } from 'svelte'
  import { changeAutoQueue, setWithdrawn } from '../api'
  import type { AutoQueue } from '../bindings/AutoQueue'
  import type { AutoQueueChange } from '../bindings/AutoQueueChange'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { entryOf, nextHeatQuestion } from '../entries'
  import { carLabel, carNumbers } from '../car.svelte'
  import { edgeScroll, scrollParent } from '../dragScroll'
  import { awaitingRerun, dnsByCar, dnsHeat as dnsHeatOf, heatsByCar, rerunHeat as rerunHeatOf } from '../run'
  import { outbox } from '../outbox.svelte'
  import { cancelDns, enqueue as enqueueCar, markDns } from './actions'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let auto = $derived(snapshot.auto_queue)
  let entries = $derived(snapshot.entries)
  /** 「列へ」で送って、結果に反映されるのを待っている車（続けて押して二重に入れないように）。送り終えたら空にする。 */
  let sending = $state.raw(new Set<number>())
  $effect(() => {
    if (outbox.pending === 0) sending = new Set()
  })
  /** 列にいる車（送っている車を含む）。 */
  let queued = $derived(new Set([...snapshot.outcome.queue, ...sending]))
  /** この本目ですでに列に入れた車（自動の列入れは飛ばす）。 */
  let thisHeat = $derived(new Set(auto.this_heat))
  /** 車ごとの走行の数（再出走になった走行は数えない）。 */
  let runs = $derived.by(() => {
    const counts = new Map<number, number>()
    for (const run of snapshot.outcome.runs) {
      if (run.car != null && run.result.type !== 'Rerun') counts.set(run.car, (counts.get(run.car) ?? 0) + 1)
    }
    return counts
  })

  /** 車ごとの、DNS にした本目。 */
  let dns = $derived(dnsByCar(snapshot.outcome.dns))
  let heats = $derived(heatsByCar(snapshot.outcome.runs, snapshot.outcome.dns))
  /** 中断で止まって、まだ再出走を決めていない車（決めるまで DNS にはできない）。 */
  let undecided = $derived(new Set(awaitingRerun(snapshot).map((run) => run.car)))
  /** 本人が知らせた列と DNS、今日はもう走らない車（練習会だけ）。 */
  let selfQueued = $derived(new Set(snapshot.practice?.self_queued ?? []))
  let selfDns = $derived(new Set((snapshot.practice?.self_dns ?? []).map((d) => `${d.car}:${d.heat}`)))
  let withdrawn = $derived(new Map((snapshot.practice?.withdrawn ?? []).map((w) => [w.car, w])))
  const rerunHeat = (car: number) => rerunHeatOf(heats, car)
  const dnsHeat = (car: number) => dnsHeatOf(heats, car)

  let busy = $state(false)
  let error = $state<string | null>(null)

  /** 今日はもう走らない、を取り消す。 */
  async function cancelWithdrawn(car: number) {
    if (!confirm(`${carLabel(car)} の「今日はもう走らない」を取り消しますか？自動の列入れが、また列に入れるようになります。`)) return
    busy = true
    error = null
    try {
      await setWithdrawn(session.id, { car, withdrawn: false })
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }

  /** 自動の列入れを変える。うまくいかなければ理由を出して `false` を返す。 */
  async function change(body: AutoQueueChange): Promise<boolean> {
    busy = true
    error = null
    try {
      await changeAutoQueue(session.id, body)
      return true
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
      return false
    } finally {
      busy = false
    }
  }

  function nextHeat() {
    const left = auto.next === null ? null : carLabel(auto.next)
    if (!confirm(nextHeatQuestion(auto.heat + 1, auto.enabled, left))) return
    void change({ type: 'NextHeat', from: auto.heat })
  }

  function enqueue(car: number) {
    if (queued.has(car)) return
    sending = new Set([...sending, car])
    enqueueCar(session, car)
  }

  // ---- 「ここから列に入れる」の棒

  let list = $state<HTMLOListElement>()
  let bar = $state<HTMLElement>()
  let drag = $state<{
    pointer: number
    startY: number
    /** 指の今の縦の位置。 */
    clientY: number
    /** つかんだ時点からの縦のずれ（指の動きと、欄のスクロールの分）。 */
    dy: number
    /** つかんだ時点の棒の位置を、棒がないとしたときの縦の位置で。 */
    base: number
    /** つかんだ時点の各行の縦の中心を、棒がないとしたときの位置で。 */
    centers: number[]
    scroller: HTMLElement
    startScroll: number
  } | null>(null)
  /** 送った棒の位置。結果に反映されるまで出しておく（`from` は送ったときの状態）。 */
  let pending = $state<{ index: number; from: AutoQueue } | null>(null)
  $effect(() => {
    if (pending && auto !== pending.from) pending = null
  })

  /** 動かしている棒を落とす位置（その位置のエントリーの前。エントリーの数なら最後）。 */
  let target = $derived.by(() => {
    if (!drag) return null
    const y = drag.base + drag.dy
    return drag.centers.filter((c) => c < y).length
  })
  /** 画面に出す棒の位置。 */
  let cursor = $derived(Math.min(target ?? pending?.index ?? auto.next_index, entries.length))
  /** 棒の位置から入れるとしたときに、次に入る車（この本目ですでに入れた車は飛ばす）。 */
  let nextAt = $derived(entries.findIndex((e, i) => i >= cursor && !thisHeat.has(e.car)))
  let next = $derived(nextAt === -1 ? undefined : entries[nextAt])

  /** 棒をこの位置に動かす。 */
  function setCursor(index: number) {
    if (index === auto.next_index && pending === null) return
    pending = { index, from: auto }
    void change({ type: 'SetNext', car: entries[index]?.car ?? null }).then((ok) => {
      if (!ok) pending = null
    })
  }

  function grab(event: PointerEvent) {
    if (!list || !bar || event.button !== 0) return
    event.preventDefault()
    const rows = [...list.querySelectorAll<HTMLElement>(':scope > li.entry')]
    if (rows.length === 0) return
    const at = cursor
    const gap = parseFloat(getComputedStyle(list).rowGap) || 0
    // 棒より下の行は、棒の高さと行の間隔の分だけ下にある
    const height = bar.getBoundingClientRect().height + gap
    const rects = rows.map((r) => r.getBoundingClientRect())
    const scroller = scrollParent(list)
    drag = {
      pointer: event.pointerId,
      startY: event.clientY,
      clientY: event.clientY,
      dy: 0,
      base: at < rects.length ? rects[at]!.top - height - gap / 2 : rects[rects.length - 1]!.bottom + gap / 2,
      centers: rects.map((r, j) => r.top + r.height / 2 - (j >= at ? height : 0)),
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
    const to = target
    drag = null
    stopScroll?.()
    if (to !== null) setCursor(to)
  }

  function cancel() {
    drag = null
    stopScroll?.()
  }

  /** 取っ手にフォーカスがあるときの ↑↓（1 つずつ）、Home（先頭）、End（最後）。 */
  function key(event: KeyboardEvent) {
    const to =
      event.key === 'ArrowUp'
        ? cursor - 1
        : event.key === 'ArrowDown'
          ? cursor + 1
          : event.key === 'Home'
            ? 0
            : event.key === 'End'
              ? entries.length
              : null
    if (to === null || event.altKey || event.ctrlKey || event.metaKey) return
    // 運営の画面のキーボードの操作（↑↓ で出走待ちの車を選ぶ）に渡さない
    event.preventDefault()
    event.stopPropagation()
    const clamped = Math.max(0, Math.min(entries.length, to))
    if (clamped !== cursor) setCursor(clamped)
  }

  // ---- 棒が下がったら、欄をスクロールしてついていく
  //
  // 下がる前の棒が欄に見えていれば、下がった棒と、その下の数行が見えるようにスクロールする。
  // 下がる前の棒が欄の外にあれば、運営がほかのところを見ているかもしれないので、次のときだけついていく:
  // マウスのある端末で、ポインタがカードの上にない（ほかの欄を操作していて、棒が下がって見えなくなった）。
  // タッチの端末はポインタの位置が分からないので、棒が欄の外にあればついていかない（自分でスクロールして戻す）。
  // 欄が画面ごとスクロールする並べ方（狭い画面）では、ほかの欄まで動かしてしまうので、ついていかない。

  /** 棒の下に見せておく行の数。 */
  const FOLLOW_ROWS = 2
  /** 前に画面に出した棒の位置（下がったかを比べる。描画とは関係ないので `$state` にしない）。 */
  let shownCursor = -1

  $effect.pre(() => {
    const now = cursor
    const before = shownCursor
    shownCursor = now
    // つかんで動かしている間は、端の近くのスクロールに任せる
    if (before < 0 || now <= before || drag || !list || !bar) return
    const card = list.closest('section')
    const scroller = scrollParent(list)
    if (!card || scroller === card || !card.contains(scroller)) return
    // DOM が変わる前（棒が下がる前）の位置で決める
    if (!inView(bar, scroller)) {
      const hover = matchMedia('(hover: hover)').matches
      if (!hover || card.matches(':hover')) return
    }
    void tick().then(() => {
      if (bar && list) reveal(bar, scroller, list)
    })
  })

  /** `element` の一部でも `scroller` の見えている範囲にあるか。 */
  function inView(element: HTMLElement, scroller: HTMLElement): boolean {
    const r = element.getBoundingClientRect()
    const view = scroller.getBoundingClientRect()
    return r.bottom > view.top && r.top < view.bottom
  }

  /** 棒と、その下の `FOLLOW_ROWS` 行が見えるように、`scroller` だけをスクロールする（ページは動かさない）。 */
  function reveal(element: HTMLElement, scroller: HTMLElement, rows: HTMLElement) {
    const r = element.getBoundingClientRect()
    const view = scroller.getBoundingClientRect()
    const row = rows.querySelector<HTMLElement>(':scope > li.entry')?.getBoundingClientRect().height ?? 0
    const gap = parseFloat(getComputedStyle(rows).rowGap) || 0
    // 欄が低くても、棒そのものは見えるように
    const below = Math.min(FOLLOW_ROWS * (row + gap), Math.max(0, view.height - r.height) / 2)
    const by =
      r.bottom + below > view.bottom ? r.bottom + below - view.bottom : r.top < view.top ? r.top - view.top : 0
    if (by !== 0) scroller.scrollBy({ top: by, behavior: 'smooth' })
  }

  /** 棒の説明（画面の読み上げ用）。 */
  let cursorText = $derived(
    cursor >= entries.length
      ? `${auto.heat} 本目はここまで`
      : `${cursor + 1} 番目の ${carLabel(entries[cursor]!.car)} から`,
  )
</script>

<p class="status" class:off={!auto.enabled}>
  <strong>{auto.heat} 本目</strong>
  {#if entries.length === 0}
    エントリーリストがありません。下の帯の「設定」の「エントリーリストを編集」から入れてください。
  {:else if next}
    次に入れる車: {carLabel(next.car)}{next.name ? ` ${next.name}` : ''}
    {#if auto.enabled && queued.has(next.car)}
      （前の本目の分がまだ列にいるので、スタートするまで待ちます）
    {/if}
  {:else}
    {auto.heat} 本目に列に入れる車は残っていません。
  {/if}
  {#if entries.length > 0}
    <button type="button" class="heat" class:primary={!next} disabled={busy} onclick={nextHeat}>
      {auto.heat + 1} 本目を始める
    </button>
  {/if}
</p>
{#if error}
  <p class="error" role="alert">変更できませんでした（{error}）</p>
{/if}

{#if entries.length > 0}
  <!-- 棒は 1 つの要素のまま、CSS の order で行の間に置く（つかんでいる間に作り直されないように） -->
  <ol class="list" bind:this={list}>
    {#each entries as entry, i (entry.car)}
      {@const done = thisHeat.has(entry.car)}
      <li
        class="entry"
        class:next={nextAt === i}
        class:skip={(i >= cursor && done && !queued.has(entry.car)) || withdrawn.has(entry.car)}
        style:order={i < cursor ? i : i + 1}
      >
        <span class="order">{i + 1}</span>
        <span class="car">{carNumbers.label(entry.car)}</span>
        <span class="who">
          {#if entry.class}<span class="class">{entry.class}</span>{/if}
          <span class="name">{entry.name}</span>
        </span>
        <span class="state">
          {#each [...(dns.get(entry.car) ?? [])].sort((a, b) => a - b) as heat (heat)}
            <button
              type="button"
              class="badge dns"
              title="{heat} 本目は DNS（出走しない）。押すと取り消せます"
              aria-label="{carLabel(entry.car)} の {heat} 本目の DNS を取り消す"
              onclick={() => cancelDns(session, entry.car, heat)}
              >{heat}本目 DNS{#if selfDns.has(`${entry.car}:${heat}`)}<span class="self">本人</span>{/if}</button
            >
          {/each}
          {#if withdrawn.has(entry.car)}
            <button
              type="button"
              class="badge withdrawn"
              title="今日はもう走らない車です（自動の列入れは飛ばします）。押すと取り消せます"
              aria-label="{carLabel(entry.car)} の「今日はもう走らない」を取り消す"
              disabled={busy}
              onclick={() => cancelWithdrawn(entry.car)}
              >今日は終わり{#if withdrawn.get(entry.car)?.self_reported}<span class="self">本人</span>{/if}</button
            >
          {/if}
          {#if queued.has(entry.car)}
            <span class="badge queued">出走待ち{#if selfQueued.has(entry.car)}<span class="self">本人</span>{/if}</span>
          {:else if dns.get(entry.car)?.has(auto.heat)}
            <!-- DNS の印で分かる -->
          {:else if done}
            <span class="badge passed" title="この本目はもう列に並んだので、自動では入れません">並び済み</span>
          {:else if i < cursor}
            <span class="badge passed" title="「ここから」より上なので、自動では入れません">飛ばした</span>
          {/if}
          {#if runs.get(entry.car)}<span class="badge runs">{runs.get(entry.car)} 本</span>{/if}
        </span>
        <span class="actions">
          <button
            type="button"
            aria-label="{carLabel(entry.car)} を出走待ちの列の最後に入れる"
            disabled={queued.has(entry.car)}
            onclick={() => enqueue(entry.car)}>列へ</button
          >
          <button
            type="button"
            class="dns-button"
            title={undecided.has(entry.car)
              ? '中断で止まった車です。中断中の帯で再出走を決めてから DNS にできます'
              : rerunHeat(entry.car) !== null
                ? `再出走を待っている ${dnsHeat(entry.car)} 本目を DNS（出走しない）にする`
                : '次の本目を DNS（出走しない）にする'}
            aria-label="{carLabel(entry.car)} の {dnsHeat(entry.car)} 本目を DNS にする"
            disabled={undecided.has(entry.car)}
            onclick={() => markDns(session, entry.car, dnsHeat(entry.car), queued.has(entry.car))}
            >DNS</button
          >
        </span>
      </li>
    {/each}
    <li class="cursor" class:off={!auto.enabled} class:dragging={drag !== null} style:order={cursor} bind:this={bar}>
      <span
        class="grip"
        role="slider"
        tabindex="0"
        aria-label="自動の列入れで次に見る位置"
        aria-orientation="vertical"
        aria-valuemin={0}
        aria-valuemax={entries.length}
        aria-valuenow={cursor}
        aria-valuetext={cursorText}
        title="つかんで上下に動かすと、どこから列に入れるかを変えられます"
        onpointerdown={grab}
        onpointermove={follow}
        onpointerup={drop}
        onpointercancel={cancel}
        onlostpointercapture={cancel}
        onkeydown={key}>⠿</span
      >
      <span class="label">
        {#if cursor >= entries.length}
          {auto.heat} 本目はここまで
        {:else if auto.enabled}
          次はここから列に入れる
        {:else}
          ここから列に入れる（自動の列入れは止まっています）
        {/if}
      </span>
    </li>
  </ol>
{/if}

<style>
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .status {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.5rem;
    margin: 0.5rem 0;
    font-size: 0.875rem;
  }
  .status.off {
    color: var(--muted);
  }
  .heat {
    margin-left: auto;
  }
  .heat.primary {
    font-weight: bold;
    background: var(--warn-surface);
  }
  .error {
    margin: 0.25rem 0;
    color: var(--warn);
    font-size: 0.875rem;
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .entry {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.125rem 0.375rem;
    border-bottom: 1px solid var(--line);
    font-variant-numeric: tabular-nums;
  }
  .entry.next {
    border-radius: 0.375rem;
    background: var(--surface);
  }
  /* 「ここから」より下でも、この本目はもう入れたので飛ばす車 */
  .entry.skip {
    color: var(--muted);
  }
  .order {
    min-width: 1.75rem;
    text-align: right;
    font-size: 0.75rem;
    color: var(--muted);
  }
  .car {
    min-width: 2.5rem;
    font-size: 1.25rem;
    font-weight: bold;
  }
  .who {
    flex: 1;
    display: flex;
    align-items: baseline;
    gap: 0.375rem;
    min-width: 0;
    font-size: 0.875rem;
  }
  .class {
    flex: none;
    padding: 0 0.3rem;
    border: 1px solid var(--line);
    border-radius: 0.25rem;
    font-size: 0.75rem;
    color: var(--muted);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .state {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.25rem;
  }
  .badge {
    padding: 0 0.3rem;
    border-radius: 0.25rem;
    font-size: 0.75rem;
    white-space: nowrap;
    color: var(--muted);
    background: var(--surface);
  }
  .badge.queued {
    color: var(--text);
    background: var(--warn-surface);
  }
  .self {
    margin-left: 0.25rem;
    padding: 0 0.2rem;
    border-radius: 0.2rem;
    font-size: 0.6875rem;
    color: var(--text);
    background: var(--accent-surface);
  }
  button.badge.withdrawn {
    min-height: 0;
    border: 1px solid var(--line);
    font: inherit;
    font-size: 0.75rem;
    color: var(--text);
  }
  button.badge.dns {
    min-height: 0;
    border: 1px solid var(--line);
    font: inherit;
    font-size: 0.75rem;
    color: var(--text);
  }
  .actions .dns-button {
    min-width: 2.75rem;
    font-size: 0.75rem;
  }
  .actions {
    display: flex;
    /* 印が多い行でも、ボタンは縮めない（欄の外にはみ出さず、「列へ」が縦に折れないように） */
    flex: none;
    align-items: center;
    gap: 0.25rem;
  }
  .actions button {
    min-width: 3rem;
    padding: 0 0.5rem;
    white-space: nowrap;
  }

  /* 「ここから列に入れる」の棒: 細い横線と、つかむ取っ手、説明 */
  .cursor {
    display: flex;
    align-items: center;
    gap: 0.375rem;
    color: var(--accent);
    font-size: 0.75rem;
    font-weight: bold;
  }
  .cursor::after {
    content: '';
    flex: 1;
    height: 2px;
    border-radius: 1px;
    background: currentColor;
  }
  .cursor.off {
    color: var(--muted);
  }
  .grip {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    /* 線は細いが、指でつかめるよう取っ手は大きく取る */
    width: 2.75rem;
    height: 2.75rem;
    border: 2px solid currentColor;
    border-radius: 0.5rem;
    font-size: 1.25rem;
    background: var(--background);
    /* 取っ手の上では、指で動かしても画面をスクロールしない */
    touch-action: none;
    cursor: grab;
  }
  .grip:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }
  .dragging .grip {
    cursor: grabbing;
    background: var(--accent-surface);
  }
  /* 狭い列では、走行の数と「並び済み」「飛ばした」の印（棒の位置と行の色で分かる）を省いて、名前と、出走待ち・DNS の印と操作のボタンを残す */
  @container (max-width: 26rem) {
    .runs,
    .badge.passed {
      display: none;
    }
    /* 印が 2 つ以上なら縦に重ねて、名前とボタンの場所を残す */
    .state {
      flex-direction: column;
      flex-wrap: nowrap;
      align-items: flex-end;
    }
    /* 印の中の文は、入らなければ折る */
    .badge {
      white-space: normal;
      word-break: keep-all;
    }
    .self {
      display: inline-block;
    }
    .entry {
      gap: 0.25rem;
    }
    .order {
      min-width: 1.25rem;
    }
    .who {
      min-width: 2.75rem;
      overflow: hidden;
    }
  }
</style>
