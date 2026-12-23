<!--
  見る人向けの画面の「タイム表」。エントリーリストに、本目ごとの結果の列を足した形。
  - 行はエントリーリストの順。エントリーリストにない車で走ったものは、その後ろに最初に走った順で。車なしの走行は出さない。
  - 本目ごとに、結果とペナルティ（P×回数、MC、DNF）の 2 列。結果の欄は、結果（ペナルティ込みのタイム、MC、DNF、再出走、走行中、DNS）。その下に小さく、ペナルティなしのタイムと
    パイロンタッチの回数（ペナルティがあるとき）や、リタイアなどの状態。運営がタイムを入れた走行は「手入力」、手動の通過で計ったタイムは「手押し」。
  - 時刻（スタートの時刻）や区間タイムは出さない（運営の画面のタイム表にある）。
-->
<script lang="ts">
  import type { Run } from './bindings/Run'
  import type { SessionInfo } from './bindings/SessionInfo'
  import type { Snapshot } from './bindings/Snapshot'
  import { carNumbers } from './car.svelte'
  import { entryOf } from './entries'
  import { formatTime } from './format'
  import { describePenalty } from './penalty.svelte'
  import { heatCount, heatRun, heatsByCar, heatText, rawTime, resultMark } from './run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let heats = $derived(heatsByCar(snapshot.outcome.runs, snapshot.outcome.dns))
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

  /** 結果の下に小さく出す説明（ペナルティなしのタイムとパイロンタッチの回数、止まった理由、手入力か手押し）。 */
  function detail(run: Run): string {
    const raw = rawTime(run, positions)
    const pylons = run.penalty.pylons > 0 ? `P×${run.penalty.pylons}` : ''
    // 入れたタイムは、ゴールの記録がなくてもタイムになるので、止まった理由は出さない
    if (run.entered_time !== null) {
      const penalty = run.result.type === 'Time' && run.result.time === raw ? [] : [formatTime(raw!), pylons]
      return [...penalty, '手入力'].filter((s) => s !== '').join(' ')
    }
    if (run.status.type === 'Off') {
      switch (run.status.cause.type) {
        case 'Reported':
        case 'PushedOut':
          return 'リタイア'
        case 'TimedOut':
          return '時間切れ'
        case 'Suspended':
          return '中断'
      }
    }
    if (raw === null) return ''
    const penalty = run.result.type === 'Time' && run.result.time === raw ? [] : [formatTime(raw), pylons]
    return [...penalty, resultMark(run)].filter((s) => s !== '').join(' ')
  }
</script>

<p class="help">
  エントリーリストの順。結果はペナルティ込み（パイロンタッチ 1 回 {session.config.pylon_penalty / 1_000_000}
  秒）で、ペナルティがあれば下にペナルティなしのタイムと回数を出します。「手入力」は、運営がストップウォッチなどのタイムを入れた走行、「手押し」は、スタートかゴールを光電管でなく人がボタンを押して計った走行です。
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
        {#each heatColumns as i (i)}<col class="w-heat" /><col class="w-pen" />{/each}
      </colgroup>
      <thead>
        <tr>
          <th rowspan="2">車番</th>
          {#if showClass}<th rowspan="2">クラス</th>{/if}
          <th rowspan="2">エントリー名</th>
          {#each heatColumns as i (i)}<th class="heat-head" colspan="2">{i + 1}本目</th>{/each}
        </tr>
        <tr>
          {#each heatColumns as i (i)}<th class="num sub">タイム</th><th class="sub pen">ペナルティ</th>{/each}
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
              {@const cell = list[i]}
              {@const run = heatRun(cell)}
              <td class="num" class:running={run?.result.type === 'Running'} class:dns={cell === 'DNS'}>
                {#if cell}
                  <span class="result">{heatText(cell)}</span>
                  {#if run && detail(run)}<small>{detail(run)}</small>{/if}
                {/if}
              </td>
              <td class="pen">{run ? describePenalty(run.penalty) : ''}</td>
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
    --pen: 5.5rem;
    --name: 9rem;
    width: 100%;
    min-width: calc(var(--base) + var(--name) + var(--heats) * (var(--heat) + var(--pen)));
    max-width: calc(var(--base) + 24rem + var(--heats) * (var(--heat) + var(--pen)));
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
  .w-pen {
    width: var(--pen);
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
  /* 長ければ、空白のところで折り返す（隣のペナルティの列にはみ出さないように） */
  small {
    display: block;
    font-size: 0.75rem;
    color: var(--muted);
    white-space: normal;
    word-break: keep-all;
  }
  .running .result {
    color: var(--accent);
  }
  .dns .result {
    color: var(--muted);
  }
  /* スマートフォンの幅では、列を詰めて名前の幅を取る */
  @media (max-width: 30rem) {
    table {
      --base: 3rem;
      --heat: 4.75rem;
      --pen: 4.5rem;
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
