// 運営の画面の列の配置。端末ごとに（そのブラウザーの localStorage に）覚える。

/** 列に置けるもの。 */
export const panels = {
  course: 'コース上の車',
  queue: '出走待ち',
  entries: 'エントリーリスト',
  recent: '最近ゴールした車',
  'times-compact': 'タイム表（縮小版）',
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

/** ひな形。最初のものが既定。 */
export const templates: { name: string; layout: Layout }[] = [
  {
    name: '標準',
    layout: {
      columns: [
        { panels: ['queue', 'entries'], width: 1 },
        { panels: ['course', 'recent'], width: 1 },
        { panels: ['times-compact'], width: 1 },
      ],
    },
  },
  {
    name: '計時担当',
    layout: {
      columns: [
        { panels: ['course', 'recent'], width: 3 },
        { panels: ['passages'], width: 2 },
        { panels: ['times-compact'], width: 2 },
      ],
    },
  },
  {
    name: '列の担当',
    layout: {
      columns: [
        { panels: ['entries'], width: 3 },
        { panels: ['queue', 'course'], width: 2 },
      ],
    },
  },
  {
    name: 'タイム表を広く',
    layout: {
      columns: [
        { panels: ['course', 'queue'], width: 1 },
        { panels: ['times'], width: 2 },
      ],
    },
  },
]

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
  return copy(templates[0].layout)
}

class LayoutStore {
  current = $state<Layout>(load())

  apply(layout: Layout) {
    this.current = copy(layout)
    this.save()
  }

  /** 列の数を変える。足す列には、まだどの列にも出していないものを置く。 */
  setColumnCount(count: number) {
    const columns = this.current.columns.slice(0, count)
    while (columns.length < count) {
      const used = new Set(columns.flatMap((c) => c.panels))
      const unused = (Object.keys(panels) as PanelId[]).find((p) => !used.has(p)) ?? 'times-compact'
      columns.push({ panels: [unused], width: 1 })
    }
    this.current.columns = columns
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

export const layout = new LayoutStore()
