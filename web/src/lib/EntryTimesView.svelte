<!--
  見る人向けの画面の「タイム表」。エントリーリストに、本目ごとの結果の列を足した形。
  - 行はエントリーリストの順。エントリーリストにない車で走ったものは、その後ろに最初に走った順で。車なしの走行は出さない。
  - 本目ごとの欄: 結果（ペナルティ込みのタイム、MC、DNF、再出走、走行中）。その下に小さく、ペナルティなしのタイムと
    パイロンタッチの回数（ペナルティがあるとき）や、コースアウトなどの状態。
  - 時刻（スタートの時刻）や区間タイムは出さない（運営の画面のタイム表にある）。
-->
<script lang="ts">
  import type { Run } from './bindings/Run'
  import type { SessionInfo } from './bindings/SessionInfo'
  import type { Snapshot } from './bindings/Snapshot'
  import { carNumbers } from './car.svelte'
  import { entryOf } from './entries'
  import { formatTime } from './format'
  import { heatCount, heatsByCar, heatText, rawTime } from './run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let heats = $derived(heatsByCar(snapshot.outcome.runs))
  let heatColumns = $derived(Array.from({ length: Math.max(1, heatCount(heats)) }, (_, i) => i))
  /** エントリーリストの車と、その後ろにエントリーリストにない車（最初に走った順）。 */
  let cars = $derived.by(() => {
    const list = snapshot.entries.map((e) => e.car)
    const known = new Set(list)
    for (const car of heats.keys()) if (!known.has(car)) list.push(car)
    return list
  })
  let showClass = $derived(snapshot.entries.some((e) => e.class !== ''))
  let positions = $derived(session.config.course.length)

  /** 結果の下に小さく出す説明（ペナルティなしのタイムとパイロンタッチの回数、止まった理由）。 */
  function detail(run: Run): string {
    const raw = rawTime(run, positions)
    const pylons = run.penalty.pylons > 0 ? `P×${run.penalty.pylons}` : ''
    if (run.status.type === 'Off') {
      switch (run.status.cause.type) {
        case 'Reported':
        case 'PushedOut':
          return 'コースアウト'
        case 'TimedOut':
          return '時間切れ'
        case 'Suspended':
          return '中断'
        case 'Closed':
          return ''
      }
    }
    if (raw === null) return ''
    if (run.result.type === 'Time' && run.result.time === raw) return ''
    return [formatTime(raw), pylons].filter((s) => s !== '').join(' ')
  }
</script>

<p class="help">
  エントリーリストの順。結果はペナルティ込み（パイロンタッチ 1 回 {session.config.pylon_penalty / 1_000_000}
  秒）で、ペナルティがあれば下にペナルティなしのタイムと回数を出します。
</p>

{#if cars.length === 0}
  <p class="empty">エントリーリストも走行もまだありません。</p>
{:else}
  <div class="scroll">
    <table class:with-class={showClass} style:--heats={heatColumns.length}>
      <colgroup>
        <col class="w-car" />
        {#if showClass}<col class="w-class" />{/if}
        <col />
        {#each heatColumns as i (i)}<col class="w-heat" />{/each}
      </colgroup>
      <thead>
        <tr>
          <th>車番</th>
          {#if showClass}<th>クラス</th>{/if}
          <th>エントリー名</th>
          {#each heatColumns as i (i)}<th class="num">{i + 1}本目</th>{/each}
        </tr>
      </thead>
      <tbody>
        {#each cars as car (car)}
          {@const entry = entryOf(snapshot, car)}
          {@const list = heats.get(car) ?? []}
          <tr>
            <td class="car">{carNumbers.label(car)}</td>
            {#if showClass}<td>{entry?.class ?? ''}</td>{/if}
            <td class="entry">{entry?.name ?? ''}</td>
            {#each heatColumns as i (i)}
              {@const run = list[i]}
              <td class="num" class:running={run?.result.type === 'Running'}>
                {#if run}
                  <span class="result">{heatText(run)}</span>
                  {#if detail(run)}<small>{detail(run)}</small>{/if}
                {/if}
              </td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<style>
  .help {
    margin-top: 0;
    color: var(--muted);
  }
  .empty {
    color: var(--muted);
  }
  .scroll {
    overflow-x: auto;
  }
  /* 名前の列だけが伸び縮みする。本目の列が増えて幅が足りなければ、名前の幅を残して表を横にスクロールする */
  table {
    --base: 4rem;
    --heat: 5.5rem;
    --name: 9rem;
    width: 100%;
    min-width: calc(var(--base) + var(--name) + var(--heats) * var(--heat));
    max-width: calc(var(--base) + 24rem + var(--heats) * var(--heat));
    table-layout: fixed;
    border-collapse: collapse;
  }
  table.with-class {
    --base: 4rem + 4rem;
  }
  .w-car {
    width: 4rem;
  }
  .w-class {
    width: 4rem;
  }
  .w-heat {
    width: var(--heat);
  }
  th,
  td {
    padding: 0.375rem 0.5rem;
    border-bottom: 1px solid var(--line);
    text-align: left;
    vertical-align: top;
    white-space: nowrap;
  }
  th {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .num {
    font-variant-numeric: tabular-nums;
    text-align: right;
  }
  .car {
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .entry {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .result {
    display: block;
    font-weight: bold;
  }
  small {
    display: block;
    font-size: 0.75rem;
    color: var(--muted);
  }
  .running .result {
    color: var(--accent);
  }
  /* スマートフォンの幅では、列を詰めて名前の幅を取る */
  @media (max-width: 30rem) {
    table {
      --base: 3rem;
      --heat: 4.75rem;
      --name: 7rem;
    }
    table.with-class {
      --base: 3rem + 3rem;
    }
    .w-car {
      width: 3rem;
    }
    .w-class {
      width: 3rem;
    }
    th,
    td {
      padding: 0.375rem 0.25rem;
    }
  }
</style>
