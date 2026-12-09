# lapper

ダートトライアル・ジムカーナなどのタイムトライアル競技向けのラップタイム計測システムです（開発初期段階）。

A lap timing system for time trial motorsports such as dirt trial and gymkhana (autocross-style) events. Early development.

## 構成

| クレート | 内容 |
|---|---|
| [`lapper-core`](crates/lapper-core) | 計測ロジック: コース定義、通過の割り当て、中間計時、未割当の走行、ペナルティ、リタイアの処理 |
| [`lapper-sim`](crates/lapper-sim) | シミュレーター: 障害（反応の抜け、二重反応、誤反応、リタイア、列の取り違え）を入れたセッションを作り、計測ロジックの結果を正解と照らし合わせる |
| [`lapper-server`](crates/lapper-server) | Web サーバー: イベントのログを SQLite に保存し、計算結果をブラウザーに SSE で配る。計測ボックスからの入力を TCP で受ける |
| [`lapper-protocol`](crates/lapper-protocol) | 計測ボックスとサーバーのやり取りの形式 |
| [`lapper-vbox`](crates/lapper-vbox) | 仮想の計測ボックス: キーボードの数字キーを光電管の入力に見立てて、本物と同じ形式でサーバーに送る |
| [`lapper-load`](crates/lapper-load) | 負荷試験: 動いているサーバーに、見る人の SSE、参加者の書き込み、計測ボックスの通過を同時に送り、応答の速さを測る |

画面（Svelte + TypeScript）は [`web/`](web) にあります。

計測ロジックの詳細は [docs/timing-logic.md](docs/timing-logic.md)、サーバーと画面は [docs/server.md](docs/server.md)、
計測ボックスとのやり取りは [docs/box-protocol.md](docs/box-protocol.md) を参照してください。
結果を Google スプレッドシートで共有する手順は [docs/share-google-sheets.md](docs/share-google-sheets.md) にあります。
会場の外やモバイル回線の人にも見てもらうためのインターネットの中継（Cloudflare Workers）は [docs/relay.md](docs/relay.md) にあります。

## 使い方

```bash
cargo test
```

```bash
cargo run --release -p lapper-sim -- --preset busy --faults light --seed 1 --verbose
```

```bash
cargo run --release -p lapper-sim -- --preset long --faults heavy --sweep 200
```

| オプション | 内容 |
|---|---|
| `--preset` | シミュレーションの想定。`busy`（短いコース、スタート / 中間×2 / ゴール、最大 4 台が続けて走る）、`single`（スタートとゴールが同じ光電管、1 台ずつ）、`long`（長いコース、中間×1、最大 2 台） |
| `--faults` | `none` / `light` / `heavy` |
| `--seed N` / `--sweep N` | 乱数のシード / シード 1〜N をまとめて集計 |
| `--verbose` / `--passages` | 走行ごと / 通過記録ごとの結果を表示 |
| `--logic-max-on-course N\|none` | 計測ロジックの同時走行の上限だけを上書き（シミュレーションのスターターはプリセットのまま） |
| `--logic-max-segment R\|none` | 計測ロジックの最大区間タイムを、標準タイムに対する割合で上書き |

### サーバーと画面

画面をビルドしてから、シミュレーターの入力でサーバーを起動します（Node.js と pnpm が必要）。

```bash
cd web && pnpm install && pnpm build && cd ..
```

```bash
cargo run --release -p lapper-server -- --simulate busy --speed 5
```

ブラウザーで http://localhost:3000 を開きます（運営の画面は http://localhost:3000/#operate）。詳しくは [docs/server.md](docs/server.md) を参照してください。
画面を実行ファイルに埋め込む方法と、ラズパイ（aarch64 の Linux）向けのビルド（`scripts/build-aarch64.sh`）も、そこにあります。
保存するたびに反映させながら開発するときの手順は、[docs/server.md](docs/server.md) の「開発」にあります。

### 仮想の計測ボックス

ハードウェアの代わりに、キーボードから通過を入れられます。サーバーを、ボックスの入力を受ける設定と空のセッションで起動します
（`--new-session` の後ろはセッションの名前）。

```bash
cargo run --release -p lapper-server -- --box 127.0.0.1:4000 --new-session 練習 --min-segment 10
```

別の端末で仮想ボックスを起動し、数字キーを押すと、その入力端子の通過として送ります（`1` が入力 0）。

```bash
cargo run --release -p lapper-vbox -- --server 127.0.0.1:4000
```

| キー | 内容 |
|---|---|
| `1`〜`9` | 入力 0〜8 の通過（`--inputs N` で使う数を決める。既定は 4） |
| `d` | 切断 / 再接続（切断中の通過は溜めておき、再接続したら送り直す） |
| `q`、`Esc`、`Ctrl-C` | 終了 |

計測ボックスがなくても、運営の画面（http://localhost:3000/#operate）の下の帯のボタンで、通過を記録できます。

計時担当が張り付く大会では、`--strict` を付けて**大会モード**のセッションを作ると、推定をせずに通過を届いた順にそのまま割り当てます
（誤反応は無効に、リタイアは運営の画面の「コース上の車」で報告して直します。詳しくは [docs/timing-logic.md](docs/timing-logic.md) の「割り当て方」）。

```bash
cargo run --release -p lapper-server -- --box 127.0.0.1:4000 --new-session 大会 --strict
```

セッションのコースと運営の設定は、起動オプションで決めます（詳しくは [docs/server.md](docs/server.md) の「起動」）。

| オプション | 内容 |
|---|---|
| `--intermediates N` | 中間計測地点の数（0〜2、既定は 2）。入力端子は 0 = スタート、1 = 中間 1、2 = 中間 2、3 = ゴールのまま |
| `--same-gate` | スタートとゴールが同じ光電管（入力 0） |
| `--strict` | 大会モード（推定をせず、そのまま記録する）。付けなければ練習会モード（自動で推定する） |
| `--min-segment S[,S...]` | 最小区間タイム（秒）。1 つなら全区間に、区間の数だけ書けば区間ごとに（目安は区間ごとの最速の区間タイムの 7 割。作った後も運営の画面の設定で変えられる） |
| `--max-segment S[,S...]` | 最大区間タイム（秒、0 は制限なし）。並べ方は `--min-segment` と同じ。ゴールが反応しなかった走行が後続の車のゴールを受け取り続けるのを止める。ふだんは付けない（付けるなら、本当に遅い走行より十分長く） |
| `--max-on-course N` / `--max-run-time S` | 同時走行の上限 / 最大走行時間（秒） |
| `--lockout S` | 二重反応の無視時間（秒、0.1〜10、既定は 0.5）。すべての光電管で同じ。スタートで 1 台に 2 回反応するときは長くする（作った後も運営の画面の設定で変えられる） |

### 負荷試験

動いているサーバーに、見る人（結果の SSE）を段ごとに増やしながら、参加者の書き込み（エントリー名の直し、本人の申告）と
計測ボックスの通過を送り、段ごとに応答の速さ（中央値、95 パーセンタイル、最大）を出します。サーバーは `--box` を付けて起動し、
運営パスコードを決めておきます。試験は練習会のセッション「load test」を作って開き、終わったら閉じます（ほかのセッションが
開いていれば始めません）。本番で使うデータベースではなく、試験用のデータベース（`--db`）で起動したサーバーに向けてください。

```bash
cargo run --release -p lapper-server -- --db load.db --box 127.0.0.1:4000
```

```bash
cargo run --release -p lapper-load -- --passcode <運営パスコード> --viewers 50,100,200
```

| オプション | 内容 |
|---|---|
| `--server URL` / `--box ADDR` | サーバー（既定は `http://127.0.0.1:3000`）/ その計測ボックスの入力（既定は `127.0.0.1:4000`） |
| `--viewers N,N,…` / `--step S` | 段ごとの見る人の数（既定は 50,100,200）/ 1 段の秒数（既定は 30） |
| `--writes R` | 参加者の書き込みの 1 秒あたりの回数（既定は 2） |
| `--cars N` / `--start-every S` / `--run-time S` | 参加者の数（既定は 30）/ スタートの間隔（既定は 5 秒）/ スタートからゴールまで（既定は 30 秒） |

出す値は次のとおりです。

- 配る遅れ（delivery spread）: 新しい結果が、最初に届いた見る人から何ミリ秒遅れて各人に届いたか。
- 参加者の書き込み（participant writes）: 応答までの時間。断られた（409。列にもう並んでいるなど）数と、失敗した数も出します。
- ボックスの通過（box passages）: 通過を送ってから、サーバーの受け取り（Ack）が届くまでの時間。

## ライセンス

[MIT](LICENSE)
