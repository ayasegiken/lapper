// サーバーが断った理由（英語）を、画面に出す日本語にする。知らない理由は、そのまま出す。

const MESSAGES: [RegExp, (...groups: string[]) => string][] = [
  [
    /^conflict: cars stopped by the suspension have not been requeued or reported off: (.+)$/,
    (cars) => `中断で止まった車（${cars}）の再出走の処理が終わっていないので、再開できません`,
  ],
  [
    /^conflict: timing is running in session (\d+); suspend it first$/,
    (id) => `セッション ${id} で計測している（中断していない）ので、切り替えも終わりもできません。先に中断してください`,
  ],
  [/^not found$/, () => 'セッションが見つかりません'],
  [/session name is empty/, () => 'セッションの名前を入れてください'],
  [/car number "(.*)" is entered twice/, (number) => `#${number} がエントリーリストに 2 回あります`],
  [/car number is empty/, () => '車番が空です'],
  [/car number "(.*)" is longer than (\d+) characters/, (number, max) => `車番「${number}」が ${max} 文字を超えています`],
  [/car number "(.*)" has a control character/, (number) => `車番「${number}」に使えない文字があります`],
  [/too many car numbers/, () => 'このセッションで使った車番が多すぎます'],
  [/car (\d+) is entered twice/, (car) => `#${car} がエントリーリストに 2 回あります`],
  [/car (\d+) is not an entry/, (car) => `#${car} はエントリーリストにありません`],
  [/too many entries: (\d+) \(at most (\d+)\)/, (count, max) => `エントリーが多すぎます（${count} 台。${max} 台まで）`],
  [
    /name or class of car number "(.*)" is longer than (\d+) characters/,
    (number, max) => `#${number} のエントリー名かクラスが ${max} 文字を超えています`,
  ],
  [
    /name or class of car (\d+) is longer than (\d+) characters/,
    (car, max) => `#${car} のエントリー名かクラスが ${max} 文字を超えています`,
  ],
  [/depth must be 1 to (\d+)/, (max) => `列に保つ台数は 1〜${max} 台です`],
]

/** サーバーの断った理由の、画面での説明。 */
export function describeError(message: string): string {
  const text = message.trim()
  for (const [pattern, describe] of MESSAGES) {
    const match = pattern.exec(text)
    if (match) return describe(...match.slice(1))
  }
  return text
}
