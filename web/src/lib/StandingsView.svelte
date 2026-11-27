<!--
  順位。車ごとのベストタイム（ペナルティ込み）で並べ、順位、トップとの差、走行の数を出す。
  「クラス別」（クラスごとの表）と「総合」（全車の表）を切り替える（この端末に覚える）。
  タイムのない車（走ったが記録がない、まだ走っていない）は、順位を付けずに後ろへ。
-->
<script lang="ts">
  import type { Snapshot } from './bindings/Snapshot'
  import { carNumbers } from './car.svelte'
  import { formatTime } from './format'
  import { classes, classOf, standingRows, type StandingRow } from './standings'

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

  function runs(row: StandingRow): string {
    return row.runs === 0 ? '未出走' : `${row.runs} 本`
  }
</script>

{#if snapshot.standings.length === 0 && snapshot.entries.length === 0}
  <p class="empty">走行はまだありません。</p>
{:else}
  {#if !single}
    <div class="views" role="group" aria-label="順位の出し方">
      <button type="button" aria-pressed={view === 'class'} onclick={() => choose('class')}>クラス別</button>
      <button type="button" aria-pressed={view === 'overall'} onclick={() => choose('overall')}>総合</button>
    </div>
  {/if}
  {#if !compact}
    <p class="help">ベストタイム（ペナルティ込み）の順。同じタイムは同じ順位。再出走になった走行は数えません。</p>
  {/if}
  {#each groups as group (group.name)}
    <section aria-label={group.name ?? '総合'}>
      {#if group.name !== null}<h3>{group.name}</h3>{/if}
      <div class="scroll">
        <table class:compact>
          <colgroup>
            <col class="w-rank" />
            <col class="w-car" />
            {#if group.name === null && !single}<col class="w-class" />{/if}
            <col />
            <col class="w-time" />
            <col class="w-gap" />
            <col class="w-runs" />
          </colgroup>
          <thead>
            <tr>
              <th class="num">順位</th>
              <th>車番</th>
              {#if group.name === null && !single}<th>クラス</th>{/if}
              <th>エントリー名</th>
              <th class="num">ベスト</th>
              <th class="num">差</th>
              <th class="num runs">本数</th>
            </tr>
          </thead>
          <tbody>
            {#each group.rows as row (row.car)}
              <tr class:top={row.rank === 1} class:none={row.best === null}>
                <td class="num rank">{row.rank ?? '—'}</td>
                <td class="car">{carNumbers.label(row.car)}</td>
                {#if group.name === null && !single}<td>{row.entry?.class ?? ''}</td>{/if}
                <td class="entry">{row.entry?.name ?? ''}</td>
                <td class="num best">{row.best ? formatTime(row.best.time) : '—'}</td>
                <td class="num">{row.gap === null || row.gap === 0 ? '' : `+${formatTime(row.gap)}`}</td>
                <td class="num runs">{runs(row)}</td>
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
  /* クラスごとの表で列の位置を揃える（名前の列だけが伸び縮みする） */
  table {
    width: 100%;
    max-width: 48rem;
    table-layout: fixed;
    border-collapse: collapse;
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
  .w-runs {
    width: 4.5rem;
  }
  /* スマートフォンの幅では、本数を出さない */
  /* スマートフォンの幅では、本数を出さず、ほかの列を詰めて名前の幅を取る */
  @media (max-width: 30rem) {
    .w-runs {
      width: 0;
    }
    .runs {
      display: none;
    }
    .w-rank {
      width: 2.25rem;
    }
    .w-car {
      width: 3rem;
    }
    .w-class {
      width: 2.5rem;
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
  tr.none {
    color: var(--muted);
  }
  .empty {
    color: var(--muted);
  }
</style>
