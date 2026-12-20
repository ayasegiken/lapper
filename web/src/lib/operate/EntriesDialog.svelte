<!--
  エントリーリストの編集。表で 1 台ずつ足す・直す・並べ替える。「まとめて入力」では、入れ方（CSV の貼り付け、
  CSV ファイルのアップロード、過去のセッションからのコピー）を選んでから、その入れ方だけの画面に切り替える。
  読み取った結果を確かめて、今の表と置き換えるか後ろに足す。「保存」でリスト全体を置き換える（並びがエントリー順になる）。
  開いたときのリストを `before` に付けて保存する。開いている間にほかの端末が保存したら、そう出す（「読み直す」でその内容から
  始め直せる）。そのまま保存するときは、ほかの端末の変更を捨てることを確かめる。確かめる前に保存されたら、サーバーが断る。
  練習会で参加者が自己登録した車のように、リストの最後に足されただけなら、それをこの表の最後に足せる（この表の変更は残る）。
-->
<script lang="ts">
  import { fetchSessions, fetchSnapshot, putEntries } from '../api'
  import type { Entry } from '../bindings/Entry'
  import type { EntryInput } from '../bindings/EntryInput'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { normalizeNumber, numberProblem } from '../car.svelte'
  import { decodeText, downloadTemplate, inputsOf, parseTable, readEntries } from '../entries'

  let {
    open = $bindable(),
    unsaved = $bindable(false),
    session,
    snapshot,
  }: {
    open: boolean
    /** 保存していない変更（表の変更と、まとめて入力で読み取って表に入れていないもの）があるか。 */
    unsaved?: boolean
    session: SessionInfo
    snapshot: Snapshot
  } = $props()

  interface Row {
    key: number
    car: string
    name: string
    class: string
  }

  /** 表（ふだん）、まとめて入力の入れ方を選ぶ画面、入れ方ごとの画面。 */
  type View = 'table' | 'choose' | 'paste' | 'file' | 'copy'

  const METHODS: { view: View; label: string; note: string }[] = [
    { view: 'paste', label: 'CSV を貼り付け', note: '表計算（Excel、Google スプレッドシートなど）の表をコピーして貼り付けます。' },
    { view: 'file', label: 'CSV ファイルをアップロード', note: 'CSV ファイルを選んで読み込みます。' },
    { view: 'copy', label: '過去のセッションからコピー', note: '前に使ったセッションのエントリーリストを写します。' },
  ]

  let dialog: HTMLDialogElement
  let view = $state<View>('table')
  let rows = $state<Row[]>([])
  let dirty = $state(false)
  let saving = $state(false)
  let error = $state<string | null>(null)
  let pasted = $state('')
  let fileName = $state<string | null>(null)
  /** まとめて入力で読み取ったもの（まだ表に入れていない）。 */
  let read = $state<{ entries: EntryInput[]; problems: string[] } | null>(null)
  let others = $state<SessionInfo[]>([])
  let copyFrom = $state<number | null>(null)
  let nextKey = 0
  /** 開いたとき（読み直したとき）のリスト。保存するときに、これを見ていたとサーバーに伝える。 */
  let seen = $state.raw<Entry[]>([])
  /** 開いている間に、ほかの端末がエントリーリストを保存したか。 */
  let changed = $derived(JSON.stringify(snapshot.entries) !== JSON.stringify(seen))
  /**
   * 開いている間の変化が、リストの最後に車が足されただけ（参加者の自己登録など）なら、足された車（この表に足せる）。
   * ほかの変化（ほかの端末の保存）が混ざっていれば `null`。
   */
  let appended = $derived.by(() => {
    const now = snapshot.entries
    if (now.length <= seen.length || JSON.stringify(now.slice(0, seen.length)) !== JSON.stringify(seen)) return null
    return inputsOf({ ...snapshot, entries: now.slice(seen.length) })
  })

  function toRow(entry: EntryInput): Row {
    return { key: nextKey++, car: entry.number, name: entry.name, class: entry.class }
  }

  $effect(() => {
    if (open && !dialog.open) {
      // 開くたびに、今のリストから始める
      rows = inputsOf(snapshot).map(toRow)
      seen = snapshot.entries
      view = 'table'
      dirty = false
      error = null
      dialog.showModal()
      fetchSessions()
        .then((all) => (others = all.filter((s) => s.id !== session.id)))
        .catch(() => (others = []))
    }
    if (!open && dialog.open) dialog.close()
  })

  /** 行ごとの問題（車番がない・長すぎる、ほかの行と重なる）。車番は全角の英数字を半角にして比べる。 */
  let rowProblems = $derived.by(() => {
    const numbers = rows.map((row) => normalizeNumber(row.car))
    const seen = new Map<string, number>()
    for (const number of numbers) seen.set(number, (seen.get(number) ?? 0) + 1)
    return numbers.map((number) => {
      if (number === '') return '車番を入れてください'
      const problem = numberProblem(number)
      if (problem) return problem
      if ((seen.get(number) ?? 0) > 1) return '車番が重なっています'
      return null
    })
  })
  let valid = $derived(rowProblems.every((p) => p === null))

  $effect(() => {
    unsaved = dirty || pasted !== '' || read !== null
  })

  function edited() {
    dirty = true
    error = null
  }

  function addRow() {
    rows.push({ key: nextKey++, car: '', name: '', class: '' })
    edited()
    // 足した行の車番の欄に移る
    requestAnimationFrame(() => dialog.querySelector<HTMLInputElement>('tbody tr:last-child input.car')?.focus())
  }

  function moveRow(i: number, to: number) {
    const [row] = rows.splice(i, 1)
    if (!row) return
    rows.splice(to, 0, row)
    edited()
  }

  function removeRow(i: number) {
    rows.splice(i, 1)
    edited()
  }

  /** まとめて入力の画面に移る（前に読み取ったものは捨てる）。 */
  function go(next: View) {
    view = next
    read = null
    pasted = ''
    fileName = null
  }

  /** 読み取ったエントリーを、今の表と置き換えるか、後ろに足して、表に戻る。 */
  function apply(replace: boolean) {
    if (!read || read.entries.length === 0) return
    rows = [...(replace ? [] : rows), ...read.entries.map(toRow)]
    edited()
    go('table')
  }

  function readText(text: string) {
    read = readEntries(parseTable(text))
  }

  async function readFile(event: Event & { currentTarget: HTMLInputElement }) {
    const input = event.currentTarget
    const file = input.files?.[0]
    input.value = ''
    if (!file) return
    fileName = file.name
    readText(decodeText(await file.arrayBuffer()))
  }

  async function readSession() {
    if (copyFrom === null) return
    try {
      const other = await fetchSnapshot(copyFrom)
      read = {
        entries: inputsOf(other),
        problems: other.entries.length === 0 ? ['そのセッションにはエントリーリストがありません'] : [],
      }
    } catch (e) {
      read = { entries: [], problems: [`読み込めませんでした（${e instanceof Error ? e.message : String(e)}）`] }
    }
  }

  /** 足された車を、この表の最後に足す（この表の変更はそのまま。同じ車番の行がもうあれば足さない）。 */
  function addAppended() {
    if (!appended) return
    const have = new Set(rows.map((row) => normalizeNumber(row.car)))
    rows = [...rows, ...appended.filter((e) => !have.has(e.number)).map(toRow)]
    seen = snapshot.entries
    dirty = true
  }

  /** ほかの端末が保存したリストから始め直す（この表の変更は捨てる）。 */
  function reload() {
    if (dirty && !confirm('この表の変更を捨てて、今のエントリーリストから始め直しますか？')) return
    rows = inputsOf(snapshot).map(toRow)
    seen = snapshot.entries
    dirty = false
    error = null
  }

  async function save() {
    if (!valid) return
    // ほかの端末の変更を見たうえで上書きするなら、今のリストを見ていたことにする（その後にまた保存されたら、サーバーが断る）
    const before = changed ? snapshot.entries : seen
    if (
      changed &&
      !confirm(
        appended
          ? `足された車（${appended.map((e) => e.number).join('、')}）をエントリーリストから外して、この表で置き換えますか？`
          : 'ほかの端末か参加者の登録で変わったエントリーリストを捨てて、この表で置き換えますか？',
      )
    )
      return
    saving = true
    error = null
    try {
      await putEntries(
        session.id,
        rows.map((row) => ({ number: normalizeNumber(row.car), name: row.name, class: row.class })),
        before,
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
    // まとめて入力の画面では、閉じずに 1 つ前の画面に戻る
    if (view !== 'table') {
      event.preventDefault()
      go(view === 'choose' ? 'table' : 'choose')
      return
    }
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
  {#if view === 'table'}
    <div class="top">
      <h2 id="entries-title">エントリーリストの編集</h2>
      <button type="button" onclick={cancel}>閉じる</button>
    </div>
    <div class="intro">
      <p class="muted">
        並びがエントリー順になります（自動の列入れはこの順に入れます）。2 本目の順番を変えるときは、2 本目を始める前に書き換えてください。
      </p>
      <button type="button" onclick={() => go('choose')}>まとめて入力</button>
    </div>

    {#if changed && appended}
      <div class="changed" role="alert">
        <p>
          開いている間に、参加者の登録などで {appended.map((e) => e.number).join('、')} が足されました。この表の最後に足してから保存してください（足さずに保存すると、その車はエントリーリストから外れます）。
        </p>
        <button type="button" onclick={addAppended}>この表に足す</button>
        <button type="button" onclick={reload}>今のリストを読み直す</button>
      </div>
    {:else if changed}
      <div class="changed" role="alert">
        <p>
          開いている間に、ほかの端末か参加者の登録で、エントリーリストが変わりました。このまま保存すると、その変更を捨てて、この表で置き換えます。
        </p>
        <button type="button" onclick={reload}>今のリストを読み直す</button>
      </div>
    {/if}

    {#if rows.length > 0}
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
                  autocomplete="off"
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
                <button
                  type="button"
                  aria-label="{i + 1} 番目を 1 つ上へ"
                  disabled={i === 0}
                  onclick={() => moveRow(i, i - 1)}>▲</button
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
    {:else}
      <p class="empty">まだエントラントがいません。「エントラント追加」で 1 台ずつ入れるか、「まとめて入力」で入れてください。</p>
    {/if}
    <button type="button" class="add" onclick={addRow}>エントラント追加</button>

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
  {:else}
    <div class="top">
      <h2 id="entries-title">
        まとめて入力{#if view !== 'choose'}: {METHODS.find((m) => m.view === view)?.label}{/if}
      </h2>
      <button type="button" onclick={() => go(view === 'choose' ? 'table' : 'choose')}>戻る</button>
    </div>

    {#if view === 'choose'}
      <p class="muted">入れ方を選んでください。</p>
      <div class="methods">
        {#each METHODS as method (method.view)}
          {@const none = method.view === 'copy' && others.length === 0}
          <button type="button" class="method" disabled={none} onclick={() => go(method.view)}>
            <strong>{method.label}</strong>
            <span>{none ? 'ほかのセッションがありません。' : method.note}</span>
          </button>
        {/each}
      </div>
      <div class="template">
        <button type="button" onclick={downloadTemplate}>CSV テンプレートをダウンロード</button>
        <span class="muted">「車番、エントリー名、クラス」の見出しだけの CSV です。Excel などで開いて書き込めます。</span>
      </div>
    {:else if view === 'paste'}
      <p class="muted">
        列は「車番、エントリー名、クラス」の順か、1 行目の見出し（車番 / エントリー名 / クラス）で決めます。区切りはタブ（表計算からのコピー）かカンマです。
      </p>
      <textarea
        bind:value={pasted}
        rows="8"
        placeholder="表計算の表をコピーして、ここに貼り付けます"
        aria-label="貼り付け"
        oninput={() => (read = null)}
      ></textarea>
      <div class="buttons">
        <button type="button" class="primary" disabled={pasted.trim() === ''} onclick={() => readText(pasted)}>読み取る</button>
      </div>
    {:else if view === 'file'}
      <p class="muted">
        列は「車番、エントリー名、クラス」の順か、1 行目の見出しで決めます。文字コードは UTF-8 か Shift_JIS です。
      </p>
      <div class="buttons">
        <label class="file">
          <span>ファイルを選ぶ</span>
          <input type="file" accept=".csv,.tsv,.txt,text/csv,text/plain" onchange={readFile} />
        </label>
        {#if fileName}<span>{fileName}</span>{/if}
      </div>
      <div class="template">
        <button type="button" onclick={downloadTemplate}>CSV テンプレートをダウンロード</button>
      </div>
    {:else if view === 'copy'}
      <div class="buttons">
        <select bind:value={copyFrom} aria-label="コピーするセッション" onchange={() => (read = null)}>
          <option value={null}>セッションを選ぶ</option>
          {#each others as s (s.id)}
            <option value={s.id}>{s.id}. {s.name}</option>
          {/each}
        </select>
        <button type="button" class="primary" disabled={copyFrom === null} onclick={readSession}>読み込む</button>
      </div>
    {/if}

    {#if read}
      <section class="result" aria-label="読み取った結果">
        {#if read.entries.length > 0}
          <p><strong>{read.entries.length} 台</strong>を読み取りました。</p>
        {/if}
        {#if read.problems.length > 0}
          <ul class="problems">
            {#each read.problems as problem, i (i)}
              <li>{problem}</li>
            {/each}
          </ul>
        {/if}
        {#if read.entries.length > 0}
          <div class="preview">
            <table>
              <thead>
                <tr><th>車番</th><th>エントリー名</th><th>クラス</th></tr>
              </thead>
              <tbody>
                {#each read.entries as entry, i (i)}
                  <tr><td>{entry.number}</td><td>{entry.name}</td><td>{entry.class}</td></tr>
                {/each}
              </tbody>
            </table>
          </div>
          <div class="buttons">
            {#if rows.length === 0}
              <button type="button" class="primary" onclick={() => apply(true)}>リストに入れる</button>
            {:else}
              <button type="button" class="primary" onclick={() => apply(true)}>今の {rows.length} 台と置き換える</button>
              <button type="button" onclick={() => apply(false)}>今の {rows.length} 台の後ろに足す</button>
            {/if}
          </div>
          <p class="muted">入れた後に表で確かめて、「保存」を押すとエントリーリストが変わります。</p>
        {/if}
      </section>
    {/if}
  {/if}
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
  .changed {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.75rem;
    margin: 0 0 0.75rem;
    padding: 0.5rem 0.75rem;
    border-radius: 0.5rem;
    color: var(--warn);
    background: var(--warn-surface);
  }
  .changed p {
    flex: 1;
    min-width: 14rem;
    margin: 0;
  }
  .changed button {
    min-height: 2.75rem;
  }
  .warn {
    color: var(--warn);
    font-size: 0.875rem;
  }
  .intro {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  .intro button {
    flex: none;
  }
  .empty {
    margin: 1rem 0;
    color: var(--muted);
  }
  .methods {
    display: grid;
    gap: 0.5rem;
  }
  .method {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.125rem;
    padding: 0.75rem 1rem;
    text-align: left;
  }
  .method span {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .template {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.75rem;
    margin-top: 1rem;
  }
  .template .muted {
    margin: 0;
  }
  .primary {
    font-weight: bold;
  }
  .result {
    margin-top: 1rem;
    padding-top: 0.5rem;
    border-top: 1px solid var(--line);
  }
  .result p {
    margin: 0.25rem 0;
  }
  .preview {
    max-height: 16rem;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 0.375rem;
  }
  .preview td {
    padding: 0.125rem 0.5rem;
    border-bottom: 1px solid var(--line);
  }
  .preview th {
    padding: 0.125rem 0.5rem;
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
  /* ファイルの選択は、標準の見た目の代わりにボタンの形で出す */
  .file {
    position: relative;
    display: inline-flex;
    align-items: center;
    padding: 0 1rem;
    border: 1px solid var(--line);
    border-radius: 0.375rem;
    font-weight: bold;
    background: var(--surface);
    cursor: pointer;
  }
  .file input {
    position: absolute;
    inset: 0;
    opacity: 0;
    cursor: pointer;
  }
  .file:focus-within {
    outline: 2px solid var(--focus);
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
