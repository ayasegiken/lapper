<!--
  記録を手で入れる（通過記録なしで、車番とタイムとペナルティから走行を 1 本作る）。タイム表（縮小版・全部の列）から開く。
  - 計測できなかった走行（スタートもゴールも取れなかった、車の順番が列と違ったので消して入れ直す、など）に使う。
  - 走行は入れた時刻の位置に並び、本目はその車の走行の順で決まる。出走待ちの列も、ほかの走行も変えない。
  - タイムはスタートからゴールまで（ペナルティの前）。DNF ならタイムは要らない。
  - 入れた後は、ほかの走行と同じに「タイムを変更」、ペナルティ、「削除」で直せる。
  - ほかの走行のタイムの中央値の 5 倍を超えるか 5 分の 1 未満なら、打ち間違いかもしれないと出し、入れるときに確かめる。
-->
<script lang="ts">
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { normalizeNumber, resolveCar } from '../car.svelte'
  import { formatTime, parseDuration } from '../format'
  import { outbox } from '../outbox.svelte'
  import { median, rawTime, unusualTime } from '../run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let dialog: HTMLDialogElement
  let carInput = $state<HTMLInputElement>()
  let carText = $state('')
  let timeText = $state('')
  let pylons = $state(0)
  let missCourse = $state(false)
  let dnf = $state(false)
  let error = $state<string | null>(null)
  let busy = $state(false)

  let positions = $derived(session.config.course.length)
  let duration = $derived(parseDuration(timeText))
  let problem = $derived.by(() => {
    if (timeText.trim() === '') return dnf ? null : 'タイムを入れてください（DNF ならなくてもかまいません）'
    if (duration === null) return '「63.04」か「1:03.04」の形で入れてください'
    if (duration <= 0) return '0 より長いタイムを入れてください'
    return null
  })
  /** ほかの走行の、スタートからゴールまでのタイム（入れたタイムを含む）の中央値（比べる走行がなければ `null`）。 */
  let typical = $derived(
    median(
      snapshot.outcome.runs.flatMap((r) => {
        const time = rawTime(r, positions)
        return time === null ? [] : [time]
      }),
    ),
  )
  let unusual = $derived(
    problem !== null || duration === null || typical === null
      ? null
      : unusualTime(duration, typical, 'ほかの走行のゴールまでのタイム'),
  )
  let ready = $derived(normalizeNumber(carText) !== '' && problem === null && !busy)

  /** 記録を手で入れる画面を開く。 */
  export function open() {
    carText = ''
    timeText = ''
    pylons = 0
    missCourse = false
    dnf = false
    error = null
    dialog.showModal()
    carInput?.focus()
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!ready) return
    const time = timeText.trim() === '' ? null : duration
    if (unusual && time !== null && !confirm(`${unusual}。\n\n${formatTime(time)} 秒で入れますか？`)) return
    error = null
    busy = true
    try {
      const car = await resolveCar(session.id, carText)
      outbox.send(session.id, [
        {
          // 走行の ID と入れた時刻は、サーバーが付ける
          event: { type: 'AddRun', run: 0, car, at: 0, time, penalty: { pylons, miss_course: missCourse, dnf } },
          atNow: true,
          newId: true,
        },
      ])
      dialog.close()
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<dialog bind:this={dialog} aria-labelledby="manual-run-title">
  <div class="top">
    <h2 id="manual-run-title">記録を手で入れる</h2>
    <button type="button" onclick={() => dialog.close()}>閉じる</button>
  </div>

  <form onsubmit={submit}>
    <label class="field">
      <span>車番</span>
      <input bind:this={carInput} type="text" autocomplete="off" placeholder="車番" bind:value={carText} />
    </label>
    <label class="field">
      <span>スタートからゴールまでのタイム（ペナルティの前）</span>
      <span class="time">
        <input type="text" inputmode="decimal" autocomplete="off" placeholder="63.04" bind:value={timeText} />
        <span>秒</span>
      </span>
    </label>

    <div class="penalty" role="group" aria-label="ペナルティ">
      <span class="label">パイロン</span>
      <button type="button" aria-label="パイロンタッチを 1 回減らす" disabled={pylons === 0} onclick={() => pylons--}
        >−</button
      >
      <span class="count" aria-label="パイロンタッチの回数">{pylons}</span>
      <button type="button" aria-label="パイロンタッチを 1 回増やす" onclick={() => pylons++}>＋</button>
      <button type="button" title="ミスコース" aria-pressed={missCourse} onclick={() => (missCourse = !missCourse)}
        >MC</button
      >
      <button type="button" title="未完走（失格など）" aria-pressed={dnf} onclick={() => (dnf = !dnf)}>DNF</button>
    </div>

    <p class="result" class:error={problem && timeText.trim() !== ''} role={problem ? 'status' : undefined}>
      {#if problem && timeText.trim() !== ''}
        {problem}
      {:else if dnf}
        結果は DNF になります。
      {:else if missCourse}
        結果はミスコースになります。
      {:else if duration !== null && problem === null}
        結果は {formatTime(duration + pylons * session.config.pylon_penalty)} 秒になります。
        {#if unusual}<strong class="error">{unusual}。</strong>{/if}
      {:else}
        &nbsp;
      {/if}
    </p>
    {#if error}<p class="error" role="alert">{error}</p>{/if}

    <div class="actions">
      <button type="button" onclick={() => dialog.close()}>やめる</button>
      <button class="primary" disabled={!ready}>入れる</button>
    </div>
  </form>
  <p class="muted">
    通過記録なしの走行を 1 本足します。今の時刻の位置に並び、何本目かはその車の走行の順で決まります。出走待ちの列と、ほかの走行は変えません。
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
  .field {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin-bottom: 0.75rem;
  }
  .field > span:first-child {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .field input {
    min-height: 2.75rem;
    font-size: 1.25rem;
    font-variant-numeric: tabular-nums;
  }
  .time {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  .time input {
    flex: 1;
    min-width: 0;
  }
  .penalty {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.5rem;
  }
  .penalty .label {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .penalty button {
    min-width: 2.75rem;
    min-height: 2.75rem;
  }
  .penalty button[aria-pressed='true'] {
    font-weight: bold;
    color: var(--background);
    background: var(--text);
  }
  .count {
    min-width: 1.5rem;
    text-align: center;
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
  .primary {
    font-weight: bold;
  }
  .muted {
    margin: 0.75rem 0 0;
    font-size: 0.8125rem;
    color: var(--muted);
  }
</style>
