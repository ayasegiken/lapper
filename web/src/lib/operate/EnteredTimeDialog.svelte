<!--
  タイムを変更（ストップウォッチなどの別の計測の値を、走行のタイムとして採る）。
  - スタートからゴールまでのタイム（ペナルティの前）を入れる。結果は、このタイムにパイロンタッチのペナルティを足したもの。
  - 結果のタイムだけを置き換える。通過の割り当ても、走行の状態も、ほかの車の結果も変えない。
    ゴールの通過がない走行（コースアウト、時間切れ、走行中）でも、入れればタイムになる。
  - 入れたタイムは「取り消す」で外せる（通過記録からの結果に戻る）。
  - 開いたときに見ていた入れたタイムを `timeBefore` に付けて送る。その間にほかの端末が入れた（変えた、取り消した）ら、
    サーバーが断り、理由を画面の上に出す（知らないまま上書きしない）。開いている間に変わったら、画面にそう出し、
    「変更する」と「取り消す」を押せなくする（開き直すと、今の値から始める）。
  - ほかの走行のタイム（入れたタイムを含む）の中央値の 5 倍を超えるか 5 分の 1 未満なら、打ち間違いかもしれないと出し、
    「変更する」を押したときに確かめる（比べる走行がなければ出さない）。
  - 再出走の走行には入れられない（走り直した走行に入れる）。
-->
<script lang="ts">
  import type { Run } from '../bindings/Run'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { formatClock, formatTime, parseDuration } from '../format'
  import { outbox } from '../outbox.svelte'
  import { carName, median, rawTime, recordedTime, unusualTime } from '../run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let dialog: HTMLDialogElement
  // 再出走の走行では出さない
  let input = $state<HTMLInputElement>()
  let target = $state<number | null>(null)
  let text = $state('')
  /** 開いたときの、走行の入れたタイム（送るときに、これを見ていたとサーバーに伝える）。 */
  let seen = $state<number | null>(null)

  let positions = $derived(session.config.course.length)
  // 開いている間に結果が変わっても、最新の走行を見る
  let run = $derived(target === null ? undefined : snapshot.outcome.runs.find((r) => r.id === target))
  let rerun = $derived(run?.result.type === 'Rerun')
  /** 開いている間に、ほかの端末が入れたタイムを変えたか。 */
  let changed = $derived(run !== undefined && run.entered_time !== seen)
  let recorded = $derived(run ? recordedTime(run, positions) : null)
  let duration = $derived(parseDuration(text))
  let problem = $derived.by(() => {
    if (text.trim() === '') return null
    if (duration === null) return '「63.04」か「1:03.04」の形で入れてください'
    if (duration <= 0) return '0 より長いタイムを入れてください'
    return null
  })
  /** ほかの走行の、スタートからゴールまでのタイム（入れたタイムを含む）の中央値（比べる走行がなければ `null`）。 */
  let typical = $derived(
    median(
      snapshot.outcome.runs.flatMap((r) => {
        const time = r.id === target ? null : rawTime(r, positions)
        return time === null ? [] : [time]
      }),
    ),
  )
  let unusual = $derived(
    problem !== null || duration === null || duration <= 0 || typical === null
      ? null
      : unusualTime(duration, typical, 'ほかの走行のゴールまでのタイム'),
  )
  /** ペナルティのために、入れても結果がタイムにならないときの説明。 */
  let overridden = $derived.by(() => {
    if (!run) return null
    if (run.penalty.dnf) return 'DNF のペナルティがあるので、結果は DNF のままです。'
    if (run.penalty.miss_course) return 'ミスコースのペナルティがあるので、結果はミスコースのままです。'
    return null
  })

  /** 走行のタイムを変更する画面を開く。 */
  export function forRun(r: Run) {
    target = r.id
    seen = r.entered_time
    text = r.entered_time === null ? '' : formatTime(r.entered_time)
    dialog.showModal()
    input?.focus()
    input?.select()
  }

  function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!run || rerun || changed || duration === null || duration <= 0) return
    if (unusual && !confirm(`${unusual}。\n\n${formatTime(duration)} 秒にしますか？`)) return
    outbox.send(session.id, [{ event: { type: 'SetTime', run: run.id, time: duration }, timeBefore: seen }])
    dialog.close()
  }

  function cancelEntered() {
    if (!run || changed || seen === null) return
    const back =
      run.status.type === 'Manual'
        ? 'タイムなし（DNF）'
        : recorded === null
          ? '通過記録の結果（ゴールの記録がないので DNF など）'
          : `通過記録のタイム（${formatTime(recorded)}）`
    if (!confirm(`入れたタイム（${formatTime(seen)}）を取り消して、${back}に戻しますか？`)) return
    outbox.send(session.id, [{ event: { type: 'SetTime', run: run.id, time: null }, timeBefore: seen }])
    dialog.close()
  }
</script>

<dialog bind:this={dialog} onclose={() => (target = null)} aria-labelledby="entered-time-title">
  <div class="top">
    <h2 id="entered-time-title">タイムを変更</h2>
    <button type="button" onclick={() => dialog.close()}>閉じる</button>
  </div>

  {#if target !== null && !run}
    <p class="error">走行が見つかりません（無効にされたなど）。</p>
  {/if}

  <form onsubmit={submit}>
    {#if run}
      <p class="what">
        <strong>{carName(run)}</strong>（走行 No.{run.id}、スタート {formatClock(run.start_time)}）のタイムを、
        ストップウォッチなどで計ったタイムにします。
      </p>
      <dl class="now">
        <dt>通過記録のタイム</dt>
        <dd>
          {#if run.status.type === 'Manual'}
            なし（手で入れた走行）
          {:else}
            {recorded === null ? 'なし（ゴールの記録がない）' : formatTime(recorded)}
          {/if}
        </dd>
        {#if seen !== null}
          <dt>入れたタイム</dt>
          <dd>{formatTime(seen)}</dd>
        {/if}
      </dl>
    {/if}

    {#if changed}
      <p class="error" role="alert">
        開いている間に、ほかの端末がこの走行のタイムを{run?.entered_time == null
          ? '取り消しました'
          : ` ${formatTime(run.entered_time)} にしました`}。閉じて、今の値を確かめてから開き直してください。
      </p>
    {/if}

    {#if rerun}
      <p class="error">再出走の走行には入れられません。走り直した走行に入れてください。</p>
    {:else}
      <label class="duration">
        <span>スタートからゴールまでのタイム（ペナルティの前）</span>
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

      <p class="result" class:error={problem} role={problem ? 'alert' : undefined}>
        {#if problem}
          {problem}
        {:else if duration !== null}
          結果は {formatTime(duration)} 秒にパイロンタッチのペナルティを足したものになります。
          {#if overridden}{overridden}{/if}
          {#if unusual}<strong class="error">{unusual}。</strong>{/if}
        {:else}
          &nbsp;
        {/if}
      </p>
    {/if}

    <div class="actions">
      {#if run && seen !== null}
        <button type="button" class="cancel" disabled={changed} onclick={cancelEntered}>入れたタイムを取り消す</button>
      {/if}
      <button type="button" onclick={() => dialog.close()}>やめる</button>
      <button class="primary" disabled={!run || rerun || changed || duration === null || problem !== null}>変更する</button>
    </div>
  </form>
  <p class="muted">
    結果のタイムだけを置き換えます。通過記録、通過の割り当て、ほかの車の結果は変えません。表には「手入力」と出ます。
  </p>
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
    margin: 0 0 0.5rem;
  }
  .now {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 0.25rem 0.75rem;
    margin: 0 0 0.75rem;
    font-size: 0.875rem;
  }
  .now dt {
    color: var(--muted);
  }
  .now dd {
    margin: 0;
    font-variant-numeric: tabular-nums;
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
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-top: 0.75rem;
  }
  .actions button {
    min-height: 2.75rem;
  }
  .actions .cancel {
    margin-right: auto;
  }
  .primary {
    font-weight: bold;
  }
  .muted {
    margin: 0.75rem 0 0;
    font-size: 0.8125rem;
    color: var(--muted);
  }
</style>
