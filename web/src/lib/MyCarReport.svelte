<!--
  「自分の車」の 1 台ぶんの、本人の申告（練習会で運営が本人の申告を受け付けている間だけ出す）。
  今の様子（列の何台目か、走行中か、見送ると知らせたか、今日はもう走らないか）と、押せるもの:
  - 列に並んだ / 列から外れる（本人が並んだと知らせた列だけ）
  - 次の 1 本を見送る（列にいれば外れる）/ 見送りを取り消す（本人が知らせた見送りだけ）
  - 今日はもう走らない（列にいれば外れる。自動の列入れが飛ばす）/ 取り消す（本人が知らせたものだけ）
  運営が入れた列や DNS、運営が決めた「今日はもう走らない」は、ここからは変えられない（運営に知らせてもらう）。
-->
<script lang="ts">
  import { selfReport } from './api'
  import type { SelfReport } from './bindings/SelfReport'
  import type { Snapshot } from './bindings/Snapshot'
  import { dnsHeat, heatsByCar } from './run'

  let { session, snapshot, car }: { session: number; snapshot: Snapshot; car: number } = $props()

  let practice = $derived(snapshot.practice)
  let withdrawn = $derived(practice?.withdrawn.find((w) => w.car === car) ?? null)
  let position = $derived(snapshot.outcome.queue.indexOf(car))
  let selfQueued = $derived(practice?.self_queued.includes(car) ?? false)
  let onCourse = $derived(snapshot.outcome.runs.some((run) => run.car === car && run.status.type === 'Running'))
  let heats = $derived(heatsByCar(snapshot.outcome.runs, snapshot.outcome.dns))
  let list = $derived(heats.get(car) ?? [])
  /** 走った本数（再出走になった走行と DNS は数えない）。 */
  let ran = $derived(list.filter((cell) => cell !== 'DNS' && cell.result.type !== 'Rerun').length)
  /** 見送ると知らせた本目（いちばん後の本目が、本人の DNS なら）。 */
  let skipped = $derived.by(() => {
    if (list.at(-1) !== 'DNS') return null
    const heat = list.length
    return practice?.self_dns.some((d) => d.car === car && d.heat === heat) ? heat : null
  })
  let next = $derived(dnsHeat(heats, car))

  let busy = $state(false)
  let error = $state<string | null>(null)

  async function send(report: SelfReport) {
    busy = true
    error = null
    try {
      await selfReport(session, report)
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<div class="report">
  <p class="state" aria-live="polite">
    {#if withdrawn}
      {withdrawn.self_reported ? '今日はもう走らない、と知らせています。' : '運営が、今日はもう走らない車にしました。'}
    {:else if onCourse}
      走行中です。
    {:else if position === 0}
      列の先頭です。次にスタートします。
    {:else if position > 0}
      列に並んでいます（{position + 1} 台目）。
    {:else if skipped !== null}
      {skipped} 本目を見送る、と知らせています。
    {:else}
      列に並んでいません。
    {/if}
    {#if ran > 0}<span class="ran">{ran} 本走りました</span>{/if}
  </p>
  <div class="buttons">
    {#if withdrawn}
      {#if withdrawn.self_reported}
        <button type="button" disabled={busy} onclick={() => send({ type: 'CancelWithdraw', car })}>取り消す（また走る）</button>
      {/if}
    {:else}
      {#if position < 0 && !onCourse}
        <button type="button" class="primary" disabled={busy} onclick={() => send({ type: 'Queue', car })}>列に並んだ</button>
      {/if}
      {#if position >= 0 && selfQueued}
        <button type="button" disabled={busy} onclick={() => send({ type: 'CancelQueue', car })}>列から外れる</button>
      {/if}
      {#if skipped !== null && position < 0}
        <button type="button" disabled={busy} onclick={() => send({ type: 'CancelSkip', car, heat: skipped! })}>見送りを取り消す</button>
      {/if}
      <button type="button" disabled={busy} onclick={() => send({ type: 'Skip', car, heat: next })}
        >次の 1 本（{next} 本目）を見送る</button
      >
      <button type="button" disabled={busy} onclick={() => send({ type: 'Withdraw', car })}>今日はもう走らない</button>
    {/if}
  </div>
  {#if withdrawn && !withdrawn.self_reported}
    <p class="muted">また走るときは、運営に知らせてください。</p>
  {/if}
  {#if error}<p class="error" role="alert">知らせられませんでした（{error}）</p>{/if}
</div>

<style>
  .report {
    flex: 1 1 100%;
  }
  .state {
    margin: 0 0 0.5rem;
    font-weight: bold;
  }
  .ran {
    margin-left: 0.5rem;
    font-weight: normal;
    color: var(--muted);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .primary {
    min-width: 8rem;
    font-weight: bold;
  }
  p {
    margin: 0.5rem 0 0;
  }
  .muted {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .error {
    color: var(--warn);
  }
</style>
