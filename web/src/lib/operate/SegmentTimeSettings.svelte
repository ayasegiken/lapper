<!--
  設定の「最小区間タイム」と「最大区間タイム」（練習会モードの、開いているセッションだけ）。区間ごとに秒で入れて変える。
  どちらも空欄か 0 なら制限なし。最大は、同じ区間の最小より長くする（サーバーも確かめる）。
  変えると、サーバーがこれまでの走行も新しい値で計算し直す。
  入れている間にほかの端末が変えたら（一覧の読み直しで分かる）、その旨を出し、今の値を読み直せるようにする。
-->
<script lang="ts">
  import { untrack } from 'svelte'
  import { setMaxSegment, setMinSegment } from '../api'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import { positionName, readSeconds } from '../format'

  let {
    session,
    kind,
    onChanged,
  }: { session: SessionInfo; kind: 'min' | 'max'; onChanged: () => void } = $props()

  const SECOND = 1_000_000
  let label = $derived(kind === 'min' ? '最小区間タイム' : '最大区間タイム')
  /** 上限（秒。サーバーの MAX_MIN_SEGMENT、MAX_MAX_SEGMENT と同じ）。 */
  let maxSeconds = $derived(kind === 'min' ? 600 : 3600)

  /** 設定の値（区間ごと。足りない分と制限なしは 0）。 */
  function minOf(info: SessionInfo, i: number): number {
    return info.config.min_segment[i] ?? 0
  }
  function maxOf(info: SessionInfo, i: number): number {
    return info.config.max_segment[i] ?? 0
  }
  function valueOf(info: SessionInfo, i: number): number {
    return kind === 'min' ? minOf(info, i) : maxOf(info, i)
  }

  let positions = $derived(session.config.course.length)
  let names = $derived(
    Array.from({ length: positions - 1 }, (_, i) => `${positionName(i, positions)} → ${positionName(i + 1, positions)}`),
  )
  /** サーバーの今の値（区間ごと。足りない分は 0）。 */
  let saved = $derived(names.map((_, i) => valueOf(session, i)))

  function texts(times: number[]): string[] {
    return times.map((t) => (t > 0 ? String(t / SECOND) : ''))
  }

  /** 入れ始めたときのサーバーの値。入れている欄の値と比べて、変えたかを見る。 */
  let base = $state<number[]>([])
  let inputs = $state<string[]>([])
  let values = $derived(inputs.map((t) => readSeconds(t, 0, maxSeconds)))
  let inRange = $derived(values.every((t) => t !== undefined))
  let times = $derived(values.map((t) => t ?? 0))
  /** 最大が、同じ区間の最小より長いか（どちらかが制限なしなら問わない）。 */
  let ordered = $derived(
    times.every((t, i) => {
      const [min, max] = kind === 'min' ? [t, maxOf(session, i)] : [minOf(session, i), t]
      return min === 0 || max === 0 || max > min
    }),
  )
  let valid = $derived(inRange && ordered)
  let edited = $derived(valid ? !same(times, base) : true)
  /** 入れている間に、ほかの端末が値を変えた。 */
  let changedElsewhere = $derived(!same(saved, base))
  let busy = $state(false)
  let error = $state<string | null>(null)
  let done = $state(false)

  function same(a: number[], b: number[]): boolean {
    return a.length === b.length && a.every((t, i) => t === b[i])
  }

  function reload() {
    base = [...saved]
    inputs = texts(saved)
    error = null
  }

  // 初めて出したとき、ほかのセッションに変わったとき、入れていない間にサーバーの値が変わったときは、欄をサーバーの値にする
  // （入れている欄の変化では動かない。入れている途中の文字を書き換えないように）
  let sessionId: number | null = null
  $effect(() => {
    const current = saved
    const id = session.id
    untrack(() => {
      if (id !== sessionId || (!edited && !same(current, base))) {
        sessionId = id
        base = [...current]
        inputs = texts(current)
      }
    })
  })

  async function save() {
    if (!valid || !edited) return
    const overwrite = changedElsewhere ? 'ほかの端末が先に値を変えています。上書きして' : ''
    if (!confirm(`${overwrite}${label}を変えると、このセッションのこれまでの走行も新しい値で計算し直します（結果が変わることがあります）。変えますか？`)) return
    busy = true
    error = null
    done = false
    try {
      const set = kind === 'min' ? setMinSegment : setMaxSegment
      const info = await set(session.id, times.some((t) => t > 0) ? times : [])
      const next = names.map((_, i) => valueOf(info, i))
      base = next
      inputs = texts(next)
      done = true
      onChanged()
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

{#if kind === 'min'}
  <p class="muted">
    区間ごとに、これより短い区間タイムになる通過の割り当てをしません（反応の抜けや誤反応を見分けるのに使います）。
    目安は、その区間のいちばん速い区間タイムの 7 割です。空欄か 0 なら制限なし。
    変えると、このセッションのこれまでの走行も新しい値で計算し直します。
  </p>
{:else}
  <p class="muted">
    区間ごとに、前の地点を通ってからこの時間が経っても次の地点を通らない走行を、時間切れ（推定）にします。
    ゴールで光電管が反応しなかった走行が、後続の車のゴールを受け取り続けるのを止めるためのものです。
    スピンや初めての人の本当に遅い走行や、中間が反応しなかったときよりも、十分長くしてください。
    短すぎると遅い走行が時間切れになり、その車のゴールが後続の車のタイムになってしまいます。
    ふだんは空欄（制限なし）で構いません。変えると、このセッションのこれまでの走行も新しい値で計算し直します。
  </p>
{/if}
<form
  onsubmit={(e) => {
    e.preventDefault()
    void save()
  }}
>
  <div class="segments">
    {#each names as name, i (i)}
      <label>
        <span class="name">{name}</span>
        <input
          type="text"
          inputmode="decimal"
          bind:value={inputs[i]}
          oninput={() => (done = false)}
          class:bad={values[i] === undefined}
          aria-label={`${label} ${name}（秒）`}
        />
        <span>秒</span>
      </label>
    {/each}
  </div>
  <div class="row">
    {#if !inRange}
      <span class="warn">0〜{maxSeconds} 秒で入れてください</span>
    {:else if !ordered}
      <span class="warn">最大区間タイムは、同じ区間の最小区間タイムより長くしてください</span>
    {:else if error}
      <span class="warn" role="alert">変えられませんでした（{error}）</span>
    {:else if done}
      <span class="muted" role="status">変えました</span>
    {:else}
      <span></span>
    {/if}
    <button class="primary" disabled={busy || !valid || !edited}>{label}を変える</button>
  </div>
</form>
{#if changedElsewhere}
  <p class="warn" role="alert">
    ほかの端末が{label}を変えました。
    <button type="button" onclick={reload}>今の値を読み直す</button>
  </p>
{/if}

<style>
  .segments {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1.25rem;
    margin: 0.5rem 0;
  }
  label {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  .name {
    white-space: nowrap;
  }
  input {
    width: 5rem;
    min-height: 2.75rem;
    font: inherit;
  }
  input.bad {
    border-color: var(--warn);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .muted {
    margin: 0;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .warn {
    margin: 0.5rem 0 0;
    font-size: 0.875rem;
    color: var(--warn);
  }
  .row .warn {
    margin: 0;
  }
  .primary {
    font-weight: bold;
  }
  button {
    min-height: 2.75rem;
    font: inherit;
  }
</style>
