# 基準線（Snipping Tool）の記録（U0。PLAN-v2 1.4・15.2・15.5）

- 記録者：claude-code セッション 4ba0ddfb-ba28-40d2-8206-1ab65dfd0222（設計役。U0 の調査役を兼ねる。実装役ではない）
- 記録の日時：2026-12-21 21:27〜21:40 JST
- この版の範囲：**プログラムから読み取れる実測**と、**Microsoft の公式ドキュメントで確認できる挙動**だけ。本人の操作による観察は**まだ一つも行っていない**。
- 守ったこと：Snipping Tool のプログラムファイル・DLL・リソース・パッケージのマニフェストは開いていない（区分 II。PLAN-v2 4章 第2条）。読んだのは OS のパッケージ一覧・スタートメニューの一覧・レジストリの値・既知のフォルダの存在とファイル数だけ。キー入力やアプリの起動はしていない。
- 状態の書き方：**実測**＝この PC でコマンドから読み取った値。**ドキュメント確認**＝Microsoft の公式ページの記述で、挙動を目で見たものではない。**未観察**＝まだ誰も見ていない。ドキュメント確認は観察の代わりにしない（U0 の完了条件の「観察」は本人の操作観察で満たす）。
- 本人の観察の手順：[observation-sheet.md](observation-sheet.md)

## 1. 実測（この PC。2026-12-21T21:27:39+09:00）

この PC が本人のふだん使う PC かは**未確認**のまま（environment.md の記録と同じ）。

| 項目 | 値 | 取得手段 |
|---|---|---|
| OS | Windows 11 Pro 26H2、ビルド 26300.10251 | レジストリ `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`（DisplayVersion、CurrentBuild、UBR） |
| **Snipping Tool のパッケージ（このユーザー）** | **見つからない。** `Get-AppxPackage`（Windows PowerShell 5.1。全 158 パッケージ）で名前に ScreenSketch／Snip を含むものが無い。PowerShell 7 でも同じ | `Get-AppxPackage`（Main・Bundle・Framework・Resource・Optional を含めても無し） |
| 全ユーザーのパッケージ | 未確認（`Get-AppxPackage -AllUsers` は「アクセスが拒否されました」。このセッションは管理者権限なし） | 同上 |
| スタートメニュー | Snipping Tool の項目が無い（名前に Snip／ScreenSketch を含む項目なし） | `Get-StartApps` |
| アプリ実行エイリアス | Snip／Screen を含むものが無い | `%LOCALAPPDATA%\Microsoft\WindowsApps` のファイル名の一覧（中身は開いていない） |
| 旧版の exe | `%WINDIR%\System32\SnippingTool.exe` は存在しない | `Test-Path`（存在の確認だけ） |
| 関連する別パッケージ | `Microsoft.Windows.CapturePicker` 10.0.19580.1000 がある（役割は未確認。Snipping Tool とは別の名前） | `Get-AppxPackage` |
| プロトコル | `ms-screenclip`（既定値 `URL:ms-screenclip`、`URL Protocol` あり）と `ms-screensketch`（`URL Protocol` あり）のキーが `HKCR` にある。どちらも `shell\open\command` などの下位キーは無く、何が受けるかはここからは分からない | `reg query HKCR\ms-screenclip /s` ほか |
| PrintScreen キーの設定 | `HKCU\Control Panel\Keyboard` に `PrintScreenKeyForSnippingEnabled` の値が**無い**（利用者が設定画面で切り替えたことが無いか、別の場所に保存されている。どちらかは未確認。値が無いときの既定は未確認） | `reg query` |
| 無効にされたホットキー | `HKCU\...\Explorer\Advanced` に `DisabledHotkeys` の値が無い | `reg query` |
| 撮影を止めるポリシー | `HKLM`／`HKCU` の `SOFTWARE\Policies\Microsoft\TabletPC`、`HKLM\SOFTWARE\Policies\Microsoft\Windows\ScreenCapture` はどれも無い | `Test-Path` |
| 実行中のプロセス | 名前に Snipping／ScreenClipping／ScreenSketch を含むものは無い | `Get-Process` |
| スクリーンショットのフォルダ | `C:\Users\<本人>\Pictures\Screenshots` がある。PNG が 376 個、最新の更新日時は 2026-07-31 14:49 | `Get-ChildItem`（件数・拡張子・最新の更新日時だけ。ファイル名と中身は見ていない） |
| 画面録画のフォルダ | `Videos\Screen Recordings` は無い | `Test-Path` |

**実測から言えること（推定を含む。推定は推定と書く）**

1. **このユーザーには、いま Snipping Tool が入っていない**（実測）。したがって、**この PC のこのアカウントでは SB-1〜SB-17 の観察ができない。** 本人が観察するには、(a) 本人がふだん Snipping Tool を使っている PC で行うか、(b) この PC に Microsoft Store から Snipping Tool を入れるか、のどちらかが要る。(b) は OS への変更なので本人の判断で、このセッションは決めていない。
2. Screenshots フォルダに 2026-07-31 までの PNG が 376 個あるので、このアカウントで過去にスクリーンショットを保存していたことは確か（実測）。ただし、Snipping Tool の自動保存か、Win+PrtScn か、別の道具かは**区別していない**（推定もしない）。7 月以降は保存が止まっていて、その後に Snipping Tool が外された可能性はあるが、確かめていない（推定）。
3. Snipping Tool が無いときに Win+Shift+S・PrtSc・Win+Alt+S を押すと何が起きるかは、キーを押していないので**未観察**。

## 2. Microsoft の公式ドキュメントで確認できる挙動（ドキュメント確認）

- 取得：2026-12-21。このセッションが起動した読み取り専用の Web 取得役が、下の Microsoft のページを読み、逐語の引用を返した。**どのページにも更新日の表示は無かった。** ドキュメントの記述は、本人の PC の Snipping Tool の版と一致するとは限らない（版の差・地域・Copilot+ PC かどうかで変わる）。
- 取得できたページ
  - [MS-1] Use Snipping Tool to capture screenshots（英語）：https://support.microsoft.com/en-us/windows/use-snipping-tool-to-capture-screenshots-00246869-1843-655f-f220-97299b865f6b
  - [MS-2] 同じページの日本語版：https://support.microsoft.com/ja-jp/windows/use-snipping-tool-to-capture-screenshots-00246869-1843-655f-f220-97299b865f6b
  - [MS-3] Keyboard shortcuts in Windows：https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec （約 50k 文字のうち先頭約 40k 文字を逐語で読んだ。残りは要約で、撮影のキーは無いとされた）
- 取得しなかった・できなかったもの：Windows Insider ブログ（blogs.windows.com）の機能告知の個別記事（トップページだけ読み、Snipping Tool の記事は一覧に無かった）。learn.microsoft.com の Snipping Tool 関連。Clipchamp のページ。

| # | 内容 | 記述（逐語の抜粋または要旨） | 出典 |
|---|---|---|---|
| D-1 | 画像の撮影を始めるキー | Win+Shift+S：「Capture an image snip.」。[MS-3] では「画面の範囲を選んでクリップボードへ撮る」 | MS-1、MS-3 |
| D-2 | 録画を始めるキー | Win+Shift+R：「Capture a video snip.」。[MS-3] では既定で Videos の Screen Recordings に MP4 で自動保存 | MS-1、MS-3 |
| D-3 | PrtSc | **ページによって記述が違う。** [MS-1]：「画面全体を撮ってクリップボードへ」。[MS-3] の一方の表：「範囲を選んでクリップボードへ撮る。その後 Snipping Tool を開ける」。[MS-3] の別の表：「画面全体を撮ってクリップボードへ」 | MS-1、MS-3 |
| D-4 | PrtSc で撮影の画面を開く設定 | [MS-3]：「スタート > 設定 > アクセシビリティ > キーボード」の「Use the Print Screen button to open screen snipping」をオフにすると既定の挙動を止められる。同じページの別の箇所は「簡単操作 > キーボード」の「Print Screen shortcut」と書いていて、**場所と名前の書き方が揃っていない**。「既定の挙動」という書き方から既定は ON と読めるが、既定値は明記されていない | MS-3 |
| D-5 | ほかのキー | Win+PrtScn：全画面を撮って Pictures の Screenshots へファイル保存。Alt+PrtScn：アクティブな窓を撮ってクリップボードへ。**Win+Shift+T：選んだ範囲の文字を OCR で取り出す（Snipping Tool を使う）** | MS-3 |
| D-6 | **Win+Alt+S** | **どのページにも記載が無い。** [MS-3] には Win+Alt+B（HDR）、Win+Alt+K（対応アプリのマイクの消音）、Win+Alt+D などは載っている | MS-1、MS-3 |
| D-7 | 撮影モード | Windows 11：Rectangle、Freeform、Window、Full screen、Video（「画面の矩形の範囲の録画」） | MS-1 |
| D-8 | 撮影後 | 「撮影すると**クリップボードにコピーされ、Snipping Tool で開く**。そこで編集・保存・共有できる」。**撮影後の通知についての記述は無い** | MS-1 |
| D-9 | 自動保存 | 「Snipping Tool は画像を自動で Screenshots フォルダに保存する」。保存先の変更や自動保存の停止は「…（See more）> 設定」から。設定の項目名は記載なし。Snipping Tool の自動保存の場所が Pictures\Screenshots だとは明記されていない（明記されているのは Win+PrtScn の保存先） | MS-1、MS-2 |
| D-10 | 名前を付けて保存 | 「Save as を選び、場所と名前を選んで Save」。Ctrl+S が保存 | MS-1 |
| D-11 | 遅延撮影 | 「Snipping Tool で Delay を選び、待つ時間（例：5 秒）を選ぶ」→ モードを選んで New → カウントダウン。Alt+D：「撮影を 1〜5 秒遅らせる」。3 秒・10 秒の選択肢の記述は無い | MS-1 |
| D-12 | アプリ内のキー | Alt+M（撮影モードを選ぶ）、Alt+N（同じモードで新しく撮る）、Alt+D（遅延）、Ctrl+E（Quick markup。矩形モード）、Ctrl+C（コピー）、Ctrl+S（保存）、Ctrl+Enter（Quick markup で撮る） | MS-1 |
| D-13 | **Quick markup（撮影の画面の上での書き込み）** | Win+Shift+S の後、「Quick markup を選ぶか Ctrl+E」。使えるのは Pen、Highlighter、Shapes、Eraser | MS-1 |
| D-14 | 編集の道具 | Pen・Highlighter で書く、Shapes で図形や絵文字、Eraser で消す、Image crop で切り抜き、Text actions で文字のコピー、元に戻す／やり直し。Edit with Paint（ペイントで編集）。**文字（テキスト）の道具と定規の記述は無い** | MS-1 |
| D-15 | 文字の読み取り（Text actions） | 「OCR で文字を見つける。**認識はすべて端末上で行う**」。Copy all text、Copy as table、Quick redact（メールアドレスと電話番号を隠す） | MS-1 |
| D-16 | 外部へ出る機能 | Visual Search with Bing：「撮影した画像が既定のブラウザの Bing で開く」。録画は「Edit in Clipchamp」。D-8 の「共有」 | MS-1 |
| D-17 | Copilot+ PC だけの機能 | Color picker（画面の色の値をクリップボードへ）、Perfect screenshot（内容に合わせて範囲を詰める）。「Copilot+ PC でだけ使える」。この PC が Copilot+ PC かは未確認 | MS-1 |
| D-18 | 録画 | Record → New、または Win+Shift+R → 範囲を選ぶ →「声を録るにはマイクを ON」→ Start／Stop。保存は Screen Recordings フォルダ。**システム音（ループバック）の記述は無い**。GIF：Low quality／High quality、「最長 30 秒」 | MS-1、MS-3 |
| D-19 | マルチモニタ、`Esc` | Snipping Tool についての記述は無い。[MS-3] の一般のキーに「Esc：今の作業をやめる、ダイアログを閉じる」があるだけ | MS-1、MS-3 |

**計画者の記憶（PLAN-v2 1.4・15.2）とドキュメントの違い**（どれも観察で確かめるまで確定しない）

| 計画の記述 | ドキュメント | 違い |
|---|---|---|
| 1.4「撮影後に出る通知を押すと、別の編集画面が開く」（SB-7） | 撮影するとクリップボードに入り、Snipping Tool で開く（D-8）。通知の記述なし | **違う可能性がある。** 設定や起動の経路で変わるのかは未確認。SB-7 で確かめる |
| 1.4「範囲撮影の既定は Win+Shift+S と PrtSc」（SB-2） | Win+Shift+S は一致。PrtSc はページ内でも記述が割れている（D-3・D-4） | SB-2 で確かめる |
| 1.4「Win+Alt+S が何に割り当てられているかは記憶に無い」（SB-1） | 記載なし（D-6） | 変わらず未確認。**Win+Alt+S は OS の既定の撮影キーではない可能性がある**（推定。本人が別の道具やキーの割り当て機能で設定している可能性も含めて SB-1 で確かめる） |
| SB-8「定規」「文字」 | 編集の道具に定規・文字の記述なし（D-14） | SB-8 で確かめる |
| 15.3「その場注釈（型 F）は基準線からの逸脱（X1）」 | Snipping Tool 自体に、撮影の画面の上で書き込む Quick markup がある（D-13） | **事実の追加。** 型 F が「基準線に無い流れ」とは言い切れなくなる。ただし本人が Quick markup を使っているかは未確認で、D9 の判断はこのセッションでは行わない |
| 15.7 B4「基準線に隠す機能が無ければ近い作業で比べる」 | Quick redact（メール・電話番号を隠す）がある（D-15） | B4 の比べ方の材料（モザイクとは別物） |
| 15.7 R3「色を拾う：基準線なし」 | Copilot+ PC では Color picker がある（D-17） | 本人の PC が Copilot+ PC なら基準線がある |
| 15.7 R5「録画して GIF」 | GIF の書き出しがある（最長 30 秒）（D-18） | R5 の比べ先がある |
| X9・D23「基準線の録画に音声の機能がある見込み」 | マイクの ON はある。システム音の記述は無い（D-18） | D23 の材料。システム音の有無は SB-15 で確かめる |
| X7「基準線に共有の機能がある見込み」 | 共有、Bing の画像検索、Clipchamp がある（D-8・D-16） | 見込みどおり（ドキュメント確認） |
| X8「基準線は自動で保存する設定がある見込み」 | 自動保存があり、設定で止められる（D-9） | 見込みどおり（ドキュメント確認）。既定が ON かは未確認 |

## 3. SB-1〜SB-17 の状態表（2026-12-21 21:40 時点）

- 「確認手段」は、その項目を**確定させるのに要る手段**。「現時点の状態」は、いま手元にあるもの。
- **本人の操作観察で確定した項目は 0 件。** U0 の完了条件（全項目に観察の日時と OS・アプリの版つきの記録）は満たしていない。

| # | 観察項目（PLAN-v2 15.5） | 確認手段 | 現時点の状態 | いま分かっていること |
|---|---|---|---|---|
| SB-1 | 本人の起動キー（Win+Alt+S）が何を起動するか、どのモードで始まるか | 本人の操作観察（必須） | **未観察**（ドキュメントに記載なし） | D-6。この PC には Snipping Tool が無い（1 節） |
| SB-2 | ほかの起動の経路と挙動 | 本人の操作観察＋ドキュメント | **ドキュメント確認（一部）**＋実測（一部）／挙動は未観察 | D-1〜D-5。PrtSc の設定値はレジストリに無い（1 節）。ペンからの起動は記述なし |
| SB-3 | 範囲選択の見た目（暗幕、カーソル、寸法、ルーペ） | 本人の操作観察（必須） | **未観察** | ドキュメントに記述なし |
| SB-4 | 撮影モードの種類と切り替えの UI・キー | 本人の操作観察＋ドキュメント | **ドキュメント確認（種類とキー）**／UI は未観察 | D-7、D-12（Alt+M）、D-13 |
| SB-5 | 遅延撮影の有無と設定する場所 | 本人の操作観察＋ドキュメント | **ドキュメント確認**／未観察 | D-11（1〜5 秒、Alt+D） |
| SB-6 | 確定の挙動（離した時点でコピーか、閉じるか、音・点滅） | 本人の操作観察（必須） | **ドキュメント確認（一部）**／未観察 | D-8（クリップボードへ入る）。閉じ方・音・点滅は記述なし |
| SB-7 | 撮影後の通知と編集画面への導線 | 本人の操作観察（必須） | **未観察**（ドキュメントは通知に触れず、計画の記憶と違う可能性） | D-8 |
| SB-8 | 編集画面の機能と操作、未保存で閉じるとき | 本人の操作観察＋ドキュメント | **ドキュメント確認（一部）**／未観察 | D-13、D-14、D-15。未保存で閉じるときは記述なし |
| SB-9 | 保存（Ctrl+S、既定の形式・場所・名前） | 本人の操作観察＋ドキュメント | **ドキュメント確認（一部）**／未観察 | D-9、D-10。既定の形式と名前の付け方は記述なし |
| SB-10 | 文字の読み取りなど付加機能 | 本人の操作観察＋ドキュメント | **ドキュメント確認**／流れは未観察 | D-5（Win+Shift+T）、D-15、D-16、D-17 |
| SB-11 | キー（Esc、Ctrl+C／Z／Y、モード切替、矢印キー） | 本人の操作観察＋ドキュメント | **ドキュメント確認（一部）**／未観察 | D-12。Esc・Ctrl+Z／Y・矢印キーは記述なし（元に戻す／やり直しのボタンはある） |
| SB-12 | 起動キーから暗い画面までの時間 | 実測（計測の道具が要る）。本人の立ち会い | **未観察** | 測り方は 4 節 |
| SB-13 | 本人の貼り付け先に貼った結果 | 本人の操作観察（必須） | **未観察** | — |
| SB-14 | 撮影中の Alt+Tab、Win キー、ロック | 本人の操作観察（必須） | **未観察** | ドキュメントに記述なし |
| SB-15 | 録画の有無、音声、枠と操作の見た目 | 本人の操作観察＋ドキュメント | **ドキュメント確認（有無・マイク・GIF）**／見た目は未観察 | D-2、D-18。この PC には Screen Recordings フォルダが無い（1 節） |
| SB-16 | マルチモニタ・倍率混在での選択 | 本人の操作観察（必須） | **未観察** | ドキュメントに記述なし。この PC は 125％／100％の2枚（environment.md） |
| SB-17 | 撮影が自動でファイルに残るか（場所と設定） | 本人の操作観察（設定画面）＋ドキュメント＋実測 | **ドキュメント確認**＋実測（一部）／設定は未観察 | D-9。Screenshots フォルダに過去の PNG が 376 個（1 節。どの道具かは不明） |

**内訳**

| 状態 | 件数 | 項目 |
|---|---|---|
| 本人の観察で確認済み | 0 | — |
| ドキュメント確認（一部を含む）。観察は未了 | 10 | SB-2、SB-4、SB-5、SB-6、SB-8、SB-9、SB-10、SB-11、SB-15、SB-17 |
| うち、実測でも一部を補ったもの | 3 | SB-2（PrtSc の設定値）、SB-15（録画フォルダ）、SB-17（Screenshots フォルダ） |
| 未観察（ドキュメントにも記述なし、または計画と食い違う） | 7 | SB-1、SB-3、SB-7、SB-12、SB-13、SB-14、SB-16 |

**本人の観察が要る項目**：17 項目すべて。ドキュメント確認の 10 項目も、本人の PC の版での挙動はまだ見ていないため。とくにドキュメントで何も分からない SB-1、SB-3、SB-6（閉じ方・音）、SB-7、SB-12、SB-13、SB-14、SB-16 は観察しか手段が無い。

## 4. SB-12（起動の速さ）の測り方についての注

- PLAN-v2 15.5 は「測り方は G2(a) と同じ」としている。G2(a) は「ホットキーの受信からオーバーレイの表示完了まで」をプログラムで 50 回測る方式で、Snipping Tool の内部の時刻は取れない。Snipping Tool を同じ方法で測るには、**キー入力を合成して送り、画面の変化（暗くなること）を検出する外側からの計測の道具**が要る。この道具はまだ無い（G2(a) の試作で作るか、別に作るかは未決定）。
- 道具が無い間の代わり：観察シートの SB-12 は、スマートフォンのスローモーション撮影（キーボードと画面を同時に写す）で、押した瞬間から暗くなるまでのコマ数を数える方法を書いた。これは目安で、G2(a) の値と同じ精度では比べられない（その旨を記録に残す）。
