/**
 * @OnlyCurrentDoc
 *
 * lapper の結果を受け取り、このスプレッドシートに書き込む Apps Script（ウェブアプリとしてデプロイする）。
 * 使い方は lapper の docs/share-google-sheets.md を参照。
 *
 * - lapper の運営の画面（リザルト → 共有）が、順位とタイム表を JSON で送ってくる（`format: 'lapper-share'`）。
 * - 送られてきたシート（「順位（クラス別）」「順位（総合）」「タイム表」）の中身を、毎回まるごと置き換える。
 *   シートがなければ作る。ほかのシートには触らない。
 * - 欄はすべて文字列として書く（「1:03.040」などのタイムが、日時や数に変わらないように）。
 * - 上の「@OnlyCurrentDoc」で、このスクリプトが触れるのを、このスプレッドシートだけに絞っている。
 *
 * MIT License. Part of lapper (https://github.com/ayasegiken/lapper).
 */

var FORMAT = 'lapper-share';
var VERSION = 1;

/** lapper からの結果を受け取る。 */
function doPost(e) {
  var lock = LockService.getScriptLock();
  try {
    lock.waitLock(20000);
    var data = JSON.parse(e.postData.contents);
    if (data.format !== FORMAT) {
      return reply({ ok: false, error: 'lapper から送られた結果ではありません' });
    }
    if (data.version !== VERSION) {
      return reply({
        ok: false,
        error: '送られた形の版（' + data.version + '）に、このスクリプトが対応していません。新しい Code.gs に入れ替えてください',
      });
    }
    var book = SpreadsheetApp.getActiveSpreadsheet();
    data.sheets.forEach(function (sheet) {
      write(book, sheet.name, sheet.rows);
    });
    return reply({ ok: true, updated_at: data.updated_at });
  } catch (err) {
    return reply({ ok: false, error: String(err) });
  } finally {
    lock.releaseLock();
  }
}

/** ブラウザーで URL を開いたときの答え（デプロイできたかを確かめる用）。 */
function doGet() {
  return reply({ ok: true, message: 'lapper の結果の受け取り口です。この URL を lapper の「共有」に貼ってください。' });
}

/** シート `name` の中身を `rows` で置き換える（1 行目はセッションの名前なので太字にする）。 */
function write(book, name, rows) {
  var sheet = book.getSheetByName(name) || book.insertSheet(name);
  sheet.clear();
  var width = 1;
  rows.forEach(function (row) {
    width = Math.max(width, row.length);
  });
  if (rows.length === 0) return;
  var values = rows.map(function (row) {
    var padded = row.map(String);
    while (padded.length < width) padded.push('');
    return padded;
  });
  var range = sheet.getRange(1, 1, values.length, width);
  range.setNumberFormat('@');
  range.setValues(values);
  sheet.getRange(1, 1).setFontWeight('bold');
}

function reply(value) {
  return ContentService.createTextOutput(JSON.stringify(value)).setMimeType(ContentService.MimeType.JSON);
}
