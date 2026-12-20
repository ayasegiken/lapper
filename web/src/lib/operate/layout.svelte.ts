// 運営の画面の列の配置。端末ごとに（そのブラウザーの localStorage に）覚える。

/** 列に置けるもの。 */
export const panels = {
  course: 'コース上の車',
  queue: '出走待ち',
  entries: 'エントリーリスト',
  recent: '最近ゴールした車',
  'times-compact': 'タイム表（縮小版）',
  standings: '順位',
  times: 'タイム表（全部の列）',
  passages: '通過記録',
} as const

export type PanelId = keyof typeof panels

export interface Column {
  /** 上から順に出すもの（1 つか 2 つ）。 */
  panels: PanelId[]
  /** 幅の比（1〜3）。 */
  width: number
}

export interface Layout {
  columns: Column[]
}

export const MAX_COLUMNS = 4
export const MAX_PANELS = 2
export const MAX_WIDTH = 3

/** 初期の配置（「初期の配置に戻す」で戻る）。 */
export const DEFAULT_LAYOUT: Layout = {
  columns: [
    { panels: ['queue', 'entries'], width: 1 },
    { panels: ['course', 'recent'], width: 1 },
    { panels: ['times-compact'], width: 1 },
  ],
}

const KEY = 'lapper.layout'

function copy(layout: Layout): Layout {
  return { columns: layout.columns.map((c) => ({ panels: [...c.panels], width: c.width })) }
}

/** 保存されていた配置を確かめる（壊れていたり、知らないものがあれば `null`）。 */
function parse(text: string | null): Layout | null {
  if (text === null) return null
  try {
    const value = JSON.parse(text)
    const columns: unknown = value?.columns
    if (!Array.isArray(columns) || columns.length < 1 || columns.length > MAX_COLUMNS) return null
    const valid = columns.every(
      (c) =>
        Array.isArray(c?.panels) &&
        c.panels.length >= 1 &&
        c.panels.length <= MAX_PANELS &&
        c.panels.every((p: unknown) => typeof p === 'string' && p in panels) &&
        Number.isInteger(c.width) &&
        c.width >= 1 &&
        c.width <= MAX_WIDTH,
    )
    return valid ? copy(value) : null
  } catch {
    return null
  }
}

function load(): Layout {
  try {
    const saved = parse(localStorage.getItem(KEY))
    if (saved) return saved
  } catch {
    // 読めなくても、既定の配置で使える
  }
  return copy(DEFAULT_LAYOUT)
}

class LayoutStore {
  current = $state<Layout>(load())

  reset() {
    this.current = copy(DEFAULT_LAYOUT)
    this.save()
  }

  /** 列の数を変える。足す列には、まだどの列にも出していないものを置く。 */
  setColumnCount(count: number) {
    const columns = this.current.columns.slice(0, count)
    while (columns.length < count) {
      columns.push({ panels: [unusedPanel(columns)], width: 1 })
    }
    this.current.columns = columns
    this.save()
  }

  /** 列の行の数（1 か 2）を変える。2 行にするときは、下の行にまだどの列にも出していないものを置く。 */
  setRowCount(column: number, rows: number) {
    const target = this.current.columns[column]
    if (!target) return
    if (rows <= 1) {
      target.panels.splice(1)
    } else if (target.panels.length < 2) {
      target.panels.push(unusedPanel(this.current.columns, target.panels[0]))
    }
    this.save()
  }

  save() {
    try {
      localStorage.setItem(KEY, JSON.stringify(this.current))
    } catch {
      // 保存できなくても、このページの中では使える
    }
  }
}

/** まだどの列にも出していないもの（すべて出していれば、`not` 以外のもの）。 */
function unusedPanel(columns: Column[], not?: PanelId): PanelId {
  const ids = Object.keys(panels) as PanelId[]
  const used = new Set(columns.flatMap((c) => c.panels))
  return ids.find((p) => !used.has(p)) ?? ids.find((p) => p !== not) ?? ids[0]!
}

export const layout = new LayoutStore()
