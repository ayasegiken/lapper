<!-- キーボードの操作の一覧（? で開閉）。 -->
<script lang="ts">
  import { keyboard } from './keyboard.svelte'

  const groups: { title: string; keys: [string, string][] }[] = [
    {
      title: '選ぶ',
      keys: [
        ['Tab', '選ぶ対象を切り替える（出走待ち / コース上の車）'],
        ['↑ ↓', '車を選ぶ'],
        ['Esc', '選んでいる枠を隠す'],
      ],
    },
    {
      title: '出走待ち',
      keys: [
        ['Alt + ↑ ↓', '選んでいる車を 1 つ前 / 後ろへ動かす'],
        ['Delete', '選んでいる車を列から外す（確認あり）'],
        ['E', '列に追加のモードに入る（数字と英字で車番、↑↓ でエントリーリストから選び、Enter で入れる。Esc で戻る）'],
      ],
    },
    {
      title: 'コース上の車（選んでいる車）',
      keys: [
        ['P', 'パイロンタッチを 1 回増やす'],
        ['Shift + P', 'パイロンタッチを 1 回減らす'],
        ['M', 'ミスコースを入れる / 取り消す'],
        ['D', 'DNF を入れる / 取り消す'],
        ['O', 'コースアウトを報告する（確認あり）'],
      ],
    },
    {
      title: '手動の通過',
      keys: [['Ctrl + 1, 2, …', '下の帯の 1 つ目、2 つ目…のゲートの通過を記録する']],
    },
  ]
</script>

{#if keyboard.help}
  <section class="help" aria-label="キーボードの操作">
    <div class="top">
      <strong>キーボードの操作</strong>
      <button type="button" onclick={() => (keyboard.help = false)}>閉じる</button>
    </div>
    {#each groups as group (group.title)}
      <h3>{group.title}</h3>
      <dl>
        {#each group.keys as [key, action] (key)}
          <dt><kbd>{key}</kbd></dt>
          <dd>{action}</dd>
        {/each}
      </dl>
    {/each}
    <p class="note">入力欄で打っているときと、モーダルを開いているときは使えません。? でこの一覧を開閉します。</p>
  </section>
{/if}

<style>
  .help {
    position: fixed;
    right: 1rem;
    bottom: 9rem;
    z-index: 10;
    width: min(30rem, calc(100vw - 2rem));
    max-height: 70dvh;
    overflow-y: auto;
    padding: 0.75rem 1rem;
    border: 1px solid var(--line);
    border-radius: 0.75rem;
    background: var(--background);
    box-shadow: 0 0.5rem 1.5rem rgb(0 0 0 / 0.3);
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h3 {
    margin: 0.75rem 0 0.25rem;
    font-size: 0.875rem;
    color: var(--muted);
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 0.25rem 0.75rem;
    margin: 0;
    font-size: 0.875rem;
  }
  dt {
    white-space: nowrap;
  }
  dd {
    margin: 0;
  }
  kbd {
    padding: 0 0.375rem;
    border: 1px solid var(--line);
    border-radius: 0.25rem;
    font-family: inherit;
    background: var(--surface);
  }
  .note {
    margin: 0.75rem 0 0;
    font-size: 0.75rem;
    color: var(--muted);
  }
</style>
