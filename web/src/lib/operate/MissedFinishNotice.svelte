<!--
  ゴールの反応が抜けた（か、途中でリタイアした）かもしれない走行の知らせ（練習会モード）。下の帯の上に重ねて出す。
  結果はまだ変えていない。人が見て、どちらかを選ぶまで出しておく。
  - 「抜けていた」: リタイアを報告する。その走行は DNF になり、後ろの車のタイムが計算し直される。
  - 「抜けていない」: ゴールを確かめたと記録する。ほかの端末でも、その走行は挙げなくなる。
  「あとで」で小さくたためる（下のパネルを隠し続けないように）。別の走行が疑わしくなったら、また開いて出す。
-->
<script lang="ts">
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { outbox } from '../outbox.svelte'
  import { carName, missedFinishNotice, type MissedFinishNotice } from '../run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let notice = $derived(missedFinishNotice(snapshot))

  /** 答えを送って、結果に反映されるのを待っている走行（二重に押さないように）。送り終えたら空にする。 */
  let sent = $state<number | null>(null)
  $effect(() => {
    if (outbox.pending === 0) sent = null
  })

  /** 「あとで」でたたんだ走行。 */
  let later = $state<number | null>(null)

  function missed({ run, lastPosition, question }: MissedFinishNotice) {
    if (!confirm(question)) return
    sent = run.id
    outbox.send(session.id, [
      { event: { type: 'ReportOff', run: run.id, last_position: lastPosition, at: 0 }, atNow: true },
    ])
  }

  function finished({ run }: MissedFinishNotice) {
    sent = run.id
    outbox.send(session.id, [{ event: { type: 'ConfirmFinish', run: run.id, confirmed: true } }])
  }
</script>

{#if notice && later === notice.run.id}
  <button type="button" class="folded" onclick={() => (later = null)}>
    {carName(notice.run)} のゴールの抜けを確かめる
  </button>
{:else if notice}
  <div class="notice" role="alert">
    <p>{notice.text}</p>
    <div class="actions">
      <button type="button" class="primary" disabled={sent === notice.run.id} onclick={() => missed(notice)}>
        抜けていた（DNF にして直す）
      </button>
      <button type="button" disabled={sent === notice.run.id} onclick={() => finished(notice)}>
        抜けていない（このタイムで正しい）
      </button>
      <button type="button" class="later" onclick={() => (later = notice.run.id)}>あとで</button>
    </div>
  </div>
{/if}

<style>
  /* 下の帯の上に重ねて出す（置き場所は BottomBar） */
  .notice {
    box-sizing: border-box;
    width: min(48rem, 100%);
    padding: 0.75rem 1rem;
    border: 2px solid var(--warn);
    border-radius: 0.5rem;
    color: var(--text);
    background: var(--warn-surface);
    box-shadow: 0 0.25rem 1rem rgb(0 0 0 / 0.4);
  }
  .folded {
    border: 2px solid var(--warn);
    color: var(--text);
    background: var(--warn-surface);
  }
  p {
    margin: 0 0 0.5rem;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
  }
  button {
    min-height: 2.75rem;
  }
  .later {
    margin-left: auto;
  }
  .primary {
    font-weight: bold;
  }
</style>
