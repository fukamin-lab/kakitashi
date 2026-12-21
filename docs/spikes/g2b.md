# G2(b) EDIT 入力と確定描画のずれ

- 試作：`spikes/g2b-text/`（計画 PLAN-v2 3.4 (b)）
- 測定日：2026-12-21（JST、21:40〜21:55 ごろ）。生データ：`docs/spikes/g2b/`
- 実行者の種別：**エージェント**＝このセッション（Claude Code、対話セッション 1 の中のプロセス）。**窓は一度も表示していない**（親を非表示のまま EDIT を作り、位置は `EM_POSFROMCHAR`、見た目は `WM_PRINTCLIENT` で取る。17.2「隠し起動」）。キー入力は送っていない。**本人**＝本人の操作が要るもの。

## 結論

- **拡大率 1（オーバーレイの等倍）では、GDI（EDIT と同じ HFONT）がずれ 0 px**（Yu Gothic UI・Segoe UI の全条件。Meiryo の英字だけ、文書 60〜96 px の大きい字で最大 3 px）。**DirectWrite を GDI 互換のレイアウト（`CreateGdiCompatibleTextLayout`＋行送りを EDIT の `tmHeight` に固定）で使うと、Yu Gothic UI・Meiryo で 0 px**（絵文字の行だけ 16 px）。通常の DirectWrite（自然な字送り）は最大 9.3 px、cosmic-text は最大 9.3 px（字幅を整数に丸める設定で 3 px）。
- **Segoe UI を基本フォントにすると、漢字の代替フォントが方式ごとに違う**：EDIT と GDI は Meiryo UI（SystemLink）、DirectWrite は Yu Gothic UI、cosmic-text は Microsoft YaHei UI（**中国語の字形**。「直」で目視確認）。GDI 以外は EDIT と字の位置が 100 px 以上ずれる。**cosmic-text は既定の代替では「中国語字形の混入なし」を満たさない。**
- **拡大率 0.5 と 2 では、全方式が下限（3 px）を割る**（文書 px 換算で 0.5 は 24〜54 px、2 は 3.6〜26.5 px）。計画の規定により、この場合は「入力の間だけ等倍表示に切り替える」を仕様とし、G3 は通せる（下限の定義が「拡大率 1 で 3 px 超」のため）。
- 初期化：GDI 19.3 ms／+0.2 MiB、DirectWrite のレイアウトだけ 7.5 ms／+0.25 MiB は合格線（50 ms・10 MB）内。D2D の描画先を作ると、ソフトウェア描画で 85.9 ms／+4.5 MiB、既定（ハードウェア）で 279 ms／+30.9 MiB。cosmic-text（システムフォントの読み込み）は 289.5 ms。
- IME の切り離し（`ImmAssociateContextEx`）は機械で確認できた。**変換中の Esc は未実施（本人）。**
- 方式は決めていない（ADR-003 は G3 で本人と決める）。

## 環境

| 項目 | 値 |
|---|---|
| OS | Windows 11 Pro 10.0.26300（x64） |
| モニタ | 1920×1080 125％（主）＋1920×1080 100％。ただし本試作は**窓を出さず**、倍率は「文書 px＝論理サイズ × 倍率」として数値で与えた（モニタの DPI には依存しない） |
| GPU | Intel Graphics |
| 依存 | windows 0.101.0、cosmic-text 0.19.0、tiny-skia 0.12.0、png 0.18.1（G0 台帳の部分集合、`spikes/check_lock_subset.py` で OK） |

## 試験条件

- 文字列 6 種（`spikes/g2b-text/src/main.rs` の `strings()`）：日本語のみ（ja）、英数字（en）、日英混在（mix）、記号（sym）、絵文字（emoji）、改行あり 3 行（multi）。
- フォント：Yu Gothic UI、Meiryo、Segoe UI。
- 論理サイズ 12・16・24・36・48 px × 倍率 100・125・150・200％（文書 px＝論理 × 倍率、12〜96 px）。
- 拡大率（編集ウィンドウ）0.5・1・2：EDIT のフォントは `round(文書 px × 拡大率)` の整数 px。EDIT の位置を拡大率で割って文書 px に直し、確定描画（文書 px）と比べる。
- EDIT：`ES_MULTILINE`、自動の折り返しなし、余白 0（`EM_SETMARGINS`）。
- 比べた方式（計 5）
  - `gdi`：EDIT と同じ HFONT、`GetTextExtentExPointW` で字の位置、`ExtTextOutW` で描画。
  - `dwrite-natural`：`CreateTextLayout`（自然な字送り）。
  - `dwrite-gdiclassic`：`CreateGdiCompatibleTextLayout`＋`SetLineSpacing(UNIFORM, tmHeight, tmAscent)`。
  - `cosmic-text`：既定の設定。
  - `cosmic-text-hinted`：`Hinting::Enabled`（字幅を整数に丸める）＋行の高さを `tmHeight` に。
- 組み合わせの総数：5 方式 × 3 フォント × 6 文字列 × 5 サイズ × 4 倍率 × 3 拡大率 = **5,400**（`g2b-measure.tsv`）。
- 測った量（すべて文書 px）：(i) 行の先頭の字の x のずれ（line_start）、(ii) 各字の x のずれの最大（char_max）、(iii-a) 各行のベースラインの y のずれの最大（baseline）、(iii-b) 行送りのずれの最大（pitch）。絵文字の異体字セレクタ（U+FE0F）・ZWJ・結合文字など、字の塊の内側の文字は比較から除いた（単独の位置を持たないため）。

## コマンド

```
cd spikes
cargo build --offline --release -p g2b-text
target/release/g2b-text measure   ../docs/spikes/g2b
target/release/g2b-text samples   ../docs/spikes/g2b
target/release/g2b-text glyph     ../docs/spikes/g2b
target/release/g2b-text initbench ../docs/spikes/g2b
target/release/g2b-text ime       ../docs/spikes/g2b
```

## 結果

### ずれ（拡大率 1）：方式 × フォント × 文字列の最大（char_max／baseline／pitch、px）

全サイズ・全倍率の最大。line_start は全条件で 0。実行者：エージェント。

| 方式 | フォント | ja | en | mix | sym | emoji | multi |
|---|---|---|---|---|---|---|---|
| gdi | Yu Gothic UI | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 |
| gdi | Meiryo | 0/0/0 | **3**/0/0 | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 |
| gdi | Segoe UI | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 |
| dwrite-gdiclassic | Yu Gothic UI | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 | **16**/0/0 | 0/0/0 |
| dwrite-gdiclassic | Meiryo | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 |
| dwrite-gdiclassic | Segoe UI | 125/0/0 | 0/0/0 | 78/0/0 | 37/0/0 | 30/0/0 | 52/0/0 |
| dwrite-natural | Yu Gothic UI | 2.2/1.5/0 | 9.3/1.5/0 | 4.0/1.5/0 | 4.3/1.5/0 | 19.9/1.5/0 | 3.2/6.3/2.4 |
| dwrite-natural | Meiryo | 0/0.4/0 | 7.7/0.4/0 | 3.7/0.4/0 | 4.2/0.4/0 | 4.0/1.7/0 | 3.3/1.3/0.5 |
| dwrite-natural | Segoe UI | 123.9/1.5/0 | 9.3/1.5/0 | 78.7/1.5/0 | 36.8/1.5/0 | 29.1/1.5/0 | 51.6/6.3/2.4 |
| cosmic-text | Yu Gothic UI | 2.2/0.8/0 | 9.3/0.8/0 | 4.0/0.8/0 | 4.3/0.8/0 | 19.9/0.8/0 | 3.2/0.8/0 |
| cosmic-text | Meiryo | 0/0.4/0 | 7.7/0.4/0 | 3.7/0.4/0 | 4.2/0.4/0 | 4.0/0.4/0 | 3.3/0.4/0 |
| cosmic-text | Segoe UI | 265.5/2.5/0 | 9.3/0.8/0 | 132.7/0.8/0 | 184.0/0.8/0 | 29.1/0.8/0 | 51.0/2.5/3.0 |
| cosmic-text-hinted | Yu Gothic UI | 0/0.8/0 | 3.0/0.8/0 | 1.0/0.8/0 | 0/0.8/0 | 16.0/0.8/0 | 1.0/0.8/0 |
| cosmic-text-hinted | Meiryo | 0/0.4/0 | 2.0/0.4/0 | 1.0/0.4/0 | 0/0.4/0 | 0/0.4/0 | 0/0.4/0 |
| cosmic-text-hinted | Segoe UI | 265/2.5/0 | 3.0/0.8/0 | 133/0.8/0 | 185/0.8/0 | 30/0.8/0 | 51/2.5/3.0 |

注
- Segoe UI の行の大きな値は、漢字・記号・絵文字の**代替フォントが方式ごとに違う**ことによる（下の「代替フォントの字形」）。
- GDI の Meiryo 英字 3 px は、文書 60〜96 px の大きい字だけで出る（`g2b-measure.tsv` で確認できる）。
- dwrite-gdiclassic の Yu Gothic UI 絵文字 16 px の原因は調べていない（不明）。絵文字の代替（Segoe UI Emoji）の字幅の扱いが EDIT と違う可能性がある（推定）。

### ずれ（拡大率 0.5・2）：方式 × フォントの char_max の最大（文書 px 換算）

| 方式 | 0.5：YGUI／Meiryo／Segoe | 2：YGUI／Meiryo／Segoe |
|---|---|---|
| gdi | 43／54／46 | 21.5／9.5／26.5 |
| dwrite-gdiclassic | 43／54／100 | 12.5／9.5／127.5 |
| dwrite-natural | 39.8／46.6／101.2 | 7.6／3.6／126.4 |
| cosmic-text | 39.8／46.6／288.5 | 7.6／3.6／263.0 |
| cosmic-text-hinted | 43／54／288 | 15／9.5／262.5 |

拡大率 0.5・2 ではベースラインも最大 11 px（0.5）・5.5 px（2）ずれる（`g2b-measure-summary.tsv`）。EDIT の整数 px のフォントは等倍の字幅の 0.5 倍・2 倍にならない（計画の懸念のとおり）。

### 代替フォントの字形（中国語字形の混入）

`g2b-text glyph`：「直・骨・海・誤・画・今・写」を各方式で描き、参照フォント 9 種（Yu Gothic UI、Meiryo UI、Meiryo、MS UI Gothic、Microsoft YaHei UI、SimSun、Microsoft JhengHei UI、PMingLiU、Malgun Gothic）で描いた字と画素の差の和（SAD）で一番近いものを選ぶ（`g2b-glyph.tsv`）。

| 方式（基本フォント Segoe UI） | 一番近い参照 | 判定 | 確認手段 |
|---|---|---|---|
| EDIT・GDI | Meiryo UI（SystemLink の代替。字の大きさは縮む） | 日本語字形 | SAD＋レジストリ `FontLink\SystemLink`（Segoe UI）の読み取り |
| DirectWrite | Yu Gothic UI（SAD 0 の一致） | 日本語字形 | SAD |
| cosmic-text | Microsoft YaHei UI | **中国語字形** | SAD＋「直」の画像の目視（`g2b-glyph-cosmic-text-SegoeUI-fallback-直.png`） |

注（数値の限界）：「画」「写」で Malgun Gothic が SAD 0 になる行は、Malgun Gothic にこの字が無く、参照の側も代替で描かれたための見かけの一致（判定から除く）。PMingLiU はこの PC に入っていない。Tahoma・Arial を基本にした行（EDIT だけ追加で測った）は参考。

### 初期化時間とメモリ増分（`g2b-init.tsv`、方式ごとに新しいプロセスで 7 回）

| 方式 | 中央値 ms（p95） | Private 増分 中央値 MiB | 判定（50 ms・10 MB） |
|---|---|---|---|
| gdi（HFONT＋メモリ DC＋DIB） | 19.34（20.17） | 0.20 | 合格線内 |
| dwrite-layout（ファクトリ＋レイアウト） | 7.50（7.97） | 0.25 | 合格線内 |
| dwrite-d2d-sw（＋D2D の DC 描画先、ソフトウェア） | 85.93（109.13） | 4.48 | 時間が合格線外 |
| dwrite（＋D2D の DC 描画先、既定＝ハードウェア） | 279.42（301.81） | 30.86 | 合格線外 |
| cosmic-text（`FontSystem::new()`＝システムフォントの読み込み） | 289.50（296.63） | 0.12（作業セット +1.26） | 時間が合格線外 |
| edit（EDIT の作成） | 27.99（30.58） | 0.39 | 参考 |

注：計画の (1) は「GDI 相互運用のビットマップ描画先で DIB に描く」だが、試作は **D2D の DC 描画先（`CreateDCRenderTarget`、カラー絵文字を有効）**で DIB に描いた（逸脱。費用の傾向は近いと推定するが未確認）。

### カラー絵文字

| 方式 | 結果 | 確認手段 |
|---|---|---|
| GDI・EDIT | 単色（輪郭だけ） | 見本画像の目視 |
| DirectWrite（D2D、`ENABLE_COLOR_FONT`） | カラー | 同上 |
| cosmic-text | カラー | 同上 |

GDI の描画はアルファを持たない（不透明の背景の上でだけ正しい）。透過の扱いの評価は行っていない。

### IME の切り離し（`g2b-ime.tsv`）

| 手順 | 親の入力コンテキスト | EDIT の入力コンテキスト |
|---|---|---|
| 初期 | あり | あり |
| `ImmAssociateContextEx(親, NULL, IACE_CHILDREN)` | なし | なし |
| `ImmAssociateContextEx(EDIT, NULL, IACE_DEFAULT)` | なし | あり |
| `ImmAssociateContextEx(EDIT, NULL, 0)` | なし | なし |

実行者：エージェント（`ImmGetContext` の有無だけを機械で確認。窓は非表示）。「EDIT のときだけ IME を有効にする」の仕組みは API の上で成り立つ。

## U1 への入力（見本画像）

合成背景（上半分が明るい UI 風、下半分が暗い配色、右に市松）の上に、各方式で同じ 6 行を描いた画像。

- `docs/spikes/g2b/g2b-sample-gdi.png`
- `docs/spikes/g2b/g2b-sample-dwrite-natural.png`
- `docs/spikes/g2b/g2b-sample-dwrite-gdiclassic.png`
- `docs/spikes/g2b/g2b-sample-cosmic-text.png`
- `docs/spikes/g2b/g2b-sample-cosmic-text-hinted.png`
- 入力中の EDIT の見た目：`docs/spikes/g2b/g2b-sample-edit-input.png`
- EDIT と確定描画の重ね合わせ（左 420 px を 3 倍に拡大。EDIT のインクは赤、確定描画のインクはシアン、重なった所は黒）：`docs/spikes/g2b/g2b-overlay-*.png`（Yu Gothic UI 24 px の拡大率 0.5・1・2、Meiryo 16 px、Segoe UI 16 px）
- 字形：`docs/spikes/g2b/g2b-glyph-*-SegoeUI-fallback-直.png`

## 未実施の項目と理由

| 項目 | 状態 | 理由 |
|---|---|---|
| 変換中の Esc（未確定の文字があるときの Esc が IME に届き、入力が消えない） | 未実施（本人） | 実際の IME で変換中の状態を作るにはキー入力が要る。本人のキーボードと IME に触れるので、17.2 の了承と本人の操作が要る |
| 前面を持っている間に Esc のホットキーが登録されていないこと（6.2 R5） | 未実施 | 本体の設計（登録の時機）を試作に作り込んでいない。窓を前面に出す必要もある |
| IME ON のまま単一キーでツールを切り替えられるか | 未実施（本人） | 同上（実際のキー入力が要る） |
| 実画面の DPI での確認（窓を出して倍率の違うモニタへ動かす） | 未実施（要対話セッション） | 窓を出さない方式で測ったため。倍率は数値で与えた |
| 透過背景への描画（GDI のアルファ） | 未実施 | 計画の測る項目に明記がなく、時間の都合で後回し |

## 合格線・下限への判定（拡大率 1）

| 合格線 | gdi | dwrite-gdiclassic | dwrite-natural | cosmic-text | cosmic-text-hinted |
|---|---|---|---|---|---|
| 先頭の字 1 px 以下 | 合格（0） | 合格（0） | 合格（0） | 合格（0） | 合格（0） |
| 各字の最大 2 px 以下 | YGUI・Segoe 合格、Meiryo 英字の大きい字で 3 px（不合格） | YGUI・Meiryo 合格（絵文字の行を除く。絵文字は 16 px）、Segoe 不合格 | 不合格（最大 9.3） | 不合格（最大 9.3） | Meiryo の英字 2 px で合格、YGUI の英字 3 px・絵文字 16 px で不合格 |
| 行の高さ・行送り 1 px 以下 | 合格（0） | 合格（0） | 不合格（ベースライン 6.3、行送り 2.4。multi） | 合格（ベースライン 0.8 以下、Segoe の multi で行送り 3.0 は不合格） | 同左 |
| 中国語字形の混入なし | 合格 | 合格 | 合格 | **不合格**（Segoe UI の代替が YaHei） | 不合格 |
| 初期化 50 ms・10 MB | 合格 | レイアウトだけなら合格。D2D を含めると不合格 | 同左 | 不合格（289.5 ms） | 同左 |
| 下限（各字の最大 3 px 超） | 割らない（最大 3.0、Meiryo 英字） | Segoe UI と絵文字で割る | 割る | 割る | 割る |

- どの方式でも、Segoe UI を基本にした行と絵文字の行は合格線を割る。**基本フォントを日本語のフォント（Yu Gothic UI・Meiryo）に限るかどうかは仕様の判断で、決めていない。**
- 拡大率 0.5・2：全方式が 3 px を超える → 計画の規定どおり「入力の間だけ等倍表示に切り替える」の材料。
- 「変換中の Esc で入力が消えない」は判定不能（未実施）。

## ADR-003 の材料（決めていない）

- EDIT とのずれだけを見れば、GDI（同じ HFONT）が最も小さい。DirectWrite も GDI 互換のレイアウトで使えば、日本語フォントでは 0 にできる。
- DirectWrite の代替は Yu Gothic UI、EDIT（GDI）の代替は Meiryo UI で、Segoe UI を基本にすると両者は一致しない。
- カラー絵文字は DirectWrite（D2D）だけ。GDI と EDIT は単色。
- D2D の描画先の作成はハードウェアで 279 ms・31 MiB。セッションごとに作る設計では重い（ソフトウェアなら 86 ms・4.5 MiB）。
- cosmic-text は依存が増える割に、代替の字形（中国語）と初期化時間（290 ms）の 2 点で合格線を割る。
