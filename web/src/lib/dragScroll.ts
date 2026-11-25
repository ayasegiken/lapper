// 取っ手をつかんで動かしている間の、欄の自動のスクロール（出走待ちの列と、エントリーリストの「ここから」の棒で使う）。

/** 欄の上下の端からこの距離（ピクセル）に指が入ると、自動でスクロールする。 */
const EDGE = 48
/** 自動のスクロールの最大の速さ（ピクセル毎秒）。指が欄の端にあるとき。 */
const MAX_SPEED = 800

/** いちばん近い、縦にスクロールできる祖先（なければページ）。 */
export function scrollParent(element: HTMLElement): HTMLElement {
  for (let e = element.parentElement; e; e = e.parentElement) {
    const overflow = getComputedStyle(e).overflowY
    if ((overflow === 'auto' || overflow === 'scroll') && e.scrollHeight > e.clientHeight) return e
  }
  return (document.scrollingElement as HTMLElement | null) ?? document.documentElement
}

/**
 * 指が `scroller` の上下の端の近くにある間、`scroller` をスクロールする（欄の外の位置へ動かせるように）。
 * `pointerY` は指の今の縦の位置、`onScroll` はスクロールしたときに呼ぶ。返した関数を呼ぶと止まる。
 */
export function edgeScroll(scroller: HTMLElement, pointerY: () => number, onScroll: () => void): () => void {
  let stopped = false
  let last = performance.now()
  const frame = (now: number) => {
    if (stopped) return
    const clientY = pointerY()
    const page = scroller === document.scrollingElement
    const rect = page ? { top: 0, bottom: window.innerHeight } : scroller.getBoundingClientRect()
    // 端に近いほど速く（端から EDGE の位置で 0、端で最大）。描画の間隔によらないよう、経過時間をかける
    let depth = 0
    if (clientY < rect.top + EDGE) depth = -(rect.top + EDGE - clientY) / EDGE
    else if (clientY > rect.bottom - EDGE) depth = (clientY - (rect.bottom - EDGE)) / EDGE
    depth = Math.max(-1, Math.min(1, depth))
    const step = Math.round((depth * MAX_SPEED * Math.min(now - last, 100)) / 1000)
    last = now
    if (step !== 0) {
      scroller.scrollTop += step
      onScroll()
    }
    requestAnimationFrame(frame)
  }
  requestAnimationFrame(frame)
  return () => {
    stopped = true
  }
}
