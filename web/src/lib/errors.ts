// サーバーが断った理由（英語）を、画面に出す日本語にする。知らない理由は、そのまま出す。

const MESSAGES: [RegExp, (...groups: string[]) => string][] = [
  [/^relay: the venue is not connected$/, () => '会場とつながっていません。少し待ってから、もう一度押してください'],
  [/^relay: the venue did not answer$/, () => '会場から返事がありません。少し待ってから、もう一度押してください'],
  [/^relay: too many requests$/, () => '短い間に送りすぎました。少し待ってから、もう一度押してください'],
  [/^relay: not available through the relay$/, () => 'インターネットの中継からはできません'],
  [/the Cloudflare token looks wrong/, () => 'トークンの形が違います（コピーしたときに欠けていないか確かめてください）'],
  [/Cloudflare refused the token: (.+)$/, (why) => `Cloudflare がトークンを受け付けませんでした（${why}）`],
  [/the Cloudflare token cannot see any account/, () => 'このトークンで使えるアカウントがありません'],
  [/^upstream: cannot reach Cloudflare: (.+)$/, (why) => `Cloudflare につながりません。このサーバーがインターネットにつながっているか確かめてください（${why}）`],
  [/^upstream: Cloudflare: (.+)$/, (why) => `Cloudflare が断りました（${why}）`],
  [/^upstream: (.+)$/, (why) => `Cloudflare とのやり取りがうまくいきませんでした（${why}）`],
  [/no Cloudflare token/, () => '先に Cloudflare の API トークンを入れてください'],
  [/the relay is not deployed/, () => '先に中継を置いてください'],
  [/the relay is being deployed/, () => 'ほかの端末が中継を置いています。終わってからもう一度押してください'],
  [/the relay program is not built|the web pages are not built/, () => '画面のファイルがないので置けません（web/ で pnpm build をしてください）'],
  [/the Wi-Fi guide must be at most (\d+) characters/, (max) => `Wi-Fi の案内は、それぞれ ${max} 文字までです`],
  [/the LAN URL must start with http:\/\//, () => '会場の Wi-Fi での住所は http:// で始まる形で入れてください'],
  [
    /^conflict: cars stopped by the suspension have not been requeued or reported off: (.+)$/,
    (cars) => `中断で止まった車（${cars}）の再出走の処理が終わっていません`,
  ],
  [/^conflict: cars are still on course: (.+)$/, (cars) => `コース上に車がいます（${cars}）`],
  [/session (\d+) is open; close it first/, (id) => `セッション ${id} を開いています。先に閉じてください`],
  [/session (\d+) is open; it cannot be hidden/, () => '開いているセッションは隠せません'],
  [/session (\d+) is not open; it cannot be suspended/, () => '開いていないセッションは中断できません'],
  [/^not found$/, () => 'セッションが見つかりません'],
  [/the operator passcode is not set/, () => '運営パスコードがまだ決まっていません'],
  [/the operator passcode is required/, () => '運営パスコードを入れてください'],
  [/wrong operator passcode/, () => '運営パスコードが違います'],
  [/the operator passcode must be ASCII/, () => '運営パスコードは半角の英数字と記号で入れてください（空白は使えません）'],
  [/the operator passcode must be (\d+) to (\d+) characters/, (min, max) => `運営パスコードは ${min}〜${max} 文字です`],
  [/the operator passcode was changed by someone else/, () => 'ほかの端末が先に運営パスコードを決めました（変えました）'],
  [
    /the penalty of run (\d+) was changed by someone else/,
    (run) => `ほかの端末が先に、通過記録 No.${run} の走行のペナルティを変えました。今の値を確かめてから、押し直してください`,
  ],
  [/entered time must be more than 0/, () => '入れるタイムは 0 秒より長くしてください'],
  [
    /the entered time of run (\d+) was changed by someone else/,
    (run) => `ほかの端末が先に、走行 No.${run} のタイムを入れました（変えた・取り消したを含む）。今の値を確かめてから、入れ直してください`,
  ],
  [/share URL must start with https:\/\//, () => '共有先の URL は https:// で始まる形で入れてください'],
  [/share URL must be at most (\d+) characters/, (max) => `共有先の URL は ${max} 文字までです`],
  [/notice is empty/, () => 'お知らせの文を入れてください'],
  [/notice must be at most (\d+) characters/, (max) => `お知らせは ${max} 文字までです`],
  [
    /the entry list was changed by someone else/,
    () => 'ほかの端末の保存か参加者の登録で、先にエントリーリストが変わりました。今のリストを確かめてから、保存し直してください',
  ],
  [/minimum segment times must be 0 to (\d+) seconds/, (max) => `最小区間タイムは 0〜${max} 秒で入れてください`],
  [
    /minimum segment times need 1 or (\d+) values for this course, got (\d+)/,
    (n) => `最小区間タイムの数がコースの区間の数（${n}）と合いません`,
  ],
  [/maximum segment times must be 0 to (\d+) seconds/, (max) => `最大区間タイムは 0〜${max} 秒で入れてください`],
  [
    /maximum segment times need 1 or (\d+) values for this course, got (\d+)/,
    (n) => `最大区間タイムの数がコースの区間の数（${n}）と合いません`,
  ],
  [
    /maximum segment times must be longer than the minimum segment times/,
    () => '最大区間タイムは、同じ区間の最小区間タイムより長くしてください',
  ],
  [/lockout must be ([\d.]+) to (\d+) seconds/, (min, max) => `二重反応の無視時間は ${min}〜${max} 秒で入れてください`],
  [/session (\d+) does not take registrations now/, () => '今は参加登録を受け付けていません'],
  [/session (\d+) does not take self-reports now/, () => '今は本人の申告を受け付けていません'],
  [/car (\d+) is already queued/, () => 'もう列に並んでいます'],
  [/car (\d+) is on course/, () => '走行中です。走り終えてから並んでください'],
  [/car (\d+) is not queued by its participant/, () => '本人が並んだ列ではないので、ここからは外せません（運営に知らせてください）'],
  [/heat (\d+) of car (\d+) is not skipped by its participant/, () => '本人が知らせた見送りではないので、ここからは取り消せません（運営に知らせてください）'],
  [/car (\d+) is not withdrawn by its participant/, () => '運営が決めたので、ここからは取り消せません（運営に知らせてください）'],
  [/heat must be 1 to (\d+)/, (max) => `本目は 1〜${max} です`],
  [/car number "(.*)" is already entered/, (number) => `車番 ${number} はもう登録されています。ほかの車番にしてください`],
  [/car number "(.*)" is reserved for the full-auto mode/, () => '「a」と数字だけの車番は使えません（自動で振る番号と重なるため）'],
  [/car number is missing/, () => '車番を入れてください'],
  [/entry name is empty/, () => 'エントリー名を入れてください'],
  [/entry name is longer than (\d+) characters/, (max) => `エントリー名は ${max} 文字までです`],
  [/class "(.*)" is not in the list/, () => 'クラスを選んでください'],
  [/the registered car is no longer in the entry list/, () => 'この車はエントリーリストにありません（運営が外したのかもしれません）'],
  [/this device did not register the car/, () => 'この端末で登録した車ではないので、直せません'],
  [/no car number is left to give/, () => '振れる車番がありません（運営に知らせてください）'],
  [/practice settings are only for the practice mode/, () => '練習会の設定は練習会モードのセッションでだけ使います'],
  [/the first car number must be 1 to (\d+)/, () => '始めの車番は 1 以上の数で入れてください'],
  [/too many classes: (\d+) \(at most (\d+)\)/, (count, max) => `クラスが多すぎます（${count} 個。${max} 個まで）`],
  [/class "(.*)" is longer than (\d+) characters/, (class_, max) => `クラス「${class_}」が ${max} 文字を超えています`],
  [/minimum segment times are only for the practice mode/, () => '最小区間タイムは練習会モードのセッションでだけ使います'],
  [/maximum segment times are only for the practice mode/, () => '最大区間タイムは練習会モードのセッションでだけ使います'],
  [/session name is empty/, () => 'セッションの名前を入れてください'],
  [/session name is longer than (\d+) characters/, (max) => `セッションの名前が ${max} 文字を超えています`],
  [/car number "(.*)" is entered twice/, (number) => `#${number} がエントリーリストに 2 回あります`],
  [/car number is empty/, () => '車番が空です'],
  // 名前やクラスが長すぎるときの理由も「car number "…" is longer than」を含むので、車番の長さより先に見る
  [
    /name or class of car number "(.*)" is longer than (\d+) characters/,
    (number, max) => `#${number} のエントリー名かクラスが ${max} 文字を超えています`,
  ],
  [
    /name or class of car (\d+) is longer than (\d+) characters/,
    (car, max) => `#${car} のエントリー名かクラスが ${max} 文字を超えています`,
  ],
  [/car number "(.*)" is longer than (\d+) characters/, (number, max) => `車番「${number}」が ${max} 文字を超えています`],
  [/car number "(.*)" has a control character/, (number) => `車番「${number}」に使えない文字があります`],
  [/too many car numbers/, () => 'このセッションで使った車番が多すぎます'],
  [/car (\d+) is entered twice/, (car) => `#${car} がエントリーリストに 2 回あります`],
  [/car (\d+) is not an entry/, (car) => `#${car} はエントリーリストにありません`],
  [/too many entries: (\d+) \(at most (\d+)\)/, (count, max) => `エントリーが多すぎます（${count} 台。${max} 台まで）`],
  [/depth must be 1 to (\d+)/, (max) => `列に保つ台数は 1〜${max} 台です`],
  [
    /manual passage time (\d+) is later than the course clock/,
    () => 'まだ来ていない時刻の通過は足せません（タイムを確かめてください）',
  ],
  [/not a lapper session export/, () => 'lapper のセッションの書き出しのファイルではありません'],
  [
    /unsupported export version (\w+) \(this server reads version (\d+)\)/,
    (version, supported) =>
      version === 'none'
        ? `書き出しの版が分かりません（読み込めるのは版 ${supported}）`
        : `このサーバーでは読み込めない版の書き出しです（版 ${version}。読み込めるのは版 ${supported}）`,
  ],
  [/Failed to (parse|deserialize)|invalid session export/, () => 'ファイルの中身が読めません（壊れているか、セッションの書き出しのファイルではありません）'],
  [/length limit exceeded/, () => 'ファイルが大きすぎます'],
]

/** サーバーの断った理由の、画面での説明。 */
export function describeError(message: string): string {
  return knownError(message) ?? message.trim()
}

/** サーバーの断った理由が日本語にできるものなら、その説明（できなければ `null`）。 */
export function knownError(message: string): string | null {
  const text = message.trim()
  for (const [pattern, describe] of MESSAGES) {
    const match = pattern.exec(text)
    if (match) return describe(...match.slice(1))
  }
  return null
}
