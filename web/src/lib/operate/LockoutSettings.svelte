<!--
  設定の「二重反応の無視時間」（開いているセッション。どちらのモードでも）。すべてのゲートで同じ値を、秒で入れて変える。
  変えると、サーバーがこれまでの通過も新しい値で計算し直す。大会モードでは、無視される通過が増減すると
  順番どおりの割り当てがずれうるので、確かめるときにそう伝える。
  入れている間にほかの端末が変えたら（一覧の読み直しで分かる）、その旨を出し、今の値を読み直せるようにする。
-->
<script lang="ts">
  import { untrack } from 'svelte'
  import { setLockout } from '../api'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import { readSeconds } from '../format'

  let { session, onChanged }: { session: SessionInfo; onChanged: () => void } = $props()

  const SECOND = 1_000_000
  /** 範囲（秒。サーバーの LOCKOUT と同じ）。 */
  const MIN = 0.1
  const MAX = 10

  /** サーバーの今の値。 */
  let saved = $derived(session.config.default_gate.lockout)
  /** 入れ始めたときのサーバーの値。入れている欄の値と比べて、変えたかを見る。 */
  let base = $state(0)
  let input = $state('')
  let value = $derived(readSeconds(input, MIN, MAX))
  let valid = $derived(value != null)
  let edited = $derived(value !== base)
  /** 入れている間に、ほかの端末が値を変えた。 */
  let changedElsewhere = $derived(saved !== base)
  let strict = $derived(session.config.mode === 'Strict')
  let busy = $state(false)
  let error = $state<string | null>(null)
  let done = $state(false)

  function reload() {
    base = saved
    input = String(saved / SECOND)
    error = null
  }

  // 初めて出したとき、ほかのセッションに変わったとき、入れていない間にサーバーの値が変わったときは、欄をサーバーの値にする
  // （入れている欄の変化では動かない。入れている途中の文字を書き換えないように）
  let sessionId: number | null = null
  $effect(() => {
    const current = saved
    const id = session.id
    untrack(() => {
      if (id !== sessionId || (!edited && current !== base)) {
        sessionId = id
        base = current
        input = String(current / SECOND)
      }
    })
  })

  async function save() {
    if (value == null || !edited) return
    const overwrite = changedElsewhere ? 'ほかの端末が先に値を変えています。上書きして' : ''
    const effect = strict
      ? '大会モードでは、無視される通過が増えたり減ったりすると、順番どおりの割り当てがずれ、これまでの走行のタイムが変わることがあります。変えた後は結果を確かめてください。'
      : '結果が変わることがあります。'
    if (!confirm(`${overwrite}二重反応の無視時間を変えると、このセッションのこれまでの通過も新しい値で計算し直します。${effect}変えますか？`))
      return
    busy = true
    error = null
    done = false
    try {
      const info = await setLockout(session.id, value)
      base = info.config.default_gate.lockout
      input = String(base / SECOND)
      done = true
      onChanged()
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<p class="muted">
  光電管が反応してから、この時間内の同じ光電管の反応を無視します（車体の光った面や隙間で、1 台に 2 回反応するのを防ぐ）。
  すべての光電管で同じ値です。ふだんは 0.5 秒で構いません。スタートで 1 台に 2 回反応するときは長くします（長さ 4m の車が時速 10km で通ると約 1.4 秒）。
  長くしすぎると、続けて通った別の車の反応も無視します（スタートとゴールが同じ光電管なら、ゴールした直後のスタートも）。
  手で通過を入れるボタンも、この時間内に続けて押すと 1 回の押し間違いとして取り消します。
  変えると、このセッションのこれまでの通過も新しい値で計算し直します{strict ? '（大会モードでは、これまでの走行の割り当てがずれることがあります）' : ''}。
</p>
<form
  onsubmit={(e) => {
    e.preventDefault()
    void save()
  }}
>
  <div class="row">
    <label>
      <input
        type="text"
        inputmode="decimal"
        bind:value={input}
        oninput={() => (done = false)}
        class:bad={!valid}
        aria-label="二重反応の無視時間（秒）"
      />
      <span>秒</span>
    </label>
    {#if !valid}
      <span class="warn">{MIN}〜{MAX} 秒で入れてください</span>
    {:else if error}
      <span class="warn" role="alert">変えられませんでした（{error}）</span>
    {:else if done}
      <span class="muted" role="status">変えました</span>
    {/if}
    <button class="primary" disabled={busy || !valid || !edited}>二重反応の無視時間を変える</button>
  </div>
</form>
{#if changedElsewhere}
  <p class="warn" role="alert">
    ほかの端末が二重反応の無視時間を変えました。
    <button type="button" onclick={reload}>今の値を読み直す</button>
  </p>
{/if}

<style>
  label {
    display: flex;
    align-items: center;
    gap: 0.5rem;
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
    gap: 0.5rem 1rem;
    margin-top: 0.5rem;
  }
  .row .primary {
    margin-left: auto;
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
