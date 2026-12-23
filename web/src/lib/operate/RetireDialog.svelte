<!--
  ゴール済みの走行をリタイアにする（ゴールの反応が抜けた、途中でリタイアしたのに報告がなかった）。
  その走行は後ろの車のゴールを受け取っているので、リタイアを報告すると、受け取っていた反応が本来の車に戻る。
  - 中間計時があれば、最後に通過したところを選ぶ（そこより後の反応を、ほかの車に戻す）。はじめはゴールのすぐ前。
    ゴールの抜けの知らせがその走行を挙げていれば、知らせが見込んだところ。
  - ペナルティの DNF は、結果を DNF にするだけで、反応は戻さない（ゴールした車を失格にするときなどに使う）。
-->
<script lang="ts">
  import type { Run } from '../bindings/Run'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { formatClock, formatTime, positionName } from '../format'
  import { outbox } from '../outbox.svelte'
  import { canRetire, carName, lastPassedChoices, resultText } from '../run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let dialog: HTMLDialogElement
  let target = $state<number | null>(null)
  let position = $state(0)

  let positions = $derived(session.config.course.length)
  // 開いている間に結果が変わっても、最新の走行を見る
  let run = $derived(target === null ? undefined : snapshot.outcome.runs.find((r) => r.id === target))
  let choices = $derived(run ? lastPassedChoices(run) : [])
  let ready = $derived(run !== undefined && canRetire(run) && choices.includes(position))

  /** 走行をリタイアにする画面を開く。 */
  export function forRun(r: Run) {
    const missed = snapshot.missed_finish
    const all = lastPassedChoices(r)
    const expected = missed?.run === r.id && all.includes(missed.last_position) ? missed.last_position : undefined
    target = r.id
    position = expected ?? all.at(-1) ?? 0
    dialog.showModal()
  }

  /** そのポジションまでのタイム（どこまでがこの車の反応かを見分ける手がかり）。 */
  function split(r: Run, q: number): string {
    const slot = r.passes[q]
    return q > 0 && slot?.type === 'Passed' ? `（スタートから ${formatTime(slot.time - r.start_time)}）` : ''
  }

  function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!run || !ready) return
    outbox.send(session.id, [
      { event: { type: 'ReportOff', run: run.id, last_position: position, at: 0 }, atNow: true },
    ])
    dialog.close()
  }
</script>

<dialog bind:this={dialog} onclose={() => (target = null)} aria-labelledby="retire-title">
  <div class="top">
    <h2 id="retire-title">リタイアにする</h2>
    <button type="button" onclick={() => dialog.close()}>閉じる</button>
  </div>

  {#if target !== null && !run}
    <p class="error">走行が見つかりません（無効にされた、削除されたなど）。</p>
  {:else if run && !canRetire(run)}
    <p class="error">この走行は、もうゴール済みではありません（ほかの端末でリタイアにしたなど）。</p>
  {/if}

  <form onsubmit={submit}>
    {#if run}
      <p>
        <strong>{carName(run)}</strong>（走行 No.{run.id}、スタート {formatClock(run.start_time)}、結果 {resultText(run)}）は、ゴールの反応が抜けたか、途中でリタイアしたことにします。
      </p>
      {#if choices.length > 1}
        <fieldset>
          <legend>最後に通過したところ</legend>
          {#each choices as q (q)}
            <label>
              <input type="radio" name="retire-position" value={q} bind:group={position} />
              <span>{positionName(q, positions)}{split(run, q)}</span>
            </label>
          {/each}
        </fieldset>
      {/if}
    {/if}
    <div class="actions">
      <button type="button" onclick={() => dialog.close()}>やめる</button>
      <button class="primary" disabled={!ready}>リタイア（DNF）にする</button>
    </div>
  </form>
  <p class="muted">
    結果は DNF になり、この走行が受け取っていた反応をほかの車に戻して、後ろの車のタイムを計算し直します。ゴールしていて、手で計ったタイムがあれば、後から「タイムを変更」で入れられます。
  </p>
  <p class="muted">ゴールした車を失格などで DNF にするだけなら、ペナルティの「DNF」を使ってください（ほかの車のタイムは変わりません）。</p>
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
  form p {
    margin: 0 0 0.75rem;
  }
  fieldset {
    margin: 0;
    padding: 0.25rem 0.75rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
  }
  label {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
  }
  .error {
    margin: 0.5rem 0;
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
