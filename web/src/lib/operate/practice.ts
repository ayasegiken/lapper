// 練習会の設定（自己登録、フルオート、本人の申告）を変えるときの共通の処理。

import { setPractice } from '../api'
import type { PracticeSettings } from '../bindings/PracticeSettings'
import type { Snapshot } from '../bindings/Snapshot'

/** 設定がまだ届いていないときの既定（サーバーの既定と同じ）。 */
export const NO_PRACTICE: PracticeSettings = {
  self_register: false,
  numbering: 'Auto',
  first_number: null,
  classes: [],
  full_auto: false,
  self_report: false,
}

/** 今の設定（届いている結果から）。 */
export function practiceOf(snapshot: Snapshot): PracticeSettings {
  return snapshot.practice?.settings ?? NO_PRACTICE
}

/** 今の設定の一部を変えて送る。ほかの項目は、届いている結果の値のまま。 */
export async function changePractice(
  session: number,
  snapshot: Snapshot,
  change: Partial<PracticeSettings>,
): Promise<void> {
  await setPractice(session, { ...practiceOf(snapshot), ...change })
}

/** エントリーリストに出てくるクラス（重なりなし、出てきた順）。 */
export function entryClasses(snapshot: Snapshot): string[] {
  return [...new Set(snapshot.entries.map((e) => e.class.trim()).filter((c) => c !== ''))]
}
