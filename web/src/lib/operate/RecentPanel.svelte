<!-- 最近ゴールした車（ゴールの後にペナルティを入れる用）と、コースアウトを報告済みの車（報告の取り消し用）。 -->
<script lang="ts">
  import type { Run } from '../bindings/Run'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { positionName } from '../format'
  import { outbox } from '../outbox.svelte'
  import EntryName from '../EntryName.svelte'
  import PenaltyEditor from '../PenaltyEditor.svelte'
  import { carName, lastPosition, resultText } from '../run'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  /** 表示する件数。 */
  const COUNT = 5

  let positions = $derived(session.config.course.length)
  let finished = $derived(
    snapshot.outcome.runs
      .filter((r) => r.status.type === 'Finished')
      .toReversed()
      .slice(0, COUNT),
  )
  let reported = $derived(
    snapshot.outcome.runs
      .filter((r) => r.status.type === 'Off' && r.status.cause.type === 'Reported')
      .toReversed()
      .slice(0, COUNT),
  )

  function cancelReport(run: Run) {
    outbox.send(session.id, [{ event: { type: 'CancelReport', run: run.id } }])
  }
</script>

{#if finished.length === 0}
  <p class="empty">ゴールした車はまだありません。</p>
{:else}
  <ul>
    {#each finished as run (run.id)}
      <li>
        <span class="car">{carName(run)}</span>
        <EntryName {snapshot} car={run.car} />
        <span class="result">{resultText(run)}</span>
        <PenaltyEditor session={session.id} {run} />
      </li>
    {/each}
  </ul>
{/if}

{#if reported.length > 0}
  <h3>コースアウトを報告済み</h3>
  <ul>
    {#each reported as run (run.id)}
      <li>
        <span class="car">{carName(run)}</span>
        <EntryName {snapshot} car={run.car} />
        <span class="where">{positionName(lastPosition(run), positions)}の後</span>
        <button type="button" onclick={() => cancelReport(run)}>報告を取り消す</button>
      </li>
    {/each}
  </ul>
{/if}

<style>
  h3 {
    margin: 1rem 0 0.25rem;
    font-size: 0.875rem;
    color: var(--muted);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.75rem;
    padding: 0.375rem 0;
    border-bottom: 1px solid var(--line);
  }
  .car {
    min-width: 3rem;
    font-size: 1.25rem;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .result {
    flex: 1;
    font-weight: bold;
    font-variant-numeric: tabular-nums;
  }
  .where {
    flex: 1;
    color: var(--muted);
  }
  li :global(button) {
    min-height: 2.75rem;
  }
  .empty {
    color: var(--muted);
  }
</style>
