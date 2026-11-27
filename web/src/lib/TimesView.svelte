<!-- タイム表。走行ごとに、区間タイム、タイム、ペナルティ、結果、状態を表示する（新しい順）。 -->
<script lang="ts">
  import type { Run } from './bindings/Run'
  import type { RunFlag } from './bindings/RunFlag'
  import type { SessionInfo } from './bindings/SessionInfo'
  import type { Snapshot } from './bindings/Snapshot'
  import { entryOf } from './entries'
  import { carLabel } from './car.svelte'
  import { formatClock, formatTime, positionName } from './format'
  import { describePenalty } from './penalty.svelte'
  import PenaltyEditor from './PenaltyEditor.svelte'
  import { withHeats } from './run'

  let {
    session,
    snapshot,
    operating,
  }: { session: SessionInfo; snapshot: Snapshot; operating: boolean } = $props()

  let course = $derived(session.config.course)
  let positions = $derived(course.length)
  let segments = $derived(course.slice(1).map((gate, i) => `${gateName(course[i])}–${gateName(gate)}`))

  /** 走行と、その車の何本目か（新しい順）。 */
  let rows = $derived(withHeats(snapshot.outcome.runs).toReversed())

  function gateName(gate: number): string {
    return session.gate_names[gate] ?? `ゲート ${gate}`
  }

  /** 区間 `segment` のタイム（両端を通過していなければ `null`）。 */
  function segmentTime(run: Run, segment: number): number | null {
    const from = run.passes[segment]
    const to = run.passes[segment + 1]
    return from?.type === 'Passed' && to?.type === 'Passed' ? to.time - from.time : null
  }

  /** ペナルティなしのタイム（ゴールしていなければ `null`）。 */
  function total(run: Run): number | null {
    const finish = run.passes[positions - 1]
    return run.status.type === 'Finished' && finish?.type === 'Passed' ? finish.time - run.start_time : null
  }

  function result(run: Run): string {
    switch (run.result.type) {
      case 'Running':
        return ''
      case 'Time':
        return formatTime(run.result.time)
      case 'MissCourse':
        return 'MC'
      case 'Dnf':
        return 'DNF'
      case 'Rerun':
        return '再出走'
    }
  }

  function status(run: Run): string {
    const s = run.status
    switch (s.type) {
      case 'Running':
        return '走行中'
      case 'Finished':
        return 'ゴール'
      case 'Off':
        switch (s.cause.type) {
          case 'Reported':
            return 'コースアウト'
          case 'PushedOut':
            return 'コースアウト（推定: 次の車がスタート）'
          case 'TimedOut':
            return '時間切れ（推定）'
          case 'Suspended':
            return s.cause.requeued ? '中断で止まった（列に戻した）' : '中断で止まった（再出走の処理待ち）'
          case 'Closed':
            return 'セッションを終えたときに走行中だった'
        }
    }
  }

  /** 区間タイムの速い・遅い以外の目印。 */
  type ShownFlag = Exclude<RunFlag, { type: 'SlowSegment' | 'FastSegment' }>

  /**
   * 表に出す目印。区間タイムの速い・遅い（`SlowSegment` / `FastSegment`）は、区間タイムの列を見れば分かり、
   * 速い車や遅い車でも付くので出さない。
   */
  function shownFlags(run: Run): ShownFlag[] {
    return run.flags.filter((flag): flag is ShownFlag => flag.type !== 'SlowSegment' && flag.type !== 'FastSegment')
  }

  function describeFlag(flag: ShownFlag): string {
    switch (flag.type) {
      case 'MissingPass':
        return `${positionName(flag.position, positions)}の通過記録なし`
      case 'Reassigned':
        return `${positionName(flag.position, positions)}の割り当てを付け替えた`
      case 'NoCar':
        return '車番なし'
    }
  }

  /** 確認が必要な走行か（推定による状態、または表に出す目印がある）。 */
  function needsReview(run: Run): boolean {
    const cause = run.status.type === 'Off' ? run.status.cause.type : null
    return cause === 'PushedOut' || cause === 'TimedOut' || shownFlags(run).length > 0
  }
</script>

<p class="help">
  タイムはスタートからゴールまで、結果はペナルティ込み（パイロンタッチ 1 回 {session.config.pylon_penalty / 1_000_000}
  秒）です。{#if operating}ペナルティは走行中にも入れられます。{/if}
</p>

{#if rows.length === 0}
  <p class="empty">走行はまだありません。</p>
{:else}
  <!-- 区間とペナルティの列で幅が足りない画面では、表だけを横にスクロールさせる -->
  <div class="scroll">
    <table>
      <thead>
        <tr>
          <th>No.</th>
          <th>車番</th>
          <th>クラス</th>
          <th>エントリー名</th>
          <th>本目</th>
          <th>スタート</th>
          {#each segments as name, i (i)}
            <th class="num">{name}</th>
          {/each}
          <th class="num">タイム</th>
          <th>ペナルティ</th>
          <th class="num">結果</th>
          <th>状態</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as { run, heat } (run.id)}
          {@const entry = entryOf(snapshot, run.car)}
          <tr class={run.status.type}>
            <td class="num">{run.id}</td>
            <td class="car">{run.car == null ? '—' : carLabel(run.car)}</td>
            <td>{entry?.class ?? ''}</td>
            <td class="entry">{entry?.name ?? ''}</td>
            <td class="num">{heat ?? '—'}</td>
            <td class="num">{formatClock(run.start_time)}</td>
            {#each segments as _, i (i)}
              {@const time = segmentTime(run, i)}
              <td class="num">{time == null ? '' : formatTime(time)}</td>
            {/each}
            <td class="num">{total(run) == null ? '' : formatTime(total(run)!)}</td>
            <td>
              {#if operating}
                <PenaltyEditor session={session.id} {run} />
              {:else}
                {describePenalty(run.penalty)}
              {/if}
            </td>
            <td class="num result">{result(run)}</td>
            <td class:review={needsReview(run)}>
              {status(run)}
              {#each shownFlags(run) as flag, i (i)}
                <small>{describeFlag(flag)}</small>
              {/each}
            </td>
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
  .scroll {
    overflow-x: auto;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 0.375rem 0.5rem;
    border-bottom: 1px solid var(--line);
    text-align: left;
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
    max-width: 14rem;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .result {
    font-weight: bold;
  }
  tr.Off {
    color: var(--muted);
  }
  td.review {
    background: var(--warn-surface);
  }
  small {
    display: block;
    color: var(--muted);
  }
  .empty {
    color: var(--muted);
  }
</style>
