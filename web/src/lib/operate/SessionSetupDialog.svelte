<!--
  新しいセッションを作る（設定の「新しいセッションを作る」）。初期値は、表示しているセッションの設定。
  コースは計測ボックスの標準の入力端子の割り当てで、サーバーが作る（中間の数と、スタートとゴールが同じ光電管か）。
  作っただけでは計測しない（計測は、設定か運営の画面の上の帯で始める）。
  練習会モードなら、参加者の自己登録とフルオートを選べる（作った後も「練習会の設定」で変えられる）。
-->
<script lang="ts">
  import { setUpSession } from '../api'
  import type { Mode } from '../bindings/Mode'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import { positionName, readSeconds } from '../format'

  let {
    open = $bindable(),
    base,
    onCreated,
  }: {
    open: boolean
    /** 初期値にするセッション（なければ既定の設定）。 */
    base: SessionInfo | null
    onCreated: (session: SessionInfo) => void
  } = $props()

  const SECOND = 1_000_000
  /** 中間計測地点の数の上限（サーバーの MAX_INTERMEDIATES と同じ）。 */
  const MAX_INTERMEDIATES = 2

  let dialog: HTMLDialogElement
  let name = $state('')
  let mode = $state<Mode>('Auto')
  let intermediates = $state(MAX_INTERMEDIATES)
  let sameGate = $state(false)
  let pylon = $state('5')
  /** 二重反応の無視時間（秒。すべてのゲートで同じ）。 */
  let lockout = $state('0.5')
  /** 区間ごとの最小タイム（秒）。中間の数を変えても消えないよう、いちばん多い区間の数だけ持つ。 */
  let minSegment = $state<string[]>([])
  /** 区間ごとの最大タイム（秒）。持ち方は `minSegment` と同じ。 */
  let maxSegment = $state<string[]>([])
  let maxOnCourse = $state('')
  let maxRunTime = $state('')
  /** 参加者の自己登録を受け付ける（練習会モードだけ）。 */
  let selfRegister = $state(false)
  /** フルオート（練習会モードだけ）。 */
  let fullAuto = $state(false)
  let selfReport = $state(false)
  let busy = $state(false)
  let error = $state<string | null>(null)
  /** 「作る」を押したか（名前が空なことは、押すまで出さない。開いてすぐに問題が並ばないように）。 */
  let tried = $state(false)
  let nameInput: HTMLInputElement

  let positions = $derived(intermediates + 2)
  let segmentNames = $derived(
    Array.from(
      { length: positions - 1 },
      (_, i) => `${positionName(i, positions)} → ${positionName(i + 1, positions)}`,
    ),
  )

  $effect(() => {
    if (open && !dialog.open) {
      reset()
      dialog.showModal()
    }
    if (!open && dialog.open) dialog.close()
  })

  /** 初期値を、表示しているセッションの設定にする。 */
  function reset() {
    const config = base?.config
    const course = config?.course
    name = ''
    mode = config?.mode ?? 'Auto'
    sameGate = course ? course[0] === course[course.length - 1] : false
    intermediates = course ? Math.min(Math.max(course.length - 2, 0), MAX_INTERMEDIATES) : MAX_INTERMEDIATES
    pylon = seconds(config?.pylon_penalty ?? 5 * SECOND)
    lockout = seconds(config?.default_gate.lockout ?? SECOND / 2)
    minSegment = Array.from({ length: MAX_INTERMEDIATES + 1 }, (_, i) => {
      const time = config?.min_segment[i] ?? 0
      return time > 0 ? seconds(time) : ''
    })
    maxSegment = Array.from({ length: MAX_INTERMEDIATES + 1 }, (_, i) => {
      const time = config?.max_segment[i] ?? null
      return time != null ? seconds(time) : ''
    })
    maxOnCourse = config?.max_on_course != null ? String(config.max_on_course) : ''
    maxRunTime = config?.max_run_time != null ? seconds(config.max_run_time) : ''
    selfRegister = false
    fullAuto = false
    selfReport = false
    error = null
    tried = false
  }

  function seconds(micros: number): string {
    return String(micros / SECOND)
  }

  let pylonValue = $derived(readSeconds(pylon, 0, 60))
  let lockoutValue = $derived(readSeconds(lockout, 0.1, 10))
  let minSegmentValues = $derived(minSegment.slice(0, positions - 1).map((t) => readSeconds(t, 0, 600)))
  let maxSegmentValues = $derived(maxSegment.slice(0, positions - 1).map((t) => readSeconds(t, 0, 3600)))
  /** 最大が、同じ区間の最小より長いか（どちらかが空欄か 0 なら問わない）。 */
  let segmentsOrdered = $derived(
    maxSegmentValues.every((max, i) => {
      const min = minSegmentValues[i]
      return !max || !min || max > min
    }),
  )
  let maxOnCourseValue = $derived.by(() => {
    if (maxOnCourse.trim() === '') return null
    const n = Number(maxOnCourse.normalize('NFKC').trim())
    return Number.isInteger(n) && n >= 1 && n <= 50 ? n : undefined
  })
  let maxRunTimeValue = $derived(readSeconds(maxRunTime, 1, 3600))

  const NO_NAME = '名前を入れてください'
  let problems = $derived.by(() => {
    const list: string[] = []
    if (name.trim() === '') list.push(NO_NAME)
    if (pylonValue == null) list.push('パイロンタッチの秒数は 0〜60 秒で入れてください')
    if (lockoutValue == null) list.push('二重反応の無視時間は 0.1〜10 秒で入れてください')
    if (mode === 'Auto') {
      if (minSegmentValues.some((t) => t === undefined)) list.push('最小区間タイムは 0〜600 秒で入れてください')
      if (maxSegmentValues.some((t) => t === undefined)) list.push('最大区間タイムは 0〜3600 秒で入れてください')
      else if (!segmentsOrdered) list.push('最大区間タイムは、同じ区間の最小区間タイムより長くしてください')
      if (maxOnCourseValue === undefined) list.push('同時にコース上にいられる台数は 1〜50 台で入れてください')
      if (maxRunTimeValue === undefined) list.push('最大走行時間は 1〜3600 秒で入れてください')
    }
    return list
  })
  /** 出す問題（名前が空なことは、「作る」を押した後だけ）。 */
  let shownProblems = $derived(problems.filter((p) => p !== NO_NAME || tried))

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    tried = true
    if (problems.length > 0) {
      if (name.trim() === '') nameInput.focus()
      return
    }
    const auto = mode === 'Auto'
    const times = auto ? minSegmentValues.map((t) => t ?? 0) : []
    const maxTimes = auto ? maxSegmentValues.map((t) => t ?? 0) : []
    busy = true
    error = null
    try {
      const created = await setUpSession({
        name: name.trim(),
        mode,
        intermediates,
        same_gate: sameGate,
        pylon_penalty: pylonValue!,
        lockout: lockoutValue!,
        min_segment: times.some((t) => t > 0) ? times : [],
        max_segment: maxTimes.some((t) => t > 0) ? maxTimes : [],
        max_on_course: auto ? (maxOnCourseValue ?? null) : null,
        max_run_time: auto ? (maxRunTimeValue ?? null) : null,
        practice: auto
          ? { self_register: selfRegister, numbering: 'Auto', first_number: null, classes: [], full_auto: fullAuto, self_report: selfReport }
          : undefined,
      })
      open = false
      onCreated(created)
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<dialog bind:this={dialog} onclose={() => (open = false)} aria-labelledby="setup-title">
  <form onsubmit={submit}>
    <div class="top">
      <h2 id="setup-title">新しいセッション</h2>
      <button type="button" onclick={() => (open = false)}>やめる</button>
    </div>
    <p class="muted">
      {base ? `「${base.id}. ${base.name}」の設定を初期値にしています。` : ''}作っただけでは開きません。作った後に「このセッションを開く」を押してください。
    </p>

    <section>
      <label class="field">
        <span>名前</span>
        <input bind:this={nameInput} bind:value={name} maxlength="100" placeholder="例: 午前の部" />
      </label>

      <fieldset class="field">
        <legend>モード</legend>
        <label class="choice">
          <input type="radio" bind:group={mode} value="Auto" />
          練習会モード（反応の抜けや誤反応、リタイアを自動で推定する）
        </label>
        <label class="choice">
          <input type="radio" bind:group={mode} value="Strict" />
          大会モード（推定せず、通過を届いた順にそのまま記録する）
        </label>
      </fieldset>
    </section>

    <section>
      <h3>コース</h3>
      <div class="row">
        <label class="field inline">
          <span>中間計測地点</span>
          <select bind:value={intermediates}>
            {#each Array.from({ length: MAX_INTERMEDIATES + 1 }, (_, i) => i) as n (n)}
              <option value={n}>{n} か所</option>
            {/each}
          </select>
        </label>
        <label class="choice">
          <input type="checkbox" bind:checked={sameGate} />
          スタートとゴールが同じ光電管
        </label>
      </div>
      <p class="muted">
        計測ボックスの入力は、0 がスタート{sameGate ? 'とゴール' : ''}{intermediates > 0
          ? `、1${intermediates > 1 ? '・2' : ''} が中間`
          : ''}{sameGate ? '' : '、3 がゴール'}です。
      </p>
      <label class="field inline">
        <span>パイロンタッチ 1 回</span>
        <input type="text" inputmode="decimal" bind:value={pylon} class="short" />
        <span>秒</span>
      </label>
      <label class="field inline">
        <span>二重反応の無視時間</span>
        <input type="text" inputmode="decimal" bind:value={lockout} class="short" />
        <span>秒</span>
      </label>
      <p class="muted">
        光電管が反応してから、この時間内の同じ光電管の反応を無視します（すべての光電管で同じ。0.1〜10 秒）。
        ふだんは 0.5 秒で構いません。スタートで 1 台に 2 回反応するときは長くします。作った後に設定で変えられます。
      </p>
    </section>

    <section class:off={mode === 'Strict'}>
      <h3>練習会モードの推定</h3>
      {#if mode === 'Strict'}
        <p class="muted">大会モードでは使いません。</p>
      {:else}
        <p class="muted">
          空欄なら制限なし。最小区間タイムの目安は、その区間のいちばん速い区間タイムの 7 割です。
          最大区間タイムは、ゴールが反応しなかったときの備えで、ふだんは空欄で構いません（入れるなら、本当に遅い走行より十分長く）。
          どちらも作った後に設定で変えられます。
        </p>
        <div class="segments">
          {#each segmentNames as label, i (i)}
            <label class="field inline">
              <span>最小区間タイム {label}</span>
              <input
                type="text"
                inputmode="decimal"
                bind:value={minSegment[i]}
                class="short"
              />
              <span>秒</span>
            </label>
          {/each}
        </div>
        <div class="segments">
          {#each segmentNames as label, i (i)}
            <label class="field inline">
              <span>最大区間タイム {label}</span>
              <input
                type="text"
                inputmode="decimal"
                bind:value={maxSegment[i]}
                class="short"
              />
              <span>秒</span>
            </label>
          {/each}
        </div>
        <label class="field inline">
          <span>同時にコース上にいられる台数</span>
          <input type="text" inputmode="numeric" bind:value={maxOnCourse} class="short" />
          <span>台</span>
        </label>
        <label class="field inline">
          <span>最大走行時間</span>
          <input type="text" inputmode="decimal" bind:value={maxRunTime} class="short" />
          <span>秒</span>
        </label>
      {/if}
    </section>

    {#if mode === 'Auto'}
      <section>
        <h3>練習会のエントリー</h3>
        <p class="muted">運営はいつでもエントリーリストを編集できます。次の 3 つは、それぞれ入れるかを選べます。</p>
        <label class="choice">
          <input type="checkbox" bind:checked={selfRegister} />
          参加者の自己登録を受け付ける（参加者が自分のスマートフォンから登録する）
        </label>
        <label class="choice">
          <input type="checkbox" bind:checked={fullAuto} />
          フルオート（出走待ちの列が空のままスタートした車を、仮の車番 a1, a2, … で記録する）
        </label>
        <label class="choice">
          <input type="checkbox" bind:checked={selfReport} />
          本人の申告を受け付ける（参加者が自分のスマートフォンから、列に並んだ・見送る・今日はもう走らないを知らせる）
        </label>
        <p class="muted">車番の振り方や選べるクラスは、作った後に設定の「練習会の設定」で決めます。途中でも変えられます。</p>
      </section>
    {/if}

    {#if shownProblems.length > 0}
      <ul class="problems" role={tried ? 'alert' : undefined}>
        {#each shownProblems as problem (problem)}<li>{problem}</li>{/each}
      </ul>
    {/if}
    {#if error}
      <p class="error" role="alert">作れませんでした（{error}）</p>
    {/if}
    <div class="buttons">
      <button class="primary" disabled={busy}>作る</button>
    </div>
  </form>
</dialog>

<style>
  dialog {
    width: min(36rem, calc(100vw - 2rem));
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
  }
  h2 {
    margin: 0;
    font-size: 1.25rem;
  }
  h3 {
    margin: 0 0 0.5rem;
    font-size: 1rem;
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    margin-top: 0.75rem;
    padding: 0.75rem 1rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--surface);
  }
  section.off h3 {
    color: var(--muted);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }
  .field.inline {
    flex-direction: row;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: none;
  }
  legend {
    margin-bottom: 0.25rem;
    padding: 0;
  }
  .choice {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
  }
  .choice input {
    width: 1.25rem;
    height: 1.25rem;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 1.5rem;
  }
  .segments {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }
  input,
  select,
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .short {
    width: 6rem;
  }
  .muted {
    margin: 0.5rem 0 0;
    font-size: 0.875rem;
    color: var(--muted);
  }
  section .muted {
    margin: 0;
  }
  .problems,
  .error {
    margin: 0.75rem 0 0;
    font-size: 0.875rem;
    color: var(--warn);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    margin-top: 0.75rem;
  }
  .primary {
    min-width: 8rem;
    font-weight: bold;
  }
</style>
