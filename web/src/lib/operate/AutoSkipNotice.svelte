<!--
  自動の列入れが、出走待ちの列にいる車を飛ばしたときの警告（「ここから」の棒をその車より上に置いていた。操作の誤りかもしれない）。
  しばらく出して消える。「閉じる」でも消せる。画面を開いたときにすでにあった分（前に起きたこと）は出さない。
-->
<script lang="ts">
  import type { AutoSkipped } from '../bindings/AutoSkipped'
  import type { Snapshot } from '../bindings/Snapshot'
  import { carLabel } from '../car.svelte'

  let { snapshot }: { snapshot: Snapshot } = $props()

  /** 警告を出しておく時間（ミリ秒）。 */
  const SHOW_MS = 30_000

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

  $effect(() => {
    if (!shown) return
    const timer = setTimeout(() => (shown = null), SHOW_MS)
    return () => clearTimeout(timer)
  })

  function cars(list: number[]): string {
    return list.map(carLabel).join('、')
  }
</script>

{#if shown}
  <p class="notice" role="alert">
    <span>
      「ここから」の棒の下に、出走待ちの列にいる {cars(shown.cars)} があったので、自動の列入れは飛ばして{shown.enqueued.length > 0
        ? ` ${cars(shown.enqueued)} を入れました`
        : 'ました'}（飛ばした車は列に残っています）。棒の位置を確かめてください。
    </span>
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
    border: 2px solid var(--warn);
    border-radius: 0.5rem;
    font-weight: bold;
    color: var(--warn);
    background: var(--warn-surface);
    box-shadow: 0 0.25rem 1rem rgb(0 0 0 / 0.4);
    transform: translateX(-50%);
  }
  span {
    flex: 1;
  }
</style>
