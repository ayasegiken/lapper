<!--
  順位。車ごとのベストタイム（ペナルティ込み）で並べ、順位、トップとの差、本目ごとの結果とペナルティ（1 本目、2 本目…。いちばん多く走った車の本数まで）を出す。
  「クラス別」（クラスごとの表）と「総合」（全車の表）を切り替える（この端末に覚える）。
  タイムのない車（走ったが記録がない、まだ走っていない）は、順位を付けずに後ろへ。
  運営がタイムを入れた走行は、本目の欄に「手入力」、手動の通過で計ったタイムは「手押し」と出す。
-->
<script lang="ts">
  import type { Snapshot } from './bindings/Snapshot'
  import { carNumbers } from './car.svelte'
  import { formatTime } from './format'
  import { describePenalty } from './penalty.svelte'
  import { heatCount, heatRun, heatsByCar, heatText, resultMark } from './run'
  import { classes, classOf, standingRows } from './standings'

  let { snapshot, compact = false }: { snapshot: Snapshot; compact?: boolean } = $props()

  const KEY = 'lapper.standings.view'
  type View = 'class' | 'overall'

  function load(): View {
    try {
      return localStorage.getItem(KEY) === 'overall' ? 'overall' : 'class'
    } catch {
      return 'class'
    }
  }

  let view = $state<View>(load())

  function choose(next: View) {
    view = next
    try {
      localStorage.setItem(KEY, next)
    } catch {
      // 覚えられなくても切り替えはできる
    }
  }

  let list = $derived(classes(snapshot))
  /** クラスが 1 つしかなければ（クラスを使っていなければ）、切り替えずに総合だけを出す。 */
  let single = $derived(list.length <= 1)
  let groups = $derived(
    view === 'overall' || single
      ? [{ name: null as string | null, rows: standingRows(snapshot) }]
      : list.map((name) => ({ name, rows: standingRows(snapshot, (car) => classOf(snapshot, car) === name) })),
  )

  let heats = $derived(heatsByCar(snapshot.outcome.runs, snapshot.outcome.dns))
  /** 本目の列の数（まだ誰も走っていなければ 1 本目だけ）。 */
  let heatColumns = $derived(Array.from({ length: Math.max(1, heatCount(heats)) }, (_, i) => i))
</script>

{#if groups.every((group) => group.rows.length === 0)}
  <p class="empty">走行はまだありません。</p>
{:else}
  {#if !single}
    <div class="views" role="group" aria-label="順位の出し方">
      <button type="button" aria-pressed={view === 'class'} onclick={() => choose('class')}>クラス別</button>
      <button type="button" aria-pressed={view === 'overall'} onclick={() => choose('overall')}>総合</button>
    </div>
  {/if}
  {#if !compact}
    <p class="help">ベストタイム（ペナルティ込み）の順。同じタイムなら、2 番目に良いタイムで決めます（それも同じなら同じ順位）。本目ごとの結果もペナルティ込みで、太字がベストです。「手入力」は、運営がストップウォッチなどのタイムを入れた走行、「手押し」は、スタートかゴールを光電管でなく人がボタンを押して計った走行です。</p>
  {/if}
  {#each groups as group (group.name)}
    <section aria-label={group.name ?? '総合'}>
      {#if group.name !== null}<h3>{group.name}</h3>{/if}
      <div class="scroll">
        <table
          class:compact
          class:with-class={group.name === null && !single}
          style:--heats={heatColumns.length}
        >
          <colgroup>
            <col class="w-rank" />
            <col class="w-car" />
            {#if group.name === null && !single}<col class="w-class" />{/if}
            <col />
            <col class="w-time" />
            <col class="w-gap" />
            {#each heatColumns as i (i)}<col class="w-heat" /><col class="w-pen" />{/each}
          </colgroup>
          <thead>
            <tr>
              <th class="num" rowspan="2">順位</th>
              <th rowspan="2">車番</th>
              {#if group.name === null && !single}<th rowspan="2">クラス</th>{/if}
              <th rowspan="2">エントリー名</th>
              <th class="num" rowspan="2">ベスト</th>
              <th class="num" rowspan="2">差</th>
              {#each heatColumns as i (i)}<th class="heat-head" colspan="2">{i + 1}本目</th>{/each}
            </tr>
            <tr>
              {#each heatColumns as i (i)}<th class="num sub">タイム</th><th class="sub pen">ペナルティ</th>{/each}
            </tr>
          </thead>
          <tbody>
            {#each group.rows as row (row.car)}
              {@const list = heats.get(row.car) ?? []}
              <tr class:top={row.rank === 1} class:none={row.best === null}>
                <td class="num rank">{row.rank ?? '—'}</td>
                <td class="car">{carNumbers.label(row.car)}</td>
                {#if group.name === null && !single}<td>{row.entry?.class ?? ''}</td>{/if}
                <td class="entry">{row.entry?.name ?? ''}</td>
                <td class="num best">{row.best ? formatTime(row.best.time) : '—'}</td>
                <td class="num">{row.gap === null || row.rank === 1 ? '' : `+${formatTime(row.gap)}`}</td>
                {#each heatColumns as i (i)}
                  {@const cell = list[i]}
                  {@const run = heatRun(cell)}
                  {@const mark = run ? resultMark(run) : ''}
                  <td class="num heat" class:is-best={run !== undefined && run.id === row.best?.run} class:dns={cell === 'DNS'}
                    >{cell ? heatText(cell) : ''}{#if mark}<small class="mark">{mark}</small
                      >{/if}</td
                  >
                  <td class="pen">{run ? describePenalty(run.penalty) : ''}</td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
  {/each}
{/if}

<style>
  .views {
    display: inline-flex;
    margin-bottom: 0.5rem;
  }
  .views button {
    min-height: 2.75rem;
    padding: 0 1rem;
    font: inherit;
  }
  .views button:first-child {
    border-radius: 0.375rem 0 0 0.375rem;
  }
  .views button:last-child {
    border-radius: 0 0.375rem 0.375rem 0;
    margin-left: -1px;
  }
  .views button[aria-pressed='true'] {
    font-weight: bold;
    color: var(--text);
    border-color: var(--accent);
    background: var(--accent-surface);
  }
  .help {
    margin-top: 0;
    color: var(--muted);
  }
  section + section {
    margin-top: 1.25rem;
  }
  h3 {
    margin: 0 0 0.25rem;
    font-size: 1rem;
  }
  .scroll {
    overflow-x: auto;
  }
  /*
   * クラスごとの表で列の位置を揃える（名前の列だけが伸び縮みする）。本目の列が増えて幅が足りなければ、
   * 名前の幅を残して表を横にスクロールする。
   */
  table {
    --base: 3rem + 4rem + 5.5rem + 5rem;
    --heat: 5rem;
    --pen: 5.5rem;
    --name: 9rem;
    width: 100%;
    min-width: calc(var(--base) + var(--name) + var(--heats) * (var(--heat) + var(--pen)));
    max-width: calc(var(--base) + 24rem + var(--heats) * (var(--heat) + var(--pen)));
    table-layout: fixed;
    border-collapse: collapse;
  }
  table.with-class {
    --base: 3rem + 4rem + 4rem + 5.5rem + 5rem;
  }
  .w-rank {
    width: 3rem;
  }
  .w-car {
    width: 4rem;
  }
  .w-class {
    width: 4rem;
  }
  .w-time {
    width: 5.5rem;
  }
  .w-gap {
    width: 5rem;
  }
  .w-heat {
    width: var(--heat);
  }
  .w-pen {
    width: var(--pen);
  }
  /* スマートフォンの幅では、列を詰めて名前の幅を取る */
  @media (max-width: 30rem) {
    table {
      --base: 2.25rem + 3rem + 4.5rem + 4.25rem;
      --heat: 4.5rem;
      --pen: 4.5rem;
      --name: 7rem;
    }
    table.with-class {
      --base: 2.25rem + 3rem + 3rem + 4.5rem + 4.25rem;
    }
    .w-rank {
      width: 2.25rem;
    }
    .w-car {
      width: 3rem;
    }
    .w-class {
      width: 3rem;
    }
    .w-time {
      width: 4.5rem;
    }
    .w-gap {
      width: 4.25rem;
    }
    th,
    td {
      padding: 0.375rem 0.25rem;
    }
  }
  th,
  td {
    padding: 0.375rem 0.5rem;
    border-bottom: 1px solid var(--line);
    text-align: left;
    white-space: nowrap;
  }
  .compact th,
  .compact td {
    padding: 0.25rem 0.375rem;
  }
  th {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .num {
    font-variant-numeric: tabular-nums;
    text-align: right;
  }
  .rank,
  .car,
  .best {
    font-weight: bold;
  }
  .car {
    font-variant-numeric: tabular-nums;
  }
  .entry {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  tr.top .best {
    color: var(--ok);
  }
  .heat {
    color: var(--muted);
  }
  /* 本目の見出しは、タイムとペナルティの 2 列にまたがる */
  .heat-head {
    text-align: center;
  }
  th.sub {
    font-size: 0.75rem;
  }
  .pen {
    font-size: 0.875rem;
    color: var(--warn);
  }
  th.pen {
    color: var(--muted);
  }
  .heat.dns {
    color: var(--muted);
  }
  .heat.is-best {
    font-weight: bold;
    color: var(--text);
  }
  tr.none {
    color: var(--muted);
  }
  .mark {
    display: block;
    font-size: 0.6875rem;
    font-weight: normal;
    color: var(--muted);
  }
  .empty {
    color: var(--muted);
  }
</style>
