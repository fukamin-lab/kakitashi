# 撮影スタックの現状と先行ツールの調査

- 作成：2026-12-27 JST。対象コードは `8e0de4d`。
- 本体は動かしていない。現状の記述はコードと設計文書を読んだ結果で、寸法と枚数はコードの式から計算した。
- **確認**＝コードか一次資料で確かめた。**推定**＝確認した事実から導いた。**未確認**＝裏付けが取れていない。
- px は特記がなければ epx（倍率 100% での 1 px）。

## 1. 今の撮影スタック

### 1.1 見えるもの

画像を 2 枚以上コピーすると、最後に撮ったモニターの右端・上下中央に帯が出る。貼り始めると、貼り付け先の窓があるモニターへ移る。帯はタスクバーに出ず、前面も奪わない。撮影と録画には写らない指定が付いている（確認、[band.rs](../../crates/app/src/stack/band.rs)）。

帯の中身は上から次の順に並ぶ。

1. 見出し。`5 枚`、`次 3 / 5`、`離すと 3 枚`、`貼付中 2/5`、`5 枚 貼り終わり` のどれか
2. 画像の枠。番号と状態（` ✓`、` 次`）、その下に縮小画像。並びは撮影順で、上が古い
3. 入りきらないときの `ほか n 枚`
4. 前の束があれば `前の n 枚`
5. `残りを全部貼る`（貼り終わりなら `最初から貼る`、実行中は `Esc で停止` の文字）
6. `… 整理`
7. `片づける`

### 1.2 寸法

| 部分 | 値 |
|---|---|
| 帯の幅 | 104。拡大・整理・確認・貼り付け先の表示中は左に 202 足して 306 |
| 帯の高さ | 194 ＋ 69 × 見える枚数。作業領域の高さが上限 |
| 縮んだ形 | 44 × 64。5 秒触らないと縮み、ポインターを乗せると戻る |
| 画像の枠 | 94 × 65、間隔 4。中の画像は最大 84 × 42 で、16:9 なら 74 × 42 |
| 次の枠 | 縁 3 px。ほかは 1 px |
| ボタン | 96 × 31、間隔 4。右に 4 px の空き |
| 整理のボタン | 182 × 31 が 7 個、間隔 4 |
| 文字 | Yu Gothic UI 13、標準の太さだけ |
| 更新 | 120 ms ごとにポインターの位置を調べる |

枚数と高さの関係（タスクバーを 48 epx とした計算値。物理 px）：

| 画面 | 見える上限 | 5 枚 | 10 枚 | 12 枚 |
|---|---:|---:|---:|---:|
| 1920 × 1080、100% | 11 枚 | 539 | 884 | 953（作業領域の 92%） |
| 1920 × 1080、125% | 8 枚 | 673 | 931 | 931（91%） |
| 2560 × 1440、100% | 17 枚 | 539 | 884 | 1,022（73%） |

### 1.3 色

コードの値は Windows の COLORREF で、青・緑・赤の順に書かれている。画面に出る色に直すと次になる。

| 使う所 | コード | 画面の色 | 比 |
|---|---|---|---|
| 地 | `0x30241b` | #1B2430 | 白文字と 15.65:1 |
| 画像の枠の中 | `0x402f20` | #202F40 | 白文字と 13.62:1 |
| 次の枠 | `0xffb568` | #68B5FF | 地と 7.19:1 |
| ほかの枠 | `0x796550` | #506579 | 地と 2.59:1 |
| ボタン | `0x514133` | #334151 | 白文字と 10.42:1、地と 1.50:1 |
| 乗せたボタン | `0x90552b` | #2B5590 | 白文字と 7.49:1 |
| 整理中の選択 | `0x00bbff` | #FFBB00 | 枠の中と 8.02:1 |

地の色は [デザイン規則 C1](../ux/design-system.md) の `surface` と同じ。**実際の配色は暗い青灰で、暖色ではない。** 暖色に当たるのは整理中の選択を示す黄色だけ。

### 1.4 操作

| したいこと | 方法 |
|---|---|
| 次を貼る | Win+Alt+V を押して離す。押したまま V を繰り返すと回数分を最短 500 ms 間隔で送る |
| 一括貼り付け | 帯の `残りを全部貼る`。乗せると貼り付け先の題名が出る。実行中だけ Esc で止まる |
| 次を変える | 画像を押す。貼り済みの画像なら未貼りに戻る |
| 拡大 | 画像に乗せる。すぐに左へ 194 px 幅の画像が出る |
| 整理 | `… 整理` かトレイの「撮影スタックを整理」。帯が普通の窓になり、キーが使える |
| 整理中のキー | ↑↓ 選択、Ctrl+↑↓ 移動、Del 1 枚削除、N 新しい順、B ぼかす、C 片づける、Esc 閉じる |
| 全部消す | `片づける` → `消す`。整理中は Enter が `消す` |

途中の 1 枚を「次」に選ぶと、そこから後ろへ進み、最後まで行くと飛ばした画像へ戻る。例えば 5 枚の束で 4 を選ぶと 4→5→1→2→3 の順になる（1〜3 が未貼りの場合）。

1 枚以下なら帯は出ない。空のときに Win+Alt+V を押すと `貼る画像がありません` と 2.4 秒の通知が出る。上限は前の束を含めて 20 枚・128 MB。

### 1.5 履歴の窓

撮影スタックとは別の機能で、既定は OFF。スタックはメモリーだけ、履歴は PNG をディスクに残す。

- 普通の窓。最初の大きさは 990 × 710 **物理 px**、最小は 620 × 380 物理 px。
- 日付ごとの格子で、新しい順。1 枠は幅 206 以上、高さ 170。時刻と画像の大きさが付く。
- 下に `コピー`、`書き足す`、`フォルダーで見る`、`削除`、`すべて削除…`。
- 矢印、PageUp/Down、Home/End で選び、Del でごみ箱、Shift+Del で完全削除、Esc で閉じる。
- **コピーはボタンを押すしかない。** Enter、ダブルクリック、Ctrl+C では何も起きない（[使い方](../minimal.md) にも明記）。
- 履歴の画像を撮影スタックへ入れる操作はない。

## 2. 先行ツール

2026-12-27 に公開文書とソースを読んだ。**どのツールも動かしていない**ので、速さの評価は手数からの推定になる。

### 2.1 一覧

| ツール | 1 件の見せ方 | 今・次の示し方 | キーでの選択と貼り付け | 削除 |
|---|---|---|---|---|
| **Windows の Win+V** | 最大 25 件、1 件 4 MB まで。画像も入る [W1] | 順に貼る機能の記載はない | Win+V で開く [W1][W2]。矢印や Enter の公式の説明は**見つからなかった** | 項目の「…」から削除。固定した項目以外を一括で消せる [W1] |
| **Ditto** | 1 行に本文 2 行分（既定）。画像は行の高さに合わせて縮小。先頭 10 件に番号 [D2][D3] | 通常の選択行。順に貼る列の記載はない | 既定は Ctrl+` で開き、Enter かダブルクリックで元の窓へ貼る。F3 で全体を見る [D1] | Del [D4] |
| **CopyQ** | 新しいものが上。画像は既定で最大 320 × 240 [C1][C3] | 選択行 | 矢印、PageUp/Down、Home/End。Enter で貼って元の窓へ戻る（既定）。Ctrl+↑↓ で移動。文字を打つと絞り込み [C1][C2] | Del [C2] |
| **Maccy** | 画像の高さは既定で最大 40 pt [M2]。拡大表示は横に出る [M3] | 複数を選ぶと「貼り付けの束」になる。先頭 3 枚を重ねて見せ、件数を付ける [M4] | Enter でコピー、Option+Enter で貼る。Cmd＋番号、Option＋番号も使える [M1] | Option+Delete [M1] |
| **Paste** | 束は専用の小窓に出る [P1] | **一番上が次。** 貼ると束から消え、次が上がる [P1] | 束は Cmd+V で順に貼る。一覧は Return、Cmd+1〜9。Space で拡大 [P1][P2] | 束は乗せて ×、一覧は Delete。**どちらも元に戻せる** [P1][P2] |
| **Pastebot** | 列は最大 25 件 [B1] | 窓を開いておくと次に貼るものが見える [B1] | 専用のキーで次を貼る。→ で列に入れ、← で外す [B1] | ← で列から外す [B1] |
| **CleanShot X** | 撮影直後に画面の隅へ小さな表示。大きさと位置を変えられる [S1] | 一番新しい撮影に印が付く [S2] | 表示に対してコピー、保存、閉じるのキーがある。順に貼る機能は公開ページでは見つからなかった [S1][S2] | 閉じる。最近閉じたものを戻せる [S1] |

### 2.2 速くする要素と遅くする要素

確認できた仕様から考えた評価で、実測ではない。

| ツール | 速い点 | 遅い点 |
|---|---|---|
| Win+V | 導入が要らない | 順に貼るたびに一覧を開き直す（推定） |
| Ditto | 開く→Enter の 2 手で貼れる | 1 行に収めた画像は小さく、画面どうしの見分けには F3 が要る（推定） |
| CopyQ | 元の窓へ自動で戻る | **複数を選んで Enter を押しても、貼られるのは文字をつなげたものだけ** [C4]。画像の束には使えない |
| Maccy | 貼る操作がいつもの Cmd+V のまま | 束にする前に一覧で選ぶ必要がある |
| Paste | 窓を見なくても Cmd+V だけで進む。最後に自分で閉じる | 束を始める操作（Shift+Cmd+C）が要る。× で閉じると束が空になる |
| Pastebot | 1 つのキーを繰り返すだけ | 列に入れる窓を開くか、→ で 1 件ずつ足す |
| CleanShot X | 撮った直後にその場で使える | 1 枚ずつ処理する作り（推定） |

CopyQ には、束の一番上を貼って取り除く公開コマンドがある [C5]。後から入れたものが先に出るので、撮った順に貼る用途とは逆になる。

### 2.3 設計に使えること

1. **次の位置を固定する。** Paste は一番上に置く。今の帯は次の枠が中央付近で動く。
2. **貼り終えたものを片づける。** Paste と Maccy は束から外す。Kakitashi では貼り直しに使うため、消さずに小さくするのが合う。
3. **番号と Enter で選べるようにする。** Enter は Ditto、CopyQ、Paste に、番号は Maccy と Paste にある。
4. **1 件の削除は元に戻せるようにする。** Paste に例がある。
5. **小さな画像には拡大を組み合わせる。** Ditto の F3、Paste の Space、Maccy の横の表示がこれに当たる。
6. **貼る操作と整理する操作を分ける。** Paste と Pastebot は、貼るときに窓を見なくても進む。今の Win+Alt+V も同じ考え方で、変える理由はない。

撮影だけで束が始まる点は、調べた範囲のほかのツールにない。Paste と Pastebot は始める操作を求める。

## 出典

閲覧日はすべて 2026-12-27。ソースは各リポジトリの既定ブランチから取得し、そのときの先頭コミットを添える。

- [W1] [Using the clipboard（Microsoft）](https://support.microsoft.com/en-us/windows/apps/using-the-clipboard)
- [W2] [Keyboard shortcuts in Windows（Microsoft）](https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec)
- [D1] [Ditto の Wiki](https://github.com/sabrogden/Ditto/wiki)（2020-11-13 更新）
- [D2] [Ditto の Options.cpp](https://github.com/sabrogden/Ditto/blob/a80fd3536bc407cac8cce43b5682022282ace983/src/Options.cpp)（`LinesPerRow` 2、`DrawThumbnail` 有効、`ShowTextForFirstTenHotKeys` 有効）
- [D3] [Ditto の QListCtrl.cpp](https://github.com/sabrogden/Ditto/blob/a80fd3536bc407cac8cce43b5682022282ace983/src/QListCtrl.cpp)
- [D4] [Ditto の QPasteWnd.cpp](https://github.com/sabrogden/Ditto/blob/a80fd3536bc407cac8cce43b5682022282ace983/src/QPasteWnd.cpp)（`DELETE_SELECTED` に `VK_DELETE`）
- [C1] [CopyQ Basic Usage](https://github.com/hluk/CopyQ/blob/d2f24b4082aa52955a8ee9cbe9b3ca0ef04d59ae/docs/basic-usage.rst)
- [C2] [CopyQ Keyboard](https://github.com/hluk/CopyQ/blob/d2f24b4082aa52955a8ee9cbe9b3ca0ef04d59ae/docs/keyboard.rst)
- [C3] [CopyQ の itemimage.cpp](https://github.com/hluk/CopyQ/blob/d2f24b4082aa52955a8ee9cbe9b3ca0ef04d59ae/plugins/itemimage/itemimage.cpp)
- [C4] [CopyQ FAQ](https://github.com/hluk/CopyQ/blob/d2f24b4082aa52955a8ee9cbe9b3ca0ef04d59ae/docs/faq.rst)
- [C5] [CopyQ Push/Pop Items](https://github.com/hluk/copyq-commands/blob/bc83874f857114ae75c18dbdb6bad5266793c1ef/commands/push-pop-stack.ini)
- [M1] [Maccy の README](https://github.com/p0deje/Maccy/blob/4f63376667ef8f104f3e211d615551b1983df0ef/README.md)
- [M2] [Maccy の既定値](https://github.com/p0deje/Maccy/blob/4f63376667ef8f104f3e211d615551b1983df0ef/Maccy/Extensions/Defaults.Keys%2BNames.swift)（`imageMaxHeight` 40）
- [M3] [Maccy の更新履歴](https://github.com/p0deje/Maccy/releases)（2.7.0）
- [M4] [Maccy の PasteStackView.swift](https://github.com/p0deje/Maccy/blob/4f63376667ef8f104f3e211d615551b1983df0ef/Maccy/Views/PasteStackView.swift)、[History.swift](https://github.com/p0deje/Maccy/blob/4f63376667ef8f104f3e211d615551b1983df0ef/Maccy/Observables/History.swift)。README には束の説明がない
- [P1] [Using Paste Stack](https://pasteapp.io/help/paste-stack-51)
- [P2] [Paste のキー一覧](https://pasteapp.io/help/keyboard-shortcuts)
- [B1] [Pastebot Sequential Paste](https://tapbots.com/pastebot2/help/07_sequential_paste/)
- [S1] [CleanShot X の機能](https://cleanshot.com/features)
- [S2] [CleanShot X の更新履歴](https://cleanshot.com/changelog)
