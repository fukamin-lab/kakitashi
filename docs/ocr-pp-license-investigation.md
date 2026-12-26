# PP-OCRv6 のライセンス調査（MPL-2.0 の範囲と、MPL を含まない代替）

- 作成：2026-12-26 JST、claude-code（調査だけ。製品コードは変更していない）
- 対象：[2 エンジンの設計](ocr-pp-integration-design.md) の PP-D5（保留中）。HEAD `933c1f6`
- 判断の物差し（本人）：**OCR のためだけに、ライセンスの制約を持ち込みたくない**
- これは技術者による条文の読み取りで、法律相談ではない。弁護士の確認が要る点は 2.6 にまとめた

**確かさの書き分け**　実測＝この調査で動かして測った。確認＝条文、配布物、ソースで確かめた。推定／未確認＝根拠はあるが確かめていない／調べていない。

## 1. 結論

**MPL を含まない現実的な経路はある。推奨は「MPL を受け入れず、純 Rust の推論ライブラリ rten に替える」**（条件つき。1.2）。

### 1.1 三つの選択肢

| | A. MPL-2.0 を受け入れる | **B. MPL のない経路に替える（推奨：rten）** | C. PP をやめる |
|---|---|---|---|
| 持ち込む制約 | ソースの入手先を利用者に知らせる義務が、配布を続ける限り残る。Kakitashi 自身のコードには及ばない | MPL もコピーレフトもなし。依存 19 個すべてが MIT と Apache-2.0 の選択式。表示だけ | なし |
| 認識結果 | 基準 | 3 ページ 28,992 個の判定がすべて一致（実測） | コードの誤りは標準のまま。10.51%、PP は 1.02% |
| 待ち時間（60 行のコード、6 スレッド） | 5.0〜5.1 秒 | 7.2〜7.3 秒。**約 1.4 倍**（実測） | — |
| 最大メモリー（3 ページ） | 約 730 MiB（コード 1 ページ） | 247〜350 MiB（実測） | — |
| 配布の大きさ（展開後） | 約 52 MB | 約 36 MB（推定） | 0 |
| 主な弱み | 物差しに反する | 主な開発者が 1 人。1.0 前で、版ごとに API が変わりうる。全 104 ページの精度は未測定 | 本人が求めた高精度の読み取りがない |

### 1.2 推奨の理由と条件

- 物差しを満たし、認識結果を変えずに動いた。DLL の同梱もなくなる。
- 設計書で対策が必要だった ORT のテレメトリー、System32 の古い DLL との取り違えも、原因ごとなくなる。
- 代償は待ち時間が約 1.4 倍になること。設計書の基準 5.3〜13.9 秒は、**約 7.5〜20 秒になる見込み**（推定。比率を掛けた値）。
- **条件**：設計書 P2 の合格条件（104 ページの精度、4K、メモリー）を rten で通すこと。通らなければ、次の候補は Windows 内蔵の WinML（3.3）、それも合わなければ C とする。

A を選んでも、義務は小さく、履行もできる。A を避ける理由は「危険だから」ではなく、「避ける手段があり、物差しに合うから」である。

### 1.3 設計書への訂正

設計書は「MPL の部品は Eigen で、DLL を改変せず配れば足りる」という書き方だった。次の 2 点が抜けていた（設計書は未修正）。

1. **公式 DLL の Eigen は、Microsoft が 2 つの修正を当てたもの**（確認）。私たちが改変しなくても、上流の Eigen だけを案内すると、対応するソースとして足りない。
2. **MPL の対象は上流 Eigen だけではない**（確認）。ORT 自身のソースに、Eigen 由来で MPL-2.0 の表示があるファイルが 2 つある。`EigenNonBlockingThreadPool.h`（Microsoft の改変表示つき）と `Barrier.h`。前者のパスは DLL の中にも残っている。

## 2. MPL-2.0 の実際の範囲

条文は ORT 1.32.0 に同梱の `ThirdPartyNotices.txt` にある全文を読んだ。FAQ は Mozilla の公式 FAQ [1]。FAQ 自身が、条文や弁護士の代わりではないと断っている。

### 2.1 対象のファイル

| 対象 | 場所 | 根拠 |
|---|---|---|
| Eigen | `eigen-mirror/eigen` の `bc3b3987…` | ORT v1.32.0 の `cmake/deps.txt`（確認） |
| Eigen への修正 2 件 | ORT の `cmake/patches/eigen/`。`sse2-pcmp-lt-int64-sign.patch`、`s390x-build-werror.patch` | `cmake/external/eigen.cmake`（確認）。後者は x64 の動作に関係しない |
| ORT 内の Eigen 由来 2 件 | ORT の `include/onnxruntime/core/platform/` | 各ファイルの先頭（確認）。ORT 全 11,658 ファイルを検索し、製品コードの MPL 表示はこの 2 つだけ |

- ORT は `EIGEN_MPL2_ONLY` を指定し、Eigen の MPL と両立しない部分を除いている（確認）。
- `ThirdPartyNotices.txt` で Mbed TLS に GPL の名前が出るが、Apache-2.0 を選んで使うと明記されている（確認）。
- Eigen はヘッダーだけの部品で、DLL のどこに展開されたかまでは示せない。DLL に含まれるという判断は、ビルド設定、通知文、残っているパス名による（推定）。

### 2.2 改変しない DLL を配るとき、何が必要か（問 a）

| 項目 | 条文 | ここでの意味 |
|---|---|---|
| ソースの入手先の通知 | **必要**。3.2(a)：実行形式を配るなら、対象をソースでも入手できるようにし、入手方法を受け取り手に知らせる。妥当な手段で、遅れず、配布の実費以下で | 2.1 の 3 種類の入手先を通知文に書く |
| 実行形式の条件で、ソースの権利を狭めない | **必要**。3.2(b) | Kakitashi の利用条件に、MPL 部分の権利を制限する文を入れない |
| ライセンス本文の同梱 | 実行形式について、本文の同梱を直接命じる条項は**ない**。ソースを配る場合は、MPL が適用されることと本文の入手方法を知らせる（3.1） | 計画書 5.2 は本文の掲載を求める。`ThirdPartyNotices.txt` をそのまま入れれば満たす |
| ソース内の表示を消さない | 必要。3.4 | ソースを自分で置く場合だけ関係する |
| 保証の追加 | 任意。3.5 | 保証を付けるなら自分の責任で行う。付けない |
| 違反したとき | 権利は自動で終わる。違反をやめれば回復する仕組みがあり、初めての通知なら 30 日以内の是正で確定する（5.1） | 表示漏れは直せる |
| 特許訴訟 | 貢献者の版が特許を侵害すると主張して訴えると、2.1 の権利を失う（5.2） | 通常の利用では起きない |

**FAQ の読み方に注意**　FAQ 7 は、他人が作った完全な実行ファイルをそのまま配るなら「通常は何も要らない」とする。ただし、**ライブラリだけを配る場合や一部だけを配る場合**は、3.2(a) の通知のため追加の対応が要ることがある、と続く。Kakitashi は DLL だけを取り出して配るので、後者として扱うのが安全（解釈）。

**ORT の通知文だけでは足りない恐れがある**　Eigen の節には本文があるが、コミットもソースの URL もない（確認）。冒頭に、Microsoft の一般的なソース提供窓口と、5 米ドルで送る方法があるだけである。A を選ぶなら、次を足す。

```text
onnxruntime.dll (ONNX Runtime 1.32.0, MIT) contains code under the Mozilla Public License 2.0.
MPL-2.0 text: see ThirdPartyNotices.txt or https://mozilla.org/MPL/2.0/
Corresponding source:
- Eigen: https://github.com/eigen-mirror/eigen/tree/bc3b39870ecb690a623a3f49149a358b95c5781d
- Patches applied by ONNX Runtime:
  https://github.com/microsoft/onnxruntime/tree/v1.32.0/cmake/patches/eigen
- Eigen-derived files in ONNX Runtime:
  https://github.com/microsoft/onnxruntime/tree/v1.32.0/include/onnxruntime/core/platform
  (EigenNonBlockingThreadPool.h, Barrier.h)
Kakitashi's own code is licensed under Apache-2.0 and is not covered by the MPL.
```

URL が消えると案内が成り立たなくなる。安全側に寄せるなら、対応するソース一式を Kakitashi のリリースにも置く。更新のたびに入手先を直す手間も続く。

### 2.3 Kakitashi 自身に及ぶか（問 b）

**及ばない。「MPL はファイル単位のコピーレフト」という読み方は正しい**（条文と FAQ で確認）。

- 1.10：改変物とは、(a) 対象ソースの内容を加除・変更したファイル、(b) **対象ソースを一部でも含む新しいソースファイル**。
- 1.7、3.3：別のファイルにある他の素材と組み合わせた全体（Larger Work）は、自分の選んだ条件で配れる。MPL 部分の義務は別に守る。
- FAQ 11：MPL のコードを含まない新しいファイルは改変物ではない。静的に結合した、より大きな製品の一部として配る場合も同じ。
- FAQ 13：Apache のコードと同じ実行ファイルに入れてよい。

**境界はここにある**

| すること | Kakitashi のファイルへの影響 |
|---|---|
| ORT の C API を呼ぶ、DLL を隣に置く | なし。Apache-2.0 のまま |
| ORT の公開ヘッダー `onnxruntime_c_api.h` を使う | なし。MIT で、MPL 表示はない（確認） |
| Eigen や 2.1 のファイルの**内容を自分のソースへ写す** | **そのファイルは MPL-2.0 になる** |
| 2.1 のファイル自体を直す | 直したファイルは MPL-2.0。他は変わらない |

補助 exe を別プロセスにしたことは、この結論に関係しない。同じプロセスでも境界はファイルにある。

### 2.4 DLL を改変したら（問 c。予定なし）

| 変え方 | 追加で必要になること |
|---|---|
| ソースは変えず、設定だけ変えて自分でビルド | 2.2 と同じ通知（FAQ 8）。Microsoft の署名はなくなる。FAQ 24 では、コンパイルしただけでは貢献者にならない |
| ORT の MIT のファイルを直す | そのファイルは公開不要。MPL 部分の通知は同じ |
| 2.1 の MPL ファイルを直す | **直したファイルのソースを MPL-2.0 で入手できるようにする**（3.1、3.2、FAQ 10）。Kakitashi の他のコードの公開は不要 |

計画書 5.2 では、改変が必要になった時点で止めて個別判断になる。**自分でビルドしても MPL は消えない**。スレッド処理の `threadpool.cc` が 2.1 のファイルを直接読み込んでいる（確認）。

### 2.5 他の製品の実例（問 d）

扱いはそろっていない。多いことは、正しいことの根拠にならない。

| 製品（ライセンス） | 扱い（確認） |
|---|---|
| TensorFlow 2.22.1（Apache-2.0）。ORT ではないが、同じ Eigen を含む | 通知文で Eigen の版を挙げ、**「対応するソースはここ」とコミットまで示す** [2] |
| KinaMoci IME（MIT OR Apache-2.0）。ORT 1.32.0 を自分でビルド | Eigen を別項目にし、「条件は Eigen のファイルにだけかかる」と書く。**修正を当てた Eigen のソースを自分のリリースに置く** [3] |
| nimcap-screenshot（Apache-2.0）、Virtuoso、SiYuan など | ORT の `ThirdPartyNotices.txt` をそのまま入れる。最も多く見つかった形 [4] |
| Vespa（Apache-2.0）、Apache OpenNLP | ORT を MIT として載せる。その通知文に Eigen の記載はない [5] |
| sherpa-onnx 2.0.4（Apache-2.0）の Windows 用配布物 | `onnxruntime.dll` を含むが、ライセンスや通知の名前を持つファイルが**ない** [6] |

ORT 本家への「MPL の対象ファイルと、推奨する再配布の手順を示してほしい」という Issue 33254 は、**中身のある回答がないまま自動で閉じられた**（確認）[7]。公式の手順は見つからなかった。

### 2.6 弁護士の確認が必要な点

条文と FAQ だけでは断定できない。**A を選ぶ場合だけ問題になる。**

1. ソースの公開先が GitHub という第三者の URL だけで、3.2(a) の「入手できるようにする」を満たすか。
2. 上流のコミットと修正ファイルを別々に示すだけでよいか、修正済みのソース一式が必要か。
3. テンプレートとして展開された Eigen が、どこまで「対象の実行形式」に当たるか。この報告は安全側で全体が当たるとした。
4. FAQ 7 の「通常は何も要らない」を、DLL だけを取り出した配布にも使えるか。この報告は使えないとした。

## 3. MPL を含まない代替

### 3.1 比較

入力はすべて同じ。60 行の画像 3 枚（コード、日本語記事、UI）について、検出 1 回と認識 10 回の入力と正解出力を保存し、各エンジンに渡した。
「判定の一致」は、認識が出した文字番号を ORT と比べた値。

| エンジン | 動くか | 判定の一致 | コードの推論：6／3 スレッド | MPL など | 追加する実行部品 |
|---|---|---|---|---|---|
| ORT 1.32.0（基準） | 動く | — | 5.0〜5.1／8.8 秒 | **MPL あり** | 20.6 MB |
| **rten 0.28.0** | **ONNX を無変換で動く** | **28,992 個すべて一致** | 7.2〜7.3／12.5〜12.6 秒 | なし | 5.1 MB 以下（試験 exe 全体） |
| WinML（Windows 内蔵） | モデルの版の表記だけ変えて動く | すべて一致 | 6.3〜6.8／10.2 秒 | 同梱するものがない | **0** |
| OpenVINO 2026.5.1 | ONNX を無変換で動く | すべて一致 | 5.3〜5.9／8.7〜10.4 秒 | MPL なし。**通知文に GPLv3＋例外**（3.4） | 66.5 MB |
| MNN 3.6.2 | 変換して動く | 10 個違う | 5.6／9.4 秒 | 本体になし | 9.4 MB |
| ncnn 20261020 | 変換して動く。認識は 1 件ずつ | 9 個違う | 7.3〜7.6／11.6〜11.7 秒 | なし | 19.0 MB |
| Paddle Inference 3.3.1 | 動かしていない | — | 未測定 | **MPL あり（Eigen）** | Python 用一式で 394 MB |

記事と UI の 6 スレッドの時間（実測、各 1 回）：ORT 7.7／7.7、rten 10.9／10.9、WinML 9.6／9.9、OpenVINO 8.7／11.4、MNN 8.2／8.3、ncnn 11.1／11.1 秒。

基準の 5.3〜13.9 秒に比率を掛けた見込み（**推定**）：rten 7.5〜20 秒、WinML 6〜19 秒、OpenVINO 5.5〜16 秒（UI の 1 回だけは比率が 1.5 倍で、20 秒）、MNN 6〜15 秒、ncnn 7.5〜21 秒。

**測定の限界**　Core Ultra 7 165U の 1 台だけ。各 1〜3 回で、統計的な評価ではない。検出の後処理と、全 104 ページの文字の誤り率は ORT 以外で測っていない。

### 3.2 rten（推奨）

- **ライセンス**（確認）：Windows 向けの依存は 19 クレートで、すべて MIT と Apache-2.0 の選択式。Kakitashi の `deny.toml` で、勧告・重複・ライセンス・入手元の 4 項目が合格した。クレートの全ファイルを検索し、MPL も GPL もなかった。
- **同じ部品を隠していないか**（確認）：Eigen の記述はない。行列計算は自前のクレート `rten-gemm`。三角関数の定数と計算法は XNNPACK（BSD 系）を参考にしたと書かれており、台帳に記録する。
- **表示の手間**：調べた rten の 4 クレートに LICENSE ファイルがない（確認）。計画書 5.4 の「実物なし」の扱いで本文を補う。
- **結果**（実測）：判定は 28,992 個すべて一致。検出値の差は最大 0.00005。
- **メモリー**（実測）：最大 247〜350 MiB。設計書で ORT が 1 GiB に近づく恐れを挙げた点が楽になる。
- **配布**：公式モデルをそのまま使える。試験 exe に通信用 DLL の読み込み指定はない（確認）。`VCRUNTIME140.dll` は必要。
- **維持**：2025 年 2 月〜2026 年 11 月に 14 版（確認）。貢献の大半が 1 人に集中している（最多 5,156 件、次が 21 件）。版を固定し、更新時は 104 ページを照合する。開発が止まっても、固定した版は使い続けられる。
- **速度の注意**：AVX2 か AVX-512 を使う。どちらもない CPU での時間は未確認。

### 3.3 WinML（次の候補）

Windows に入っている `Windows.AI.MachineLearning` を呼ぶ。中身は System32 の ORT 1.17（この PC で確認）。**Kakitashi は DLL を配らない**ので、配布を条件とする MPL 3.1・3.2 の義務は生じない（解釈）。Windows 標準 OCR を使うのと同じ形である。Windows の ORT も Eigen を含む可能性は高いが、配るのは Microsoft である。

- 検出モデルは、そのままでは「IR 10 は非対応」で失敗した（実測）。計算内容は変えず、版の表記を opset 14／IR 10 から opset 11／IR 6 へ下げると、ORT と完全に一致した（実測）。モデルは Apache-2.0 なので、変更したことを明記する。
- **弱み 1：Windows の版で結果や速度が変わりうる。** Microsoft の表では、最初の Windows 11 は opset 12 まで [8]。表記を下げたモデルは公開版の ORT 1.7.0 と 1.10.0 でも判定が全一致した（実測）ので、古い Windows 11 でも動く見込みはある（推定）。実機では未確認。
- **弱み 2：新しい API に置き換えられた。** Microsoft は Windows App SDK 版が後継と案内している（確認）[9]。後継は ORT を含む部品の配布や導入が必要で、利点が薄れる。廃止の期日は見つからなかった。
- **弱み 3：メモリーが約 1.1〜1.2 GiB**（実測）。減らす設定を 1 つ試したが、ほぼ変わらなかった。
- GPU も試したが、60 秒で 1 回も終わらず使えなかった（実測）。原因は未調査。

### 3.4 その他

**OpenVINO**（Apache-2.0）
- 最も ORT に近い速度で、結果も一致。必要な DLL 5 個だけで、C API から動くことを確かめた（実測）。
- 本体、公式の第三者一覧、CPU 版に関係するサブモジュール 10 個を調べ、製品部分に MPL と Eigen はなかった（確認）。一部は GPL-2.0 と BSD-3-Clause の選択式で、BSD を選べる。残りのサブモジュールは一覧だけを見た。
- **同梱の oneTBB の通知文に、GPLv3＋GCC Runtime Library Exception の項目がある**（確認）。該当箇所は GCC の標準ライブラリを使うときだけ有効になる回避策（同梱と同じ 2021.13.3 のソースで確認）で、Windows 用の `tbb12.dll` には入らない見込み（推定）。それでも通知文に GPL の全文が載り、計画書 5.2 の「GPL は禁止」との整理が要る。物差しに照らすと、rten より見劣りする。
- 展開後 66.5 MB、圧縮で約 20 MB。ORT は圧縮 7.4 MB（実測）。年 11 版（確認）。

**MNN**（Apache-2.0）
- 本体に MPL と Eigen はない（確認）。Eigen は付属の別アプリ `apps/frameworks/sherpa-mnn` にだけある。GPL の表示は API 文書の JavaScript だけ。第三者部品は flatbuffers（Apache-2.0）、half と RapidJSON（MIT）など。
- 変換のオプションを誤ると、**エラーなしで検出結果だけが大きくずれた**（実測。画素の約 7% で判定が反転）。外すと差は最大 0.008 になった。モデル更新のたびに変換と照合が要る。
- 公式の Windows 用 ZIP に、ライセンスの名前を持つファイルがない（確認）。

**ncnn**（BSD-3-Clause）
- 全ソースを検索し、MPL・GPL・Eigen は 0 件（確認）。第三者部品は zlib と BSD 系。
- 認識モデルは、複数件をまとめる形では変換が崩れた。1 件ずつの形なら動いた（実測）。モデル更新のたびに変換と照合が要る。
- 利点は維持体制と実績。速度、手間とも rten に勝る点がなかった。

**Paddle Inference**（Apache-2.0）
- 元の形式の公式モデル（Apache-2.0）はある（確認）。しかし本体が Eigen を直接使う（確認。`cmake/external/eigen.cmake`、`paddle/phi/kernels/funcs/eigen/`）。**ORT より大きく、同じ MPL が残る**ので、実行せずに除外した。

## 4. 本人が決めること

**PP-D5 を次のどれかで確定する。**

| 選択 | 次に起きること |
|---|---|
| **B：MPL を許可せず rten に替える（推奨）** | 設計書を直してから P1 へ進む。P2 の最初に 104 ページを照合し、不合格なら実装を続けず報告する |
| A：MPL を許可する | 今の設計のまま。2.2 の通知文を P1 に足す。2.6 を弁護士に聞くか、安全側（ソース一式を自分でも置く）で進めるかも決める |
| C：PP をやめる | 標準 OCR だけで出す。設計書は保管する |

B を選ぶと設計書で変わる点：

- PP-D4（ORT の入手方法）と PP-D5 は不要になる。テレメトリー対策と、System32 の DLL への対策も不要。
- C++ の層が要らなくなる。代わりに「外部の Rust クレートは追加しない」をやめ、19 クレートを台帳に足す。
- 待ち時間の文言と時間制限（20 秒／120 秒）を見直す。1920×1080 を埋めた画面は 19.0 秒だったので、3 スレッドなら約 27 秒の見込み（推定）。
- 補助 exe、画面の流れ、既定が標準 OCR であることは変わらない。

## 5. 未確認のこと

- rten での 104 ページの誤り率、4K、AVX2 のない CPU、長時間の繰り返し。
- 古い Windows 11 の実機での WinML。
- PaddlePaddle が公開した学習データの権利関係。この調査はモデルの表示（Apache-2.0）までしか見ていない。
- ソースの検索は、ライセンス名の文字列による。表示のない写しは見つけられない。

## 6. 出典（2026-12-26 に参照）

- [1] [Mozilla：MPL 2.0 FAQ](https://www.mozilla.org/en-US/MPL/2.0/FAQ/)、[MPL-2.0 本文](https://www.mozilla.org/en-US/MPL/2.0/)
- [2] TensorFlow 2.22.1 の配布物 `tensorflow/THIRD_PARTY_NOTICES.txt`（[PyPI](https://pypi.org/project/tensorflow/2.22.1/)）
- [3] [KinaMoci IME：THIRD-PARTY-NOTICES.md](https://github.com/Ya-hari/KinaMoci-ime/blob/HEAD/THIRD-PARTY-NOTICES.md)
- [4] [nimcap-screenshot](https://github.com/nimcap/nimcap-screenshot/blob/HEAD/ThirdPartyLicenses/ONNXRuntime-THIRD-PARTY-NOTICES.txt)、[Virtuoso](https://github.com/openlink/virtuoso-opensource/blob/HEAD/binsrc/hosting/onnx/ThirdPartyNotices-onnxruntime.txt)、[SiYuan](https://github.com/siyuan-note/siyuan/blob/HEAD/app/stage/ocr/ONNXRUNTIME-THIRD-PARTY-NOTICES.txt)
- [5] [Vespa：NOTICES](https://github.com/vespa-engine/vespa/blob/master/NOTICES)、[OpenNLP：NOTICE](https://github.com/apache/opennlp/blob/main/NOTICE)
- [6] [PyPI：sherpa-onnx-core](https://pypi.org/project/sherpa-onnx-core/)
- [7] [ORT Issue 33254](https://github.com/microsoft/onnxruntime/issues/33254)
- [8] [Microsoft：ONNX versions and Windows builds](https://learn.microsoft.com/en-us/windows/ai/windows-ml/onnx-versions)（2022-06-01 更新）
- [9] [Microsoft：Windows.AI.MachineLearning](https://learn.microsoft.com/en-us/uwp/api/windows.ai.machinelearning)
- ソース：[ORT v1.32.0](https://github.com/microsoft/onnxruntime/tree/v1.32.0)、[rten](https://github.com/robertknight/rten)、[OpenVINO 2026.5.1](https://github.com/openvinotoolkit/openvino/tree/2026.5.1)、[oneTBB v2021.13.3](https://github.com/uxlfoundation/oneTBB/tree/v2021.13.3)、[MNN 3.6.2](https://github.com/alibaba/MNN/tree/3.6.2)、[ncnn 20261020](https://github.com/Tencent/ncnn/tree/20261020)、[Paddle v3.3.1](https://github.com/PaddlePaddle/Paddle/tree/v3.3.1)

**測定の再現条件**　Windows 11 Pro 10.0.26300、Core Ultra 7 165U（論理 14 CPU）。画像は比較測定の `code-Consolas-14px-light.0`、`article-YuGothic-16px-light.0`、`ui-9pt-125pct-light.0`。時間は推論だけで、起動と前後処理を含まない。ORT、WinML、rten は小さなネイティブ exe、他は公式の Python 配布物から測った。Python 分を含むため、OpenVINO・MNN・ncnn のメモリーは比較に載せていない。試験コードは作業用の一時フォルダーにあり、リポジトリには入れていない。
