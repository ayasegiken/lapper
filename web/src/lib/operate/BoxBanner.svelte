<!--
  計測ボックスの様子の帯（運営の画面の上）。サーバーを起動してからつながったことのあるボックスだけを見る
  （ボックスを使わず、手動の通過だけで計測するときは何も出さない）。
  - 計測中に、ボックスから何も届かない（3 秒以上。ボックスは時計を 1 秒ごとに送る）か、接続が切れていれば、目立たせて
    知らせる（電源が落ちた、ケーブルが抜けたなど）。その間の通過は記録されない。
  - どのセッションも開いていないときは、同じことを控えめに出す（開く前の確かめに）。
  - 計測の途中でボックスを起動し直したら、時計をそれまでの続きにそろえていることを出す。
  ボックスにつながっている光電管が反応しなくなったこと（光電管の電源など）は、ボックスからは分からない。
-->
<script lang="ts">
  import type { BoxStatus } from '../bindings/BoxStatus'
  import { formatTime } from '../format'

  let { boxes, timing }: { boxes: BoxStatus[]; timing: boolean } = $props()

  /** これより長く何も届かなければ、止まったとみなす（ミリ秒）。 */
  const SILENT_MS = 3_000

  let down = $derived(boxes.filter((b) => !b.connected || b.silent_ms > SILENT_MS))
  let shifted = $derived(timing ? boxes.filter((b) => b.connected && (b.clock_offset ?? 0) > 0) : [])

  function seconds(ms: number): string {
    return ms < 60_000 ? `${Math.floor(ms / 1000)} 秒` : `${Math.floor(ms / 60_000)} 分`
  }
</script>

{#if down.length > 0}
  <section class="banner" class:alarm={timing} role={timing ? 'alert' : undefined} aria-label="計測ボックス">
    {#each down as b (b.box_id)}
      <p>
        <strong>計測ボックス {b.box_id}</strong>
        {b.connected ? `から ${seconds(b.silent_ms)}、何も届いていません` : `との接続が切れています（最後に届いたのは ${seconds(b.silent_ms)}前）`}。
      </p>
    {/each}
    {#if timing}
      <p class="what">
        止まっている間の通過は記録されません。ボックスの電源とケーブルを確かめてください。コース上に車がいれば中断し、
        再出走にしてください。ボックスを起動し直すと、時計をそれまでの続きにそろえて計測を続けられます。
      </p>
    {/if}
  </section>
{/if}
{#if shifted.length > 0}
  <p class="shifted">
    {#each shifted as b (b.box_id)}
      計測ボックス {b.box_id} は計測の途中で起動し直したので、時計をそれまでの続きにそろえています（{formatTime(
        b.clock_offset ?? 0,
      )} 秒を足しています）。
    {/each}
  </p>
{/if}

<style>
  .banner {
    padding: 0.375rem 1rem;
    border-bottom: 1px solid var(--line);
    color: var(--muted);
  }
  .banner.alarm {
    border-bottom: 2px solid var(--warn);
    color: var(--text);
    background: var(--warn-surface);
  }
  .alarm strong {
    color: var(--warn);
  }
  p {
    margin: 0.25rem 0;
  }
  .what {
    font-size: 0.875rem;
  }
  .shifted {
    margin: 0;
    padding: 0.25rem 1rem;
    border-bottom: 1px solid var(--line);
    font-size: 0.875rem;
    color: var(--muted);
  }
</style>
