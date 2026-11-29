<!--
  手計測（光電管が反応しなかったときに、ストップウォッチのタイムから通過を足す）。
  - 走行から開く: スタートからのタイムで、中間かゴールの手動の通過を足す（その時刻の通過として、割り当てを計算し直す）。
    そのポジションにすでに通過があれば、誤反応だったときだけ無効にできる（ずれて次の車の通過を受け取ったときは、
    無効にしない。手計測を入れると、その通過は次の車に戻る）。
  - 通過記録から開く: スタートからその通過までのタイムで、スタートの手動の通過を足す（スタートが反応しなかった）。
    足したスタートには、その時刻に出走待ちの列の先頭にいた車が割り当たる。
  - 入れたタイムが、ほかの走行のそのポジションまでのタイムの中央値の 5 倍を超えるか 5 分の 1 未満なら、打ち間違いかもしれないと
    出し、「足す」を押したときに確かめる（断りはしない。比べる走行がなければ出さない）。
-->
<script lang="ts">
  import type { Event } from '../bindings/Event'
  import type { PassageReport } from '../bindings/PassageReport'
  import type { Run } from '../bindings/Run'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { courseClock } from '../clock.svelte'
  import { formatClock, formatTime, parseDuration, positionName } from '../format'
  import { outbox, type Operation } from '../outbox.svelte'
  import { carName } from '../run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  type Target = { type: 'run'; run: number } | { type: 'start'; passage: number }

  let dialog: HTMLDialogElement
  let input: HTMLInputElement
  let target = $state<Target | null>(null)
  let position = $state(0)
  let text = $state('')
  let voidCurrent = $state(false)

  let course = $derived(session.config.course)
  let positions = $derived(course.length)
  // 開いている間に結果が変わっても、最新の走行・通過を見る
  let run = $derived.by(() => {
    const t = target
    return t?.type === 'run' ? snapshot.outcome.runs.find((r) => r.id === t.run) : undefined
  })
  let passage = $derived.by(() => {
    const t = target
    return t?.type === 'start' ? snapshot.outcome.passages.find((p) => p.id === t.passage) : undefined
  })
  let duration = $derived(parseDuration(text))
  let current = $derived(run?.passes[position])
  /** 足す通過の時刻（コースの時計）。 */
  let time = $derived.by(() => {
    if (duration === null || duration <= 0) return null
    if (run) return run.start_time + duration
    if (passage) return passage.time - duration
    return null
  })
  let problem = $derived.by(() => {
    if (text.trim() === '') return null
    if (duration === null) return '「63.04」か「1:03.04」の形で入れてください'
    if (duration <= 0) return '0 より長いタイムを入れてください'
    if (time !== null && time < 0) return 'コースの時計の 0 より前になります（タイムが長すぎます）'
    // すでに起きた通過なので、まだ来ていない時刻にはならない（サーバーも断る。見積もりのずれの分だけ余裕を見る）
    const now = courseClock.now
    if (time !== null && now !== null && time > now + 1_000_000) {
      return `まだ来ていない時刻（${formatClock(time)}。今は ${formatClock(now)}）になります。タイムを確かめてください`
    }
    return null
  })

  /** 打ち間違いかもしれないとみなす、ほかの走行のタイム（中央値）との比。 */
  const UNUSUAL = 5
  /** 足すポジション（通過記録から開いたときは、その通過のポジション。分からなければ `null`）。 */
  let measured = $derived.by(() => {
    if (run) return position
    if (!passage) return null
    // スタートとゴールが同じ光電管なら、その通過はゴール
    const p = course.indexOf(passage.gate, 1)
    return p === -1 ? null : p
  })
  /** ほかの走行の、スタートからそのポジションまでのタイムの中央値（比べる走行がなければ `null`）。 */
  let typical = $derived.by(() => {
    const p = measured
    if (p === null) return null
    const times = snapshot.outcome.runs
      .filter((r) => r.id !== run?.id)
      .flatMap((r) => {
        const slot = r.passes[p]
        return slot?.type === 'Passed' ? [slot.time - r.start_time] : []
      })
    return median(times)
  })
  /** 入れたタイムが、ほかの走行と比べて長すぎる・短すぎるときの知らせ。 */
  let unusual = $derived.by(() => {
    if (problem !== null || duration === null || duration <= 0 || typical === null || measured === null) return null
    const what = `ほかの走行の${positionName(measured, positions)}までのタイム（中央値 ${formatTime(typical)}）`
    if (duration > typical * UNUSUAL) return `${what}の ${UNUSUAL} 倍を超えています。打ち間違いがないか確かめてください`
    if (duration < typical / UNUSUAL) return `${what}の ${UNUSUAL} 分の 1 より短いです。打ち間違いがないか確かめてください`
    return null
  })

  function median(values: number[]): number | null {
    if (values.length === 0) return null
    const sorted = [...values].sort((a, b) => a - b)
    const mid = Math.floor(sorted.length / 2)
    return sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2
  }

  function gateName(gate: number): string {
    return session.gate_names[gate] ?? `ゲート ${gate}`
  }

  /** 走行から開く（スタートからのタイムで、中間かゴールを足す）。 */
  export function forRun(r: Run) {
    target = { type: 'run', run: r.id }
    position = positions - 1
    open()
  }

  /** 通過記録から開く（その通過までのタイムで、スタートを足す）。 */
  export function forStart(p: PassageReport) {
    target = { type: 'start', passage: p.id }
    open()
  }

  function open() {
    text = ''
    voidCurrent = false
    dialog.showModal()
    input.focus()
  }

  function choose(p: number) {
    position = p
    voidCurrent = false
  }

  function submit(event: SubmitEvent) {
    event.preventDefault()
    if (time === null || problem !== null) return
    if (unusual && !confirm(`${unusual}。\n\n${formatTime(duration!)} 秒で足しますか？`)) return
    const gate = run ? course[position] : course[0]
    const operations: Operation[] = []
    if (run && voidCurrent && current?.type === 'Passed') {
      operations.push({ event: { type: 'SetVoid', passage: current.passage, void: true } })
    }
    const pass: Event = { type: 'Passage', id: 0, gate, time, source: 'Manual' }
    operations.push({ event: pass, newId: true })
    outbox.send(session.id, operations)
    dialog.close()
  }
</script>

<dialog bind:this={dialog} onclose={() => (target = null)} aria-labelledby="hand-time-title">
  <div class="top">
    <h2 id="hand-time-title">手計測</h2>
    <button type="button" onclick={() => dialog.close()}>閉じる</button>
  </div>

  {#if target?.type === 'run' && !run}
    <p class="error">走行が見つかりません（無効にされたなど）。</p>
  {:else if target?.type === 'start' && !passage}
    <p class="error">通過記録が見つかりません。</p>
  {/if}

  <form onsubmit={submit}>
    {#if run}
      <p class="what">
        <strong>{carName(run)}</strong>（走行 No.{run.id}、スタート {formatClock(run.start_time)}）の通過を、
        スタートからのタイムで足します。
      </p>
      <div class="positions" role="radiogroup" aria-label="足すポジション">
        {#each course as gate, p (p)}
          {#if p > 0}
            {@const slot = run.passes[p]}
            <label>
              <input type="radio" name="position" checked={position === p} onchange={() => choose(p)} />
              <span class="name">{positionName(p, positions)}（{gateName(gate)}）</span>
              <span class="now">
                {#if slot?.type === 'Passed'}
                  いま {formatTime(slot.time - run.start_time)}（No.{slot.passage}）
                {:else}
                  通過なし
                {/if}
              </span>
            </label>
          {/if}
        {/each}
      </div>
    {:else if passage}
      <p class="what">
        {gateName(passage.gate)} の通過（No.{passage.id}、{formatClock(passage.time)}）までのタイムから、
        <strong>スタート</strong>を足します（スタートの光電管が反応しなかったとき）。
      </p>
    {/if}

    <label class="duration">
      <span>{run ? 'スタートからのタイム' : 'スタートからこの通過までのタイム'}</span>
      <input
        bind:this={input}
        type="text"
        inputmode="decimal"
        autocomplete="off"
        placeholder="63.04"
        bind:value={text}
        required
      />
      <span class="unit">秒</span>
    </label>

    {#if run && current?.type === 'Passed'}
      <label class="void">
        <input type="checkbox" bind:checked={voidCurrent} />
        <span>
          いまの{positionName(position, positions)}の通過（No.{current.passage}）を無効にする
          <small>
            人が横切ったなどの誤反応だったときだけ。ずれて次の車の通過を受け取ったときは、無効にしません（手計測を入れると、
            その通過は次の車に戻ります）。
          </small>
        </span>
      </label>
    {/if}

    <p class="result" class:error={problem} role={problem ? 'alert' : undefined}>
      {#if problem}
        {problem}
      {:else if time !== null}
        {run ? positionName(position, positions) : 'スタート'}の通過を {formatClock(time)}（コースの時計）に足します。
        {#if unusual}<strong class="error">{unusual}。</strong>{/if}
      {:else}
        &nbsp;
      {/if}
    </p>
    {#if passage}
      <p class="muted">
        足したスタートには、その時刻に出走待ちの列の先頭にいた車が割り当たります。違う車になったら、通過記録の「修正」で車番を直してください。
      </p>
    {/if}

    <div class="actions">
      <button type="button" onclick={() => dialog.close()}>やめる</button>
      <button class="primary" disabled={time === null || problem !== null}>足す</button>
    </div>
  </form>
  <p class="muted">手動の通過として記録します（通過記録に「手動」と出ます）。間違えたら、その通過を「無効にする」で消せます。</p>
</dialog>

<style>
  dialog {
    width: min(32rem, calc(100vw - 2rem));
    max-height: calc(100dvh - 2rem);
    padding: 1rem 1.25rem;
    border: 1px solid var(--line);
    border-radius: 0.75rem;
    color: var(--text);
    background: var(--background);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.4);
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 0.5rem;
  }
  h2 {
    margin: 0;
    font-size: 1.25rem;
  }
  .what {
    margin: 0 0 0.75rem;
  }
  .positions {
    display: grid;
    gap: 0.25rem;
    margin-bottom: 0.75rem;
  }
  .positions label {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.5rem;
    min-height: 2.75rem;
    padding: 0 0.5rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
  }
  .positions label:has(input:checked) {
    border-color: var(--text);
    background: var(--surface);
  }
  .positions .name {
    font-weight: bold;
  }
  .positions .now {
    margin-left: auto;
    font-size: 0.875rem;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  .duration {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }
  .duration span:first-child {
    flex-basis: 100%;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .duration input {
    flex: 1;
    min-width: 0;
    min-height: 2.75rem;
    font-size: 1.25rem;
    font-variant-numeric: tabular-nums;
  }
  .void {
    display: flex;
    align-items: flex-start;
    gap: 0.5rem;
    margin-top: 0.75rem;
  }
  .void input {
    margin-top: 0.25rem;
  }
  .void small {
    display: block;
    font-size: 0.8125rem;
    color: var(--muted);
  }
  .result {
    margin: 0.75rem 0 0.25rem;
    font-size: 0.875rem;
    font-variant-numeric: tabular-nums;
  }
  .error {
    color: var(--warn);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-top: 0.75rem;
  }
  .actions button {
    min-height: 2.75rem;
    min-width: 6rem;
  }
  .primary {
    font-weight: bold;
  }
  .muted {
    margin: 0.5rem 0 0;
    font-size: 0.875rem;
    color: var(--muted);
  }
</style>
