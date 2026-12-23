# スクロール撮影の先行事例の調査

- 調査日：2026-12-23。実装と設計書の変更はしていない。
- きっかけ：[改訂した設計](scroll-design.md)（`4c1e919`）は、先行事例を調べずに組み立てたとして差し戻された。
- 差し戻しに伴い、改訂版で求めた 2 つの判断（自動の時間を 10 分に延ばす、取得が遅いまま進める）は取り下げ中。
- この文書は候補と根拠を並べるもの。採用は、作り直した設計で本人が決める。

## 1. 結論

1. **画面取得を先に直す。** Microsoft は、画面からの読み出しを性能の面で勧めていない。連続取得には Desktop Duplication（DXGI）と Windows.Graphics.Capture（WGC）という専用の API がある。ただし S0 の遅さの原因は未特定で、替えれば直るとはまだ言えない。同じ条件で測り比べるのが次の一歩。
2. **「止まるのを待つ」ことに凝りすぎていた。** PixPin と Shottr の手動は、動いている間も撮り続け、続く画像の重なりを比べてつなぐ。ShareX と PicPick は、利用者が変えられる待ち時間を置く。改訂版の「移動量の 90% を待つ」「5〜8 秒待ちを 2 回」にあたる例は見つからなかった。
3. **終わりは、機械の判定と利用者の停止の両方で決める。** 自動で最後まで送る製品も、同じキーや Esc でいつでも止められる。撮影時間の上限を書いた製品は見つからず、上限はどれも**長さ**だった。
4. **つなぎ方（S1）は先行事例と合っている。作り直す理由はない。** 上下の移動だけなら、画素を直接比べて全部のずれを試すのは教科書どおりの方法。あいまいなら棄権するのも、特徴点照合の定番と同じ考え方。ただし「止まった画像」でしか試していないので、2 を採るなら追加試験が要る。
5. **足りなかったのは、失敗した後の続け方。** PixPin は「照合失敗」と出し、最後につながった位置まで戻せば続きから撮れる。S1 は棄権しても直前の状態を保つので、この方式にそのまま合う。

## 2. 調べ方と、読まなかったもの

**ShareX のソースは読んでいない。** 依頼には「実装を読む」とあったが、`PLAN-v2.md` 4 章がこれを禁じている。

- 第 2 条・第 5 条：ShareX は GPL 製品の区分 II。コードを開かない、取得しない、製品名と実装の語を組み合わせて検索しない。
- 第 9 条：調査役が読めるのも、公開情報と、使ってみた結果まで。
- 第 5 条 3：出典が区分 II しかない手法は採用しない。読んでも採用の根拠にはできない。

一度読むと取り消せず、依頼にはこの規則の例外にするとは書かれていないため、公式文書と変更履歴だけを使った。そのため、**ShareX が送る入力の種類、照合の計算、終わりの判定式、待ち時間の既定値は不明**。

ほかの撮影ツールのソースも、来歴が未確認なので開いていない（README と Wiki の文章だけ）。

出典の確かさは次の印で示す。

| 印 | 意味 |
|---|---|
| ◎ | 引用した文、または該当箇所を原文と照合した |
| ○ | 原文を読ませた結果の報告による。自分では照合していない |
| △ | 検索結果の要約だけ。元のページは開いていない、または開けなかった |

本文では、出典にあることを「事実」、この調査での解釈を「**推測**」と書き分ける。

## 3. 既存のツール

### 3.1 一覧

「記載なし」は、読んだ範囲に無いという意味。機能が無いという意味ではない。

| ツール | スクロールの送り方 | 取得と待ち | 終わり・止め方 | つなぎ方 | 失敗したとき |
|---|---|---|---|---|---|
| **ShareX**（Windows） | 自動。18.0.0 で「Scroll method」の選択肢が加わった（中身は記載なし）◎[SX2] | 開始待ち、スクロール後の待ち、スクロール量を設定できる ◎[SX2]。取得 API は記載なし | 「スクロールの終わりに達するまで」◎[SX1]。判定方法は記載なし。同じホットキーで開始と停止 ◎[SX2] | 前の画像と比べ、新しい画像の上を切って下を継ぎ足す ◎[SX1] | 最も近い候補でつなぎ、**黄色**で知らせる。最初の 2 枚が合わなければ止めて**赤** ◎[SX1] |
| **PixPin**（Windows・macOS） | 手動と自動の両方。自動はホイールを模擬 ◎[PX1][PX2] | 送っている間、撮り続けてつなぐ ◎[PX1] | 利用者が完了を押す。自動は同じキーで停止し、ポインターが範囲内にある間だけ動く ◎[PX1]。下端の判定は記載なし | 続く 2 枚の重なりを比べる ◎[PX1] | 「照合失敗」を出す。**最後につながった位置まで戻せば続けられる** ◎[PX1] |
| **Snagit**（Windows・macOS） | 自動と手動。自動は、対応を検出できた窓だけに矢印が出る ◎[SN1] | 記載なし | 手動は Done で終える ○[SN1]。自動の判定は記載なし | 記載なし | **手動への切り替え**を案内 ○[SN2]。Excel でも同じ ○[SN3] |
| **PicPick**（Windows） | 自動。7.7.1 で速度の設定、7.8.0 で 4 方向 ◎[PP1] | 待ち時間の設定あり。既定 100 ms、最小 30 ms という 2011 年の利用者の投稿 ○[PP2] | 記載なし | 記載なし | 途中で画像が変わると止まり、一部だけになるとの投稿 ○[PP2] |
| **FastStone Capture**（Windows） | 自動。窓をクリックするか、範囲を囲んでスクロールバーの下矢印をクリック ◎[FS2] | 5.2 に「Scroll Refresh Time」の設定。意味の説明なし ○[FS1] | 記載なし | 記載なし | 9.5・9.7 で信頼性を改善。内容は記載なし ○[FS1] |
| **Shottr**（macOS） | 自動が既定。手動は別に有効化 ◎[SH] | 速度を設定できる ◎[SH] | 自動は下端で終了、Esc で停止。手動は**約 3 秒動きがなければ完了** ◎[SH] | 続く画像の重なりを画像認識で照合 ◎[SH] | 手動で「速すぎます」と警告し、ゆっくりにすれば追いつく ◎[SH] |
| **Snipaste** | FAQ では未対応の機能として並び、進み具合は別ページという案内 ○[SP] | — | — | — | — |

- Windows 11 の Snipping Tool には、2026 年の複数の記事によるとスクロール撮影がない（△、公式の記載は未確認）。
- Longshot（macOS）も、つながらなければ速度を落とし、つながっていない位置まで戻すよう促す ○[LS]。

### 3.2 失敗の例と、各ツールの対処

| 起きること | 各ツールの対処 | 出典 |
|---|---|---|
| 固定の見出しや入力欄が繰り返し写る | **範囲から外すよう案内する**（ShareX、PixPin）。窓を大きくして撮り直す（Shottr） | ◎[SX1][PX1][SH] |
| 下端の横スクロールバーなど | ShareX は下 50 px を常に無視し、さらに 2 枚を比べて動かない下端を探す設定がある | ◎[SX2] |
| 速すぎて重なりがない | 警告、手前へ戻す、自動に切り替える | ◎[PX1][SH] |
| 動画、GIF、動く広告 | 範囲から外す、止めてから撮る。Shottr は「確実な方法はない」と明記 | ◎[SX1][SH] |
| カーソルを乗せると見た目が変わる | カーソルを内容から離す。ShareX はスクロールバーの上端を勧める | ◎[SX1][PX2] |
| スクロールしたときに読み込む内容 | 先に最後まで送って読み込ませ、上へ戻ってから撮る | ◎[PX1] |
| 独自のスクロールをするアプリで自動がうまくいかない | 手動を使う。Shottr は手動を「はるかに堅実」と説明 | ◎[SH] |
| 撮影中に利用者がホイールを回す | ShareX は範囲内のホイール入力を無視する | ◎[SX2] |
| 操作用の表示が写り込む | 写り込みから除外する。Snagit は 2024.1.0 で対応、PixPin は Windows 10 2004 以降で除外を選べる | ○[SN4] ◎[PX1] |

**推測**：どのツールも、固定部分を完全には自動で処理していない。まず範囲を狭く選ばせ、自動の処理は補助に使っている。

## 4. 画面を速く取り込む方法

### 4.1 画面からの BitBlt が遅い理由

事実：

- Microsoft の DWM の指針は、表示用の DC からの読み書きを、性能が下がるので避けるよう勧めている ◎[DWM]。
- Raymond Chen の説明では、GPU からデータを取り出すのは比較的遅い。さらに、いま表示中の画面のデータは残っていないことがあり、読むたびに画面全体を描き直してから取り出すことになる ◎[RC]。
- `CAPTUREBLT` でカーソルがちらつくという報告が複数ある（△、FFmpeg や個人のプロジェクトの投稿）。

確認できなかったこと：BitBlt の時間を測った公式の数値。

**推測**：取得のたびに GPU の処理待ちが入るなら、対象アプリがスクロールの描画で忙しいときほど遅くなる。S0 の大きなばらつきとは矛盾しないが、証明にはならない。

### 4.2 方式の比較

| | BitBlt（今） | Desktop Duplication | Windows.Graphics.Capture |
|---|---|---|---|
| 渡されるもの | 指定範囲の画素 | モニタ 1 枚分の GPU 画像と、変わった範囲・動いた範囲の一覧 ○[DD1] | モニタまたは窓の GPU 画像 ○[WG1] |
| 更新の知らせ | なし。毎回読む | **新しい画面ができるまで待ち、時間切れなら「更新なし」が返る** ◎[DD2] | 新しい画像ごとに通知 ○[WG1] |
| 範囲だけの取得 | できる | 画像から範囲だけを写せる（`CopySubresourceRegion` の `pSrcBox`）◎[CS] | 同じ方法が使える（**推測**） |
| 開始時の費用（[G2(a)](spikes/g2a.md)、デバイス作成込みの中央値） | ほぼ 0 | 2 回目以降 52 ms、初回 201 ms | 2 回目以降 239 ms、初回 338 ms |
| 表示上の影響 | カーソルのちらつきの報告あり △ | 記載なし | **黄色い枠**が出る。消すにはパッケージのマニフェストで機能を宣言し、許可を得る ○[WG2][WG3]。未パッケージのアプリでの可否は記載なし |
| 注意点 | 上記の遅さ | 同時に使えるのは既定で 4 アプリ ◎[DD3]。画面モードの変更などで作り直しが要る ○[DD2]。回転した画面は回転前の向きで届く ○[DD1] | 窓より大きい部分は切れる ○[WG1] |
| 自分の窓の除外 | S0 で効いた例あり | `WDA_EXCLUDEFROMCAPTURE` の資料は対象 API の名前を挙げていない ○[WDA]。**要実測** | 同じ |

- CPU で読むには、範囲を読み出し用の画像へ写してから `Map` する。写した直後に `Map` すると待ちが生じ、待たずに「まだ」を受け取る指定もある ○[MP][D10]。
- **元の設計が WGC を見送った理由の 1 つは、この用途には弱い。** この時間は開始時に 1 回だけかかる。何十回も撮るスクロール撮影では目立たない（**推測**）。

### 4.3 速さの実例

| 数値 | 条件 | 確かさ |
|---|---|---|
| 平均 239 fps（240 Hz の画面） | DXcam（Desktop Duplication）。Ryzen 9 5900X と RTX 3090 | ○[DX]、作者の測定 |
| GDI 16 ms → DXGI 2.9 ms | 1080p、同じ PC | △ 個人の投稿 |
| GDI 中央値 約 48 ms → DXGI 約 2.3 ms（p95 は最大 約 24 ms） | 1080p。更新なしの呼び出しも含む | △ 同上 |
| GDI 55〜60 ms → DXGI 2〜9 ms | 7,680 × 2,160 | △ 同上 |

**注意**：投稿にある GDI は 13〜60 ms ほど。S0 の平均 121 ms・317 ms は、**GDI としても遅い**。範囲はそれらの画面より小さい。アプリの描画負荷、PC の状態、測り方が影響している可能性がある（**推測**）。GDI を含む全方式を同じ条件で測り、CPU と GPU の負荷も記録する必要がある。

### 4.4 使える Rust のクレート

| クレート | ライセンス | 内容 | 台帳 | 見立て |
|---|---|---|---|---|
| `windows-capture` 2.0.1（2026-08-08） | MIT | WGC と Desktop Duplication の両方。枠・カーソル・更新間隔・変わった範囲の設定あり。範囲指定の記載なし ○[WC] | **登録済み、`allow`** | 1 つで両方を試せる。`windows` 0.62.2 などが付く |
| `windows` 0.101.0 | MIT OR Apache-2.0 | Microsoft の公式。COM と WinRT を直接呼べる | **登録済み、`allow`**。[試作](spikes/g2a.md)でも使用 | 必要な分だけ自分で組む |
| `xcap` 0.11.0（2026-12-22） | Apache-2.0 | README では DXGI が既定。範囲指定あり ○[XC] | 未登録。登録済みの 0.10.2 は GDI が既定（G2(a) で確認） | 出たばかり。docs.rs の文書生成も失敗している |
| `dxgi-capture-rs` 1.2.2 | MIT | Desktop Duplication だけ。変わった範囲も取れる ○[DR] | 未登録 | 範囲指定の記載なし |
| `win_desktop_duplication` 0.10.11 | MIT OR Apache-2.0 | 2024-08 から更新なし ○[WD] | 未登録 | 優先度は低い |
| `scrap` 0.5.0 | MIT | 2018 年から更新なし ○[SC] | 未登録 | 使わない |

- 今の `windows-sys` は関数の宣言だけで、COM の包みは含まない ◎[WS]。どの方式でも依存の追加（または自作の定義）が要る。
- `crates/features` で G3 前に認められた外部依存は `rqrr` だけ。**追加には本人の判断が要る**。

## 5. 画像をつなぐ方法

### 5.1 使われている方法

| 方法 | 事実 | この用途との相性（推測） |
|---|---|---|
| 画素を直接比べる | Szeliski の解説では、全部のずれを試すのが最も単純で、粗い画像から絞り込むと速い。続きのビデオ画像なら通常うまくいくが、一部だけ重なる写真のパノラマでは失敗が多い ◎[SZ] | **よく合う**。上下の移動だけで、続きの画像だから |
| 特徴点 | 写真のパノラマで主流 ◎[SZ]。スマートフォンの画面録画をつなぐ 2025 年の論文も、ORB 特徴点と中央値で縦のずれを求める ◎[FC] | 使えるが、回転や拡大への強さは要らない |
| テンプレート照合（正規化相互相関） | 明るさの変化に強い ○[LW]。OpenCV は一番良い 1 点を選ぶ手順を示す △[CV] | 1 点だけでは、あいまいさが分からない |
| 位相相関 | 繰り返し模様では山が複数出てあいまいになる ○[PC]。OpenCV の `response` は、山が複数だと小さくなる △[CV] | 候補の検算には使える |

重なりの大きさは、Applitools（Web 画面の試験）の既定が 50 px △[AP]。ほかのツールは記載なし。

### 5.2 S0・S1 で困った点と、先行事例の答え

| 困った点 | 先行事例 | S1 の今 |
|---|---|---|
| **繰り返し模様** | 特徴点では、1 位と 2 位の差が小さい候補を捨てる。Lowe は比 0.8 で誤りの 90% を除き、正解の損失は 5% 未満 ◎[LO]。論文 FC-MIR は 0.5 ◎[FC]。Szeliski は「万能の解はない」とし、画素での再確認と、**動きの予想など用途ごとの知識**を勧める ◎[SZ] | 離れた候補や差の小さい候補があれば棄権。画素での再確認もする。**動きの予想は使っていない** |
| **固定の帯** | 範囲から外させる（3.2）。FC-MIR は、2 枚に共通する上下の帯を先に外し、**つなぎ終わってから付け直す** ◎[FC] | 先に外す点は同じ。付け直さない |
| **少しだけの移動** | PixPin は送っている間ずっと撮る ◎[PX1]。そのため少しの移動が普通に起きるはず（**推測**）。最小値の記載なし | 2 枚だけの試験は 1〜479 px を含み、誤り 0。**連続試験は 1 回 120〜429 px**（失敗時はその半分と 4 分の 1）で、小さい移動が何度も続く場合は未確認 |
| **止まったと思ったらまた動く** | 動いている間もつなぐ方式では、次の画像で続きをつなぐだけ（**推測**）。待つ方式では待ち時間を延ばす設定がある | 止まった位置での 2 枚を受け取る前提 |
| **重なりなし** | PixPin は「照合失敗」、ShareX は最初の 2 枚なら停止 ◎[PX1][SX1] | 350 組すべてつながず停止 |

### 5.3 S1 の結果は先行事例と合うか

**合っている点**

- 画素の直接比較、粗い検索から細かい確認への 2 段階、固定部分の先取り、2 位との差による棄権。どれも上の資料に対応するものがある。
- 「誤ってつなぐより止める」方針は、PixPin と同じ側。

**違う点**

- ShareX は、合わないときも最も近い候補でつなぎ、黄色で知らせる。S1 は止まる。**S1 の方が慎重**で、設計の合格条件「誤ってつないだ件数 0」に合う。
- 代わりに、S1 は 210 回中 69 回、途中で止まる。先行ツールのような「戻して続ける」案内がないと、使い勝手は劣る。

**まだ言えないこと**

- 誤り 0 は合成画像での結果で、実際のアプリでは未確認。ほかのツールは誤りの率を公表していないので、精度の優劣は比べられない。
- 動いている途中の画像と、小さい移動が何度も続く場合は試していない。

## 6. 静止と終わりの判断

### 6.1 静止

| やり方 | 例 |
|---|---|
| **決まった時間を待つ。長さは利用者が変えられる** | ShareX の Scroll delay ◎[SX2]、PicPick の待ち時間 ○[PP2] |
| **待たずに撮り続け、合ったものをつなぐ** | PixPin ◎[PX1]、Shottr の手動 ◎[SH] |
| **続けて 2 回、同じ画像になるまで待つ。上限時間つき** | Playwright の画面比較 ◎[PW]。操作の前にも、位置が 2 フレーム続けて同じかを見る ○[PA] |

- Playwright は、比較の前にアニメーションを止める ○[PW]。他のアプリを外から撮る Kakitashi にはできない。
- 元の設計の「続けて 2 回同じなら静止」は、Playwright と同じ考え方だった。S0 で崩れたのは考え方ではなく、「50 ms ごとに撮れる」「1.5 秒で必ず動く」という前提（**推測**）。
- Desktop Duplication なら、「更新なし」の返事と変わった範囲の一覧を、静止の手がかりに使える（**推測**。実例の文書は見つかっていない）。変わっていない画素が範囲に含まれることもあるので ○[DD4]、画素での確認は残す。

### 6.2 終わり

| やり方 | 例 |
|---|---|
| 送っても画像が変わらない | ShareX は「変化があれば」継ぎ足し、終わりまで続ける ◎[SX1]。判定の詳細は記載なし |
| 一定時間、動きがない | Shottr の手動、約 3 秒 ◎[SH] |
| 利用者が完了を押す | PixPin ◎、Snagit の手動 ○ |
| アプリに位置を聞く | UI オートメーションはスクロール位置を 0〜100 で持ち、スクロールできないときは −1 ○[UA]。対応はアプリ次第。撮影ツールでの使用例は見つからなかった |
| アプリが「範囲外」と答える | Android の長いスクリーンショット ○[AN]。Windows に同じ仕組みは見つからなかった |

- Shottr は、動く要素があると**早く終わりすぎる、または終わりを過ぎても続ける**ことを認めている ◎[SH]。終わりの自動判定は、実績のある製品でも完全ではない。
- 5〜8 秒の待ちを 2 回行う例は見つからなかった。

### 6.3 上限と、撮影中の操作

| 項目 | 例 |
|---|---|
| 長さ | PixPin は 29,000 px で警告し、以後は保存だけ。PNG は 200 万 px まで ◎。Shottr は設定で最大 400,000 px ◎ |
| 時間 | **記載した製品は見つからなかった** |
| 止め方 | 開始と同じキー（ShareX、PixPin の自動）、Esc（Shottr） ◎。PixPin の Esc は破棄 ◎ |
| 経過の表示 | つないだ結果をその場で見せる（PixPin ◎、PicPick 7.6.2 以降 ◎） |
| 撮影中の切り取り | PixPin は、いまの位置より前や後を切れる ◎ |
| 開始位置 | ShareX は先頭へ自動で戻す設定がある ◎。FastStone は先頭に合わせてから始めるよう案内 ◎[FS2] |

## 7. まとめ

### 7.1 採る

| 方法 | 理由 |
|---|---|
| **連続取得向けの API を先に比べる**（BitBlt、Desktop Duplication、WGC） | 専用の仕組みがあり、更新の有無も分かる。`windows-capture` と `windows` は台帳で許可済み |
| **撮り続けて、重なったものをつなぐ**方式を第一候補にする | PixPin と Shottr の実例。止まる時刻を当てなくてよく、手動と自動で同じ処理を使える。速い取得が前提 |
| 自動が使えないときの、**短い待ち時間＋利用者による調整** | ShareX と PicPick の実例。取得が速くならなかったときの代わりにもなる |
| **手動を対等な選択肢にする** | Snagit、PixPin、Shottr が用意し、難しいアプリでは手動を勧めている |
| **照合失敗の表示と、戻して続ける操作** | PixPin の実例。S1 の棄権の弱点を補う |
| **途中結果の表示と、いつでも完了** | 終わりの判定を間違えても、利用者がその場で直せる |
| 範囲から固定部分を外す案内 | どのツールでも最初の対策。S1 の自動の切り落としは補助として残す |
| **S1 をそのまま使う** | 5.3 のとおり |

### 7.2 採らない

| 方法 | 理由 |
|---|---|
| 移動量の 90% を待つ、5〜8 秒待ちを 2 回 | 先行事例がない。取得の遅さを前提にした対策だった |
| 自動の時間を 10 分に延ばす | 時間の上限の実例がない。長さの上限と停止操作が一般的 |
| 「全体が 25% 以上縮めば依存を諮る」という基準 | 根拠のない独自の数値だった。実測を見て決める |
| 合わなくても最も近い候補でつなぐ（ShareX） | 設計の合格条件（誤ったつなぎ 0）に反する |
| S1 を特徴点の方式へ作り直す | 上下移動だけなら利点が小さく、依存が増える |
| ページの作りを変えて固定部分を消す（Applitools △[AP]） | 他のアプリの中身には触れない |

### 7.3 これまでの設計との違い

| 項目 | 元の設計（`d636e95`） | 差し戻された改訂（`4c1e919`） | 調査を受けた方向 |
|---|---|---|---|
| 取得 | GDI で始める | GDI のまま、遅さに合わせる | 3 方式を測ってから決める |
| つなぐ条件 | 続けて 2 回同じなら静止 | 移動量の 90% が現れたら次へ | 撮り続けて重なったらつなぐ。だめなら待ち時間方式 |
| 終わり | 動かなければ送り直し | 長い待ちを 2 回 | 変化なしの短い確認＋いつでも完了 |
| 手動 | 予備 | 予備 | 最初から選べる |
| 失敗後 | 手動では戻して続ける | 同じ | 自動でも同じ操作で続ける |
| 上限 | 長さと 3 分 | 長さと 10 分 | 長さが中心。時間の上限は設けないか、安全のためだけ |
| つなぎ方 | 自作の試作 | S1 | S1。動いている画像の試験を足す |

「自動が基本で、手動は予備」「長い画像は今の編集画面で開く」「固定部分は切り落として知らせる」は本人が決定済み。手動の扱いだけは、調査結果と少しずれる（7.5 の 3）。

### 7.4 設計の前に確かめること

1. **取得の比較**：BitBlt（`CAPTUREBLT` の有無）、Desktop Duplication、WGC を、同じ PC・同じ範囲・同じスクロールで測る。時間、更新の間隔、CPU と GPU の負荷、`WDA_EXCLUDEFROMCAPTURE` の効き、枠の有無を記録する。実画面を使うので、`PLAN-v2.md` 17.2 の時間枠と開始の了承が要る。
2. **S1 の追加試験**（画面は不要）：1〜119 px の移動が何度も続く場合、動いている途中の画像、確認用の 2 枚目がない場合。誤り 0 を保てるか。
3. **動きの予想を足す効果**（画面は不要）：送った量から外れる候補を捨てると、全行が同じ表で棄権を減らせるか。誤りが 1 件でも出れば採らない。

### 7.5 作り直した設計の後で、本人の判断が要ること

1. **依存の追加**：Desktop Duplication か WGC を使う場合。`windows` を直接使うか、`windows-capture` を使うか。
2. **黄色い枠**：WGC を選び、枠を消せない場合に受け入れるか。
3. **手動の位置づけ**：予備のままにするか、最初に選べるようにするか。
4. **固定の見出しを 1 回だけ残すか**：いまの決定は切り落とし。FC-MIR のように、つないだ後で上下に 1 回だけ付ける方法もある。
5. **長さの上限**：いまは 32,000 px。PixPin のように、超えたら保存だけにする方法もある。
6. **ShareX のソースを読む例外を認めるか**：推奨は**認めない**。採用の根拠にできず、読んだセッションは実装に関われなくなる。

取り下げ中の 2 つの判断は、このまま不要になる見込み。

## 8. 確認できていないこと

- ShareX の内部の動き（2 章）と、各ツールを実際に使ったときの挙動。
- S0 の取得が遅かった原因。Desktop Duplication と WGC の、この PC での速さ。
- PicPick、FastStone、Snagit の終わりの判定、つなぎ方、固定部分の扱い。
- 開けなかったページ：Applitools のヘルプ、OpenCV の文書、FastStone の変更履歴の転載（いずれも 403）、Snipaste の文書サイトと GoFullPage（本文が空）。
- 長いスクリーンショットをつなぐ方法の特許が、検索結果に出た（例：US 10,719,926）。中身は読んでおらず、権利の問題があるかは不明。公開前に確認するかは別の判断になる。

## 9. 出典（2026-12-23 閲覧）

**ツール**

- **[SX1]** ShareX Scrolling screenshot — <https://getsharex.com/docs/scrolling-screenshot.html>
- **[SX2]** ShareX Changelog（16.0.0、16.1.0、17.0.0、18.0.0）— <https://getsharex.com/changelog.html>
- **[PX1]** PixPin Long screenshots — <https://pixpin.com/docs/capture/long-capture>
- **[PX2]** PixPin FAQ — <https://pixpin.com/docs/start/faq>
- **[SN1]** Snagit Scrolling capture — <https://www.techsmith.com/learn/tutorials/snagit/scrolling-capture/>
- **[SN2]** Snagit、失敗時の対処 — <https://support.techsmith.com/hc/en-us/articles/203731338>
- **[SN3]** Snagit と Excel — <https://support.techsmith.com/hc/en-us/articles/203731478-Microsoft-Excel-and-Snagit-Automatic-Scrolling-Capture-Problem>
- **[SN4]** Snagit、操作表示の写り込み — <https://support.techsmith.com/hc/en-us/articles/4407009878029-Scrolling-Preview-Window-and-Control-Bar-is-Captured-by-Snagit>
- **[PP1]** PicPick Changelog（7.6.2、7.7.1、7.8.0）— <https://picpick.app/en/changelog>
- **[PP2]** 利用者の投稿（2011 年）— <https://www.techsupportalert.com/freeware-forum/freeware-installation-and-usage/6094-picpick-steps-to-capture-scroll-down.html>
- **[FS1]** FastStone Capture — <https://www.faststone.org/FSCaptureDetail.htm>
- **[FS2]** FastStone Capture 6.9 Tutorial、24〜26 ページ — <https://www.faststonesoft.net/DN/FSC_Tutorial.pdf>
- **[SH]** Shottr Scrolling Capture — <https://shottr.cc/kb/scrollingcapture>
- **[SP]** Snipaste FAQ — <https://www.snipaste.com/faq.html>
- **[LS]** Longshot の比較記事（開発元による）— <https://longshot.chitaner.com/blog/scrollcapture_compare_with_other>

**画面取得**

- **[DWM]** DWM の性能の指針 — <https://learn.microsoft.com/en-us/windows/win32/dwm/bestpractices-ovw>
- **[RC]** Raymond Chen、2021-12-23 — <https://devblogs.microsoft.com/oldnewthing/20211223-00/?p=106050>
- **[DD1]** Desktop Duplication API — <https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api>
- **[DD2]** AcquireNextFrame — <https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-acquirenextframe>
- **[DD3]** DuplicateOutput — <https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput>
- **[DD4]** DXGI_OUTDUPL_FRAME_INFO — <https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_frame_info>
- **[WG1]** Screen capture — <https://learn.microsoft.com/en-us/windows/uwp/audio-video-camera/screen-capture>
- **[WG2]** IsBorderRequired — <https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.isborderrequired>
- **[WG3]** RequestAccessAsync — <https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscaptureaccess.requestaccessasync>
- **[WDA]** SetWindowDisplayAffinity — <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity>
- **[CS]** CopySubresourceRegion — <https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-copysubresourceregion>
- **[MP]** ID3D11DeviceContext::Map — <https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-map>
- **[D10]** 読み出しと待ち（Direct3D 10 の資料）— <https://learn.microsoft.com/en-us/windows/win32/direct3d10/d3d10-graphics-programming-guide-resources-mapping>
- **[DX]** DXcam の README — <https://github.com/ra1nty/DXcam>
- 個人の投稿の数値（△）：約 48 ms と約 2.3 ms は GitHub `manaflow-ai/cmux` #42961。ほかの 2 組は検索要約に投稿名がなく、どのページの値か特定していない。いずれもページは開いていない

**クレート**

- **[WC]** <https://docs.rs/crate/windows-capture/latest>
- **[XC]** <https://docs.rs/crate/xcap/latest>
- **[DR]** <https://docs.rs/dxgi-capture-rs/>
- **[WD]** <https://docs.rs/win_desktop_duplication/latest/win_desktop_duplication/>
- **[SC]** <https://crates.io/api/v1/crates/scrap>
- **[WS]** <https://docs.rs/crate/windows-sys/latest>

**つなぎ方・判定**

- **[SZ]** Szeliski, Image Alignment and Stitching: A Tutorial、3.1、3.2、4.4、5.3 — <https://people.cs.umass.edu/~elm/Teaching/Docs/Image%20Align%20Szel.pdf>
- **[LO]** Lowe, Distinctive Image Features from Scale-Invariant Keypoints（2004）、7.1 — <https://www.cs.ubc.ca/~lowe/papers/ijcv04.pdf>
- **[FC]** FC-MIR（2025、プレプリント）、3.2.2 — <https://arxiv.org/pdf/2512.19107>
- **[LW]** Lewis, Fast Normalized Cross-Correlation — <http://scribblethink.org/Work/nvisionInterface/nip.html>
- **[PC]** Phase correlation — <https://en.wikipedia.org/wiki/Phase_correlation>
- **[CV]** OpenCV [テンプレート照合](https://docs.opencv.org/4.x/de/da9/tutorial_template_matching.html)、[phaseCorrelate](https://docs.opencv.org/4.x/d7/df3/group__imgproc__motion.html)
- **[AP]** Applitools [ヘルプ](https://help.applitools.com/hc/en-us/articles/360007188071-Using-CSS-transition-with-Applitools-as-an-alternative-to-standard-scrolling)、[講座](https://testautomationu.applitools.com/applitools-selenium-java-2/chapter1.html)
- **[PW]** Playwright toHaveScreenshot — <https://playwright.dev/docs/api/class-pageassertions>
- **[PA]** Playwright Actionability — <https://playwright.dev/docs/actionability>
- **[UA]** UI オートメーションのスクロール — <https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-implementingscroll>
- **[AN]** Android ScrollCaptureCallback — <https://developer.android.com/reference/android/view/ScrollCaptureCallback>
