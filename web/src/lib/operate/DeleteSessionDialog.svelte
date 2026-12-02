<!--
  セッションを消す前に確かめる画面（設定のセッションの一覧の「削除」から開く）。
  - 何を消すか（名前、作った日、走行の本数、エントリーの台数）と、元に戻せないことを出す。
  - 消す前に書き出せるよう「書き出す」を置く（書き出したファイルを読み込めば元に戻せる）。
  - 開いているセッションは消せない（一覧はどれも開いていないときだけ出すが、サーバーも断る）。
-->
<script lang="ts">
  import { deleteSession, fetchSnapshot } from '../api'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import { saveSessionFile } from './sessionFile'

  let { onDeleted }: { onDeleted: (session: SessionInfo) => void } = $props()

  let dialog: HTMLDialogElement
  let session = $state<SessionInfo | null>(null)
  /** 走行の本数とエントリーの台数（読み込めなければ `null`）。 */
  let counts = $state<{ runs: number; entries: number } | null>(null)
  let error = $state<string | null>(null)
  let busy = $state(false)

  /** セッション `s` を消すか確かめる画面を開く。 */
  export async function open(s: SessionInfo) {
    session = s
    counts = null
    error = null
    busy = false
    dialog.showModal()
    try {
      const snapshot = await fetchSnapshot(s.id)
      if (session?.id === s.id) counts = { runs: snapshot.outcome.runs.length, entries: snapshot.entries.length }
    } catch {
      // 数が分からなくても消せる
    }
  }

  function created(s: SessionInfo): string {
    return new Date(s.created_at).toLocaleString('ja-JP', {
      year: 'numeric',
      month: 'numeric',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
    })
  }

  async function exportFile() {
    if (!session) return
    busy = true
    await saveSessionFile(session)
    busy = false
  }

  async function remove() {
    if (!session) return
    error = null
    busy = true
    try {
      await deleteSession(session.id)
      dialog.close()
      onDeleted(session)
    } catch (e) {
      error = `消せませんでした（${e instanceof Error ? e.message : String(e)}）`
    } finally {
      busy = false
    }
  }
</script>

<dialog bind:this={dialog} aria-labelledby="delete-session-title">
  <h2 id="delete-session-title">セッションを削除</h2>
  {#if session}
    <p class="name"><strong>{session.id}. {session.name}</strong></p>
    <ul class="facts">
      <li>作った日時: {created(session)}</li>
      <li>
        {counts === null ? '走行とエントリーの数を読み込んでいます…' : `走行 ${counts.runs} 本、エントリー ${counts.entries} 台`}
      </li>
    </ul>
    <p class="warn">
      記録（通過記録、タイム、ペナルティ）、エントリーリスト、出走待ちの列をすべて消します。<strong>元に戻せません。</strong>
    </p>
    <p class="muted">
      取っておく場合は、先に「書き出す」で保存してください。書き出したファイルを読み込めば、新しいセッションとして元に戻せます。
    </p>
    {#if error}<p class="warn" role="alert">{error}</p>{/if}
    <div class="actions">
      <button type="button" disabled={busy} onclick={exportFile}>書き出す</button>
      <span class="space"></span>
      <button type="button" disabled={busy} onclick={() => dialog.close()}>やめる</button>
      <button type="button" class="danger" disabled={busy} onclick={remove}>削除する</button>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: min(30rem, calc(100vw - 2rem));
    max-height: calc(100dvh - 2rem);
    padding: 1rem 1.25rem;
    border: 1px solid var(--line);
    border-radius: 0.75rem;
    color: var(--text);
    background: var(--background);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.4);
  }
  h2 {
    margin: 0 0 0.75rem;
    font-size: 1.25rem;
  }
  .name {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .facts {
    margin: 0.25rem 0 0.75rem;
    padding-left: 1.25rem;
    font-variant-numeric: tabular-nums;
  }
  .warn {
    margin: 0 0 0.5rem;
    color: var(--warn);
  }
  .muted {
    margin: 0 0 0.75rem;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .space {
    flex: 1;
  }
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .danger {
    font-weight: bold;
    color: var(--warn);
  }
</style>
