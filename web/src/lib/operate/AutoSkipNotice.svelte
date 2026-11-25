<!--
  自動の列入れが、この本目ですでに並んだ車を飛ばしたときの知らせ（「ここから」の棒をその車より上に置いていた）。
  - 出走待ちの列にいる車を飛ばしたら、操作の誤りかもしれないので警告の色で出す。
  - もう列にいない車（走った、外した）だけなら、色を付けずに出す（先に「列へ」で入れた車に来たときなど、ふつうにも起きる）。
  しばらく出して消える。「閉じる」でも消せる。画面を開いたときにすでにあった分（前に起きたこと）は出さない。
-->
<script lang="ts">
  import type { AutoSkipped } from '../bindings/AutoSkipped'
  import type { Snapshot } from '../bindings/Snapshot'
  import { carLabel } from '../car.svelte'

  let { snapshot }: { snapshot: Snapshot } = $props()

  /** 出しておく時間（ミリ秒）。警告と、色を付けない知らせ。 */
  const WARNING_MS = 30_000
  const INFO_MS = 15_000

  /** 最後に見た、飛ばしたことの番号（セッションごと。$state にしない）。 */
  let seen: { session: number; serial: number | null } | null = null
  let shown = $state<AutoSkipped | null>(null)

  $effect(() => {
    const skipped = snapshot.auto_skipped
    const serial = skipped?.serial ?? null
    if (seen?.session !== snapshot.session) {
      seen = { session: snapshot.session, serial }
      shown = null
      return
    }
    if (serial === seen.serial) return
    seen.serial = serial
    if (skipped) shown = skipped
  })

  let warning = $derived(shown !== null && shown.in_queue.length > 0)

  $effect(() => {
    if (!shown) return
    const timer = setTimeout(() => (shown = null), warning ? WARNING_MS : INFO_MS)
    return () => clearTimeout(timer)
  })

  function cars(list: number[]): string {
    return list.map(carLabel).join('、')
  }

  function message({ in_queue, gone, enqueued }: AutoSkipped): string {
    const then = enqueued.length > 0 ? `飛ばして ${cars(enqueued)} を入れました` : '飛ばしました'
    if (in_queue.length === 0) {
      return `「ここから」の棒の下の ${cars(gone)} は、この本目でもう並んだので、自動の列入れは${then}。`
    }
    const also = gone.length > 0 ? `この本目でもう並んだ ${cars(gone)} も飛ばしました。` : ''
    return (
      `「ここから」の棒の下に、出走待ちの列にいる ${cars(in_queue)} があったので、自動の列入れは${then}` +
      `（飛ばした車は列に残っています）。${also}棒の位置を確かめてください。`
    )
  }
</script>

{#if shown}
  <p class="notice" class:warning role={warning ? 'alert' : 'status'}>
    <span>{message(shown)}</span>
    <button type="button" onclick={() => (shown = null)}>閉じる</button>
  </p>
{/if}

<style>
  /* 下の帯のすぐ上に重ねる（親が position: relative） */
  .notice {
    position: absolute;
    bottom: calc(100% + 0.5rem);
    left: 50%;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 1rem;
    box-sizing: border-box;
    width: min(48rem, calc(100% - 1.5rem));
    margin: 0;
    padding: 0.75rem 1rem;
    border: 2px solid var(--line);
    border-radius: 0.5rem;
    color: var(--text);
    background: var(--surface);
    box-shadow: 0 0.25rem 1rem rgb(0 0 0 / 0.4);
    transform: translateX(-50%);
  }
  /* 列にいる車を飛ばした（操作の誤りかもしれない） */
  .notice.warning {
    border-color: var(--warn);
    font-weight: bold;
    color: var(--warn);
    background: var(--warn-surface);
  }
  span {
    flex: 1;
  }
</style>
