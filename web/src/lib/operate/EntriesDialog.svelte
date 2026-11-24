<!--
  エントリーリストの編集。表で 1 台ずつ足す・直す・並べ替えるほか、表計算から貼り付けた行や CSV ファイル、
  別のセッションのリストからまとめて入れる。「保存」でリスト全体を置き換える（並びがエントリー順になる）。
-->
<script lang="ts">
  import { fetchSessions, fetchSnapshot, putEntries } from '../api'
  import type { Entry } from '../bindings/Entry'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { decodeText, parseTable, readCar, readEntries } from '../entries'

  let {
    open = $bindable(),
    session,
    snapshot,
  }: { open: boolean; session: SessionInfo; snapshot: Snapshot } = $props()

  interface Row {
    key: number
    car: string
    name: string
    class: string
  }

  let dialog: HTMLDialogElement
  let rows = $state<Row[]>([])
  let dirty = $state(false)
  let saving = $state(false)
  let error = $state<string | null>(null)
  let pasted = $state('')
  let problems = $state<string[]>([])
  let others = $state<SessionInfo[]>([])
  let copyFrom = $state<number | null>(null)
  let nextKey = 0

  function toRow(entry: Entry): Row {
    return { key: nextKey++, car: String(entry.car), name: entry.name, class: entry.class }
  }

  $effect(() => {
    if (open && !dialog.open) {
      // 開くたびに、今のリストから始める
      rows = snapshot.entries.map(toRow)
      dirty = false
      error = null
      pasted = ''
      problems = []
      dialog.showModal()
      fetchSessions()
        .then((all) => (others = all.filter((s) => s.id !== session.id)))
        .catch(() => (others = []))
    }
    if (!open && dialog.open) dialog.close()
  })

  /** 行ごとの問題（車番が読めない、ほかの行と重なる）。 */
  let rowProblems = $derived.by(() => {
    const seen = new Map<number, number>()
    for (const row of rows) {
      const car = readCar(row.car)
      if (car !== null) seen.set(car, (seen.get(car) ?? 0) + 1)
    }
    return rows.map((row) => {
      const car = readCar(row.car)
      if (car === null) return '車番を入れてください'
      if ((seen.get(car) ?? 0) > 1) return '車番が重なっています'
      return null
    })
  })
  let valid = $derived(rowProblems.every((p) => p === null))

  function edited() {
    dirty = true
    error = null
  }

  function addRow() {
    rows.push({ key: nextKey++, car: '', name: '', class: '' })
    edited()
  }

  function moveRow(i: number, to: number) {
    const [row] = rows.splice(i, 1)
    rows.splice(to, 0, row)
    edited()
  }

  function removeRow(i: number) {
    rows.splice(i, 1)
    edited()
  }

  /** 読み取ったエントリーを、今の表に置き換えるか、後ろに足す。 */
  function load(entries: Entry[], replace: boolean) {
    if (entries.length === 0) return
    if (replace && rows.length > 0 && !confirm(`今の ${rows.length} 台を、読み取った ${entries.length} 台で置き換えますか？`)) {
      return
    }
    rows = [...(replace ? [] : rows), ...entries.map(toRow)]
    edited()
  }

  function loadText(text: string, replace: boolean) {
    const result = readEntries(parseTable(text))
    problems = result.problems
    load(result.entries, replace)
    if (result.entries.length > 0) pasted = ''
  }

  async function loadFile(event: Event & { currentTarget: HTMLInputElement }) {
    const input = event.currentTarget
    const file = input.files?.[0]
    input.value = ''
    if (!file) return
    loadText(decodeText(await file.arrayBuffer()), true)
  }

  async function copy() {
    if (copyFrom === null) return
    try {
      const other = await fetchSnapshot(copyFrom)
      problems = other.entries.length === 0 ? ['そのセッションにはエントリーリストがありません'] : []
      load(other.entries, true)
    } catch (e) {
      problems = [`読み込めませんでした（${e instanceof Error ? e.message : String(e)}）`]
    }
  }

  async function save() {
    if (!valid) return
    saving = true
    error = null
    try {
      await putEntries(
        session.id,
        rows.map((row) => ({ car: readCar(row.car)!, name: row.name, class: row.class })),
      )
      dirty = false
      open = false
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      saving = false
    }
  }

  function cancel(event: Event) {
    if (dirty && !confirm('保存していない変更を捨てて閉じますか？')) {
      event.preventDefault()
      return
    }
    open = false
  }
</script>

<dialog
  bind:this={dialog}
  oncancel={cancel}
  onclose={() => (open = false)}
  aria-labelledby="entries-title"
>
  <div class="top">
    <h2 id="entries-title">エントリーリストの編集</h2>
    <button type="button" onclick={cancel}>閉じる</button>
  </div>
  <p class="muted">
    並びがエントリー順になります（自動の列入れはこの順に入れます）。2 本目の順番を変えるときは、2 本目を始める前に書き換えてください。
  </p>

  <details class="bulk">
    <summary>まとめて入れる（貼り付け、CSV ファイル、別のセッション）</summary>
    <p class="muted">
      列は「車番、エントリー名、クラス」の順か、1 行目の見出し（車番 / エントリー名 / クラス）で決めます。
    </p>
    <textarea bind:value={pasted} rows="5" placeholder="表計算の表をコピーして、ここに貼り付けます" aria-label="貼り付け"></textarea>
    <div class="buttons">
      <button type="button" disabled={pasted.trim() === ''} onclick={() => loadText(pasted, true)}>置き換える</button>
      <button type="button" disabled={pasted.trim() === ''} onclick={() => loadText(pasted, false)}>後ろに足す</button>
      <label class="file">
        CSV ファイルを読む
        <input type="file" accept=".csv,.tsv,.txt,text/csv,text/plain" onchange={loadFile} />
      </label>
    </div>
    {#if others.length > 0}
      <div class="buttons">
        <select bind:value={copyFrom} aria-label="写すセッション">
          <option value={null}>セッションを選ぶ</option>
          {#each others as s (s.id)}
            <option value={s.id}>{s.id}. {s.name}</option>
          {/each}
        </select>
        <button type="button" disabled={copyFrom === null} onclick={copy}>このセッションのリストを写す</button>
      </div>
    {/if}
    {#if problems.length > 0}
      <ul class="problems">
        {#each problems as problem, i (i)}
          <li>{problem}</li>
        {/each}
      </ul>
    {/if}
  </details>

  <table>
    <thead>
      <tr>
        <th>順</th>
        <th>車番</th>
        <th>エントリー名</th>
        <th>クラス</th>
        <th><span class="visually-hidden">操作</span></th>
      </tr>
    </thead>
    <tbody>
      {#each rows as row, i (row.key)}
        <tr class:bad={rowProblems[i] !== null}>
          <td class="order">{i + 1}</td>
          <td>
            <input
              class="car"
              inputmode="numeric"
              bind:value={row.car}
              oninput={edited}
              aria-label="{i + 1} 番目の車番"
              aria-invalid={rowProblems[i] !== null}
              title={rowProblems[i] ?? ''}
            />
          </td>
          <td><input bind:value={row.name} oninput={edited} aria-label="{i + 1} 番目のエントリー名" /></td>
          <td><input class="class" bind:value={row.class} oninput={edited} aria-label="{i + 1} 番目のクラス" /></td>
          <td class="row-actions">
            <button type="button" aria-label="{i + 1} 番目を 1 つ上へ" disabled={i === 0} onclick={() => moveRow(i, i - 1)}
              >▲</button
            >
            <button
              type="button"
              aria-label="{i + 1} 番目を 1 つ下へ"
              disabled={i === rows.length - 1}
              onclick={() => moveRow(i, i + 1)}>▼</button
            >
            <button type="button" aria-label="{i + 1} 番目を消す" onclick={() => removeRow(i)}>×</button>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
  <button type="button" class="add" onclick={addRow}>行を足す</button>

  <div class="bottom">
    {#if !valid}
      <span class="warn">車番が空か重なっている行があります（赤い行）</span>
    {:else if error}
      <span class="warn" role="alert">保存できませんでした（{error}）</span>
    {:else}
      <span class="muted">{rows.length} 台</span>
    {/if}
    <button type="button" onclick={cancel}>やめる</button>
    <button type="button" class="save" disabled={!valid || saving || !dirty} onclick={save}>
      {saving ? '保存しています…' : '保存'}
    </button>
  </div>
</dialog>

<style>
  dialog {
    width: min(56rem, calc(100vw - 2rem));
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
  .top,
  .bottom {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  .top {
    justify-content: space-between;
  }
  .bottom {
    position: sticky;
    bottom: -1rem;
    justify-content: flex-end;
    margin: 0.75rem -1.25rem -1rem;
    padding: 0.75rem 1.25rem;
    border-top: 1px solid var(--line);
    background: var(--background);
  }
  .bottom > span {
    margin-right: auto;
  }
  h2 {
    margin: 0;
    font-size: 1.25rem;
  }
  button,
  select,
  input,
  textarea {
    font: inherit;
  }
  button,
  select,
  .file {
    min-height: 2.75rem;
  }
  .muted {
    margin: 0.5rem 0;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .warn {
    color: var(--warn);
    font-size: 0.875rem;
  }
  .bulk {
    margin: 0.5rem 0 0.75rem;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
  }
  .bulk summary {
    min-height: 2rem;
    cursor: pointer;
  }
  textarea {
    box-sizing: border-box;
    width: 100%;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin-top: 0.5rem;
  }
  .file {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    font-size: 0.875rem;
  }
  .problems {
    margin: 0.5rem 0 0;
    color: var(--warn);
    font-size: 0.875rem;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th {
    text-align: left;
    font-size: 0.75rem;
    font-weight: normal;
    color: var(--muted);
  }
  td {
    padding: 0.125rem 0.25rem;
  }
  td input {
    box-sizing: border-box;
    width: 100%;
    min-height: 2.5rem;
  }
  input.car {
    width: 5rem;
  }
  input.class {
    width: 6rem;
  }
  .order {
    text-align: right;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  tr.bad input.car {
    outline: 2px solid var(--warn);
  }
  .row-actions {
    white-space: nowrap;
  }
  .row-actions button {
    min-width: 2.75rem;
  }
  .add {
    margin-top: 0.5rem;
  }
  .save {
    font-weight: bold;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
