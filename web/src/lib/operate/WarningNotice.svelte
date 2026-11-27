<!--
  計算の警告（`Outcome.warnings`）が新しく出たときの知らせ。下の帯の上に重ねて、色を付けずに 10 秒出す。
  警告は、効かなかった操作など（列にいない車を外そうとした、走行にならなかった通過への訂正など）。結果は変えていない。
  警告はログ全体から毎回出るので、前の結果になかったものだけを出す（画面を開いたときにすでにあったものは出さない）。
-->
<script lang="ts">
  import type { Snapshot } from '../bindings/Snapshot'
  import type { Warning } from '../bindings/Warning'
  import { carLabel } from '../car.svelte'

  let { snapshot }: { snapshot: Snapshot } = $props()

  const SHOW_MS = 10_000

  /** 前の結果の警告（セッションごと。$state にしない）。同じ警告が複数あれば、その数。 */
  let seen: { session: number; counts: Map<string, number> } | null = null
  let shown = $state<{ key: number; text: string }[]>([])
  let nextKey = 1

  function count(warnings: Warning[]): Map<string, number> {
    const counts = new Map<string, number>()
    for (const w of warnings) {
      const key = JSON.stringify(w)
      counts.set(key, (counts.get(key) ?? 0) + 1)
    }
    return counts
  }

  $effect(() => {
    const counts = count(snapshot.outcome.warnings)
    if (seen?.session !== snapshot.session) {
      seen = { session: snapshot.session, counts }
      shown = []
      return
    }
    const added: Warning[] = []
    for (const [key, n] of counts) {
      for (let i = seen.counts.get(key) ?? 0; i < n; i++) added.push(JSON.parse(key))
    }
    seen.counts = counts
    for (const warning of added) {
      const item = { key: nextKey++, text: describe(warning) }
      shown = [...shown, item]
      setTimeout(() => (shown = shown.filter((s) => s.key !== item.key)), SHOW_MS)
    }
  })

  function describe(w: Warning): string {
    switch (w.type) {
      case 'NotQueued':
        return `${carLabel(w.target)} は出走待ちの列にいないので、列は変えていません（すでにスタートした、外した、など）。`
      case 'NoSuchRun':
        return `通過記録 No.${w.target} は走行になっていないので、その走行への訂正（車番、ペナルティ、コースアウト）は効いていません。`
      case 'InvalidReport':
        return `通過記録 No.${w.target} の走行のコースアウトの報告は、ポジションがゴール以降なので使っていません。`
      case 'UnknownPassage':
        return `通過記録 No.${w.target} はないので、無効にする・取り消す操作は効いていません。`
      case 'DuplicatePassage':
        return `通過記録 No.${w.target} が二重に届きました。最初のものを使っています。`
    }
  }
</script>

{#each shown as item (item.key)}
  <p class="warning" role="status">
    <span>{item.text}</span>
    <button type="button" onclick={() => (shown = shown.filter((s) => s.key !== item.key))}>閉じる</button>
  </p>
{/each}

<style>
  /* 下の帯の上に重ねて出す（置き場所は BottomBar） */
  .warning {
    display: flex;
    align-items: center;
    gap: 1rem;
    box-sizing: border-box;
    width: min(48rem, 100%);
    margin: 0;
    padding: 0.5rem 0.5rem 0.5rem 1rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    color: var(--text);
    background: var(--surface);
    box-shadow: 0 0.25rem 1rem rgb(0 0 0 / 0.4);
  }
  span {
    flex: 1;
  }
  button {
    min-height: 2.75rem;
  }
</style>
