# D13 実機診断　Alt+Tab 後に注釈へ戻れない

**2026-12-22 更新**　提案 1〜3 を実装した修正版（`811bccd`、`9b9f953`）は、[Cua 実機試験 5 件](minimal.md#cua-実機確認5-件すべて合格)にすべて合格した。起動キー、トレイ左右、Alt+Tab で復帰でき、背面 Esc での破棄と一時登録の解除も確認した。提案 4 の窓構成変更は行っていない。初回の消失症状は再現せず、`ReturnFailed` は 0 件。起動キーでの起動は 4 回とも初回で成功した。11:12 の `ShowFailed` 2 件は起動時の前面取得失敗で、下書きの消失はなかった。新規発生はないが、原因は未解明。

## 初回診断の対象（以下は当時の記録）

2026-12-22 JST。対象はコード 4ceda5c、調査開始時の HEAD 23cc076。通常の exe と別出力先の D13 ビルドの SHA-256 はともに `B4324D3AF2C25BD804BD0027276EEAB5B304646C33ACA24BAED2FBF4A3603A0E`。配布記録とも一致した。実行中のメモリイメージとのバイト照合はしていない。

## 判定

**後から観測した状態は（b）セッションがすでに失われた場合に近い。Alt+Tab の瞬間に破棄されたかは未確定。** 通常の保持処理なら最背面へ移しても描画面は窓に付いたままになる。今回はその関連付けがなかった。単に最背面に隠れ続けているという（a）だけでは後の状態を説明できない。直後には保持され、その後に終了した可能性は残る。

- 本人の報告は、旧版をトレイから終了し、新版で描画して Alt+Tab を押すと消え、切替一覧に Kakitashi が見当たらなかったというもの。起動キーの再押下、トレイ左クリック、Esc 等の結果は報告されていない。
- 通常パスから 10:31:09 に起動したプロセスの Kakitashi.Region 窓だけを読み取った。10:37:22 と 10:39:05 のオーバーレイは style 0x86000000、exstyle 0x40008。所有者なし、APPWINDOW と TOPMOST あり、TOOLWINDOW なし。非表示、非最小化、非前面、DWM の cloak なし。常駐窓は初回取得で非表示、exstyle 0x80。
- 10:39:05 には幅・高さが正で、GWLP_USERDATA の関連付けなし（ゼロ、取得エラーなし）。生成時は幅・高さともに 0。アプリが表示時に設定する描画面の関連付けは、通常の保持中は外さず、終了時に外す。窓属性の後追い確認であり、過去のイベント履歴や Rust の session の直接観測ではない。画面・画像・本文の取得、キー送信、前面化、プロセスの再起動は行っていない。

## 前面を失ったとき

コードの行番号は実装 `4ceda5c`。参照先は [host.rs](../crates/platform/src/host.rs#L135)、[main.rs](../crates/app/src/main.rs#L107)、[session.rs](../crates/app/src/session.rs#L313)、[doc/lib.rs](../crates/doc/src/lib.rs#L134)。

1. **表示**　全モニタ分でオーバーレイは 1 枚。host.rs 135–179 は `WS_POPUP | WS_CLIPCHILDREN`、拡張スタイル `WS_EX_APPWINDOW | WS_EX_TOPMOST`、親・所有者引数 NULL で生成する。変数名が owner の隠し窓は別のトップレベル窓で、オーバーレイの所有者ではない。隠し窓と通知窓には `WS_EX_TOOLWINDOW` が付く。228–247 で描画面を窓に関連付け、`SWP_SHOWWINDOW` で表示する。
2. **中断**　host.rs 67–83 は可視窓の `WM_ACTIVATEAPP` を `ACTIVATION` としてキューへ送る。`WM_CANCELMODE` と `WM_CAPTURECHANGED` はドラッグ中断に分離されている。main.rs 263–284、138–165 が前面喪失時に Session::pause を呼ぶ。
3. **保持条件**　session.rs 98–107、313–336、357–375 では、離す前のペン・矢印・四角も最後の座標まで文書へ入れる。doc/lib.rs 134–161 で追加が Undo 履歴になる。範囲があり、Undo/Redo のどちらかか EDIT が存在すれば保持する。範囲なし、または履歴も EDIT もなければ Cancel。したがって通常の描画が文書に入ったという前提では、前面喪失だけでこの Cancel 条件には入らない。
4. **窓の位置**　通常の中断では pending とコピー再試行を解除し、paused を true にする。処理時点ですでに前面ならすぐ再開し、それ以外では host.rs 263–287 の `HWND_BOTTOM` と `SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE` の指定で最前面属性を外し最背面へ送る。サイズ・位置は据え置く。成功時は表示されたまま他の窓で全体が覆われ得る。最小化も非表示も要求していない。戻り値の検査はない。約 2.4 秒で非表示にするのは通知窓だけ（host.rs 309–343）。
5. **実際に消す分岐**　main.rs 130–137、186–192 の cancel は host.rs 344–353 の detach で描画面を外し、オーバーレイを `SW_HIDE` にして session を None にする。ほかに閉じる操作、表示構成変更（host.rs 67–83）、取消ボタン（session.rs 272–285）、Esc（main.rs 290–309、369–374）、コピー完了・失敗（166–203）などでもここを通る。保持中は他アプリで押した Esc も一時登録に成功していれば破棄につながる。どのイベントが実際に届いたかを示す記録はない。

## Alt+Tab と復帰操作

表示中のオーバーレイは所有者なし、APPWINDOW あり、TOOLWINDOW なしで、スタイルによる Alt+Tab 除外は見当たらない。APPWINDOW の仕様は可視トップレベル窓のタスクバー表示で、Windows 11 の切替一覧への掲載保証ではない。**本人の試行では Alt+Tab に出ず、この経路は使えなかった。非表示の窓は一覧や画面クリックから選び直せない。** 表示されたままでも最背面で完全に覆われればクリックできない。見えている部分をクリックした場合は host.rs 74–77 が最初のクリックを復帰に使う。

| 受信時の状態 | 登録済み起動キー（既定 Win+Alt+S） | トレイ左クリック |
|---|---|---|
| セッションあり、paused=true | 同じ下書きの前面化を要求 | 同じ要求 |
| セッションあり、paused=false | 何もせず戻る | 何もせず戻る |
| セッションなし | 新規撮影を試す | 新規撮影を試す |

- 起動キーは main.rs 97–114、365–368 の `WM_HOTKEY → capture`。トレイは host.rs 87–90、183–195 と main.rs 355–360、216–229 の `TRAY_EVENT → tray(WM_LBUTTONUP)`。セッション中は右クリックも早期 return で、再開メニューはない。
- どちらも host.rs 249–262 の request_return に合流する。最小化なら SW_RESTORE、次に SetForegroundWindow を呼ぶ。非表示かつ非最小化の窓を明示的に表示する処理はない。前面化の成否は直後の foreground 判定と後続の通知に依存する。main.rs 138–147 で前面かつ paused のときだけ、host.rs 293–308 が最前面と入力フォーカスを復元する。失敗時は案内も代替経路もない。
- 状態の食い違いも起こり得る。main.rs 149–164 では喪失通知を処理した瞬間にまだ前面と判定すると即座に paused を解除する。その後に実際の前面が変わり、追加通知が来なければ両入口とも何もしない。これはコード上の条件付きの弱点で、今回起きた証拠はない。
- session.rs 439–517 の既存試験は pause/resume を直接呼ぶ。Windows の実際の通知順、切替一覧、前面化の成功、背面 Esc の入力経路は検証していない。

## 初回の修正候補と優先順（現在の対応状況は冒頭を参照）

1. **破棄理由を特定する。** 画面や入力内容を記録せず、セッション番号、イベント順、保持条件の真偽、paused、可視・最小化・前面の各状態、終了理由、前面化の戻り値だけを短い診断記録に残す。追加の再現試験が必要になるが、破棄後の新規撮影を復帰成功と誤認せずに済む。保持すべき状態が破棄されていればその分岐を先に修正する。表示構成変更や明示破棄を一律に無効化しない。
2. **起動キーとトレイの既存経路を強化する。** セッションが存在して背面なら paused の値だけに頼らず復帰を要求する。非表示なら表示、最小化なら復元した上で前面化し、実際の前面取得を確認して再開する。失敗時は下書きを保持して利用者へ案内する。OS による前面化制限は残る。すでに破棄された下書きは救えない。
3. **トレイに「下書きを再開」を明示する。** セッション中の右クリック無視を改め、保持中だけ再開項目とアイコンの状態表示を出す。通知にも起動キーとトレイの案内を出す。状態を見分けやすくなる一方で、通知領域にアイコンが隠れる環境では起動キーも必要。
4. **Alt+Tab を補助経路として検証する。** APPWINDOW はすでにある。保持中も可視なのに列挙されないことを確かめてから、最背面への移動を最前面属性の解除だけに変える比較、または撮影画像を載せない通常の再開用ウィンドウを検討する。前者は別アプリを覆う危険があり、後者は窓とタスクバー項目が増える。

次回の対話試験では、合成画面に識別できる線を描き、切替直後の状態を記録してから Alt+Tab、起動キー、トレイ左クリックを別々の試行で確認する。復帰後の線と Undo が一致することを合格条件にする。背面 Esc は別試行にし、破棄とキー解除を確認する。初回診断では実機再現と実装修正を行っていない。

## 参照した公開仕様（2026-12-22）

- [拡張スタイル](https://learn.microsoft.com/en-us/windows/win32/winmsg/extended-window-styles)、[CreateWindowExW の所有者](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-createwindowexw)、[Microsoft による従来の Alt+Tab 候補選定の解説](https://devblogs.microsoft.com/oldnewthing/?p=24863)。候補選定の詳細は実装依存。
- [WM_ACTIVATEAPP](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-activateapp)、[SetWindowPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos)、[IsWindowVisible](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-iswindowvisible)、[SetForegroundWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow)、[GetWindowLongPtrW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowlongptrw)。

自己記録。Microsoft の記事の検索語は「site:devblogs.microsoft.com/oldnewthing Alt Tab which windows appear appwindow Raymond Chen」。ローカル参照は決定文、最小版手順、上の実装 4 ファイル、入力欄と描画・取得の関連箇所、Git 履歴と exe の属性。
