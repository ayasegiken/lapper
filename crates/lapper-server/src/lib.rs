//! lapper の Web サーバー。
//!
//! イベント（通過記録、出走待ちの列の操作、訂正）をセッションごとに SQLite へ追記し、
//! 追記のたびに [`lapper_core::compute`] で結果を計算し直して、ブラウザーに SSE で配る。
//!
//! - [`store`] は SQLite への保存と読み込み
//! - [`backup`] はデータベースの定期の写しと、版を上げる前の写し
//! - [`autoqueue`] はエントリー順の自動の列入れ
//! - [`numbers`] は文字列の車番と、計測ロジックの車の対応
//! - [`practice`] は練習会の、参加者の自己登録とフルオート
//! - [`passcode`] は書き込みの API を守る運営パスコード
//! - [`setup`] は画面やコマンドで決めるセッションの設定から、計測ロジックの設定を作る
//! - [`hub`] はメモリー上のセッションと、結果の計算・配信
//! - [`api`] は HTTP の API
//! - [`sse`] は画面に配る SSE の形（結果のバイト列を見る人の全員で共有する）
//! - [`web`] は画面のファイルの配信（実行ファイルへの埋め込みも）
//! - [`relay`] はインターネットの中継（Cloudflare Workers）とのつながり、[`cloudflare`] は中継を置く API
//! - [`feed`] はシミュレーターで生成したセッションを、実際の時間の流れで流し込む
//! - [`link`] は計測ボックスからの入力（TCP）

pub mod api;
pub mod autoqueue;
pub mod backup;
pub mod cloudflare;
pub mod error;
pub mod feed;
pub mod hub;
pub mod link;
pub mod numbers;
pub mod passcode;
pub mod practice;
pub mod relay;
pub mod setup;
pub mod sse;
pub mod store;
pub mod types;
pub mod web;

pub use error::{Error, Result};
pub use hub::Hub;
pub use store::Store;
