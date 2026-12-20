# 段0 G-1・G0 の報告（2026-12-21）

- 実施：claude-code セッション b0d03e0f-afb5-47b2-9161-792aabfbf1c8（調査・台帳役）。指示：`thread-msg-stage0-g0.txt`。計画の正本：`PLAN-v2.md`。
- 実施時間：2026-12-21T00:33〜01:10（JST）。G1a 反映と検品の直し：08:34〜（候補集合の再生成 08:34〜08:39、台帳の再生成 08:46:56）
- QuickShot のソースコードは読んでいない。区分 II のリポジトリは clone もコードの閲覧もしていない。外部への送信・公開・リモートの作成・push はしていない。git はローカルのコミットだけ（7章）。

## 1. G-1 環境の確認

詳細は `docs/environment.md`。

- 取得できた：Windows 11 Pro 26H2（ビルド 10.0.26300.10251、x64）／モニタ 2 枚（内蔵 1920×1080・125％が主、外部 DP 1920×1080・100％が右、上端そろえ、どちらも 60 Hz・HDR オフ）／GPU Intel(R) Graphics（ドライバ 32.0.101.9028）だけ／IME は Microsoft IME（日本語）だけ、言語は ja だけ／Windows 標準 OCR の認識言語は ja だけ／WindowsSandbox.exe あり。
- 未確認：この PC が本人のふだん使う PC か、`winver` の画面表示、HDR を有効にした試験ができるか、Microsoft IME の版（新旧）、サンドボックス機能が有効か（管理者権限が要る）、OCR 言語機能の状態（同）。

## 2. G0 の成果物

| 成果物 | 場所 |
|---|---|
| QuickShot の根拠保全（G0-1） | `provenance/evidence/quickshot/c4da0a5ec9f8287244600f827f8a64a0929ff831/`、台帳 kind=repo |
| 来歴台帳（G0-2・G0-3） | `provenance/ledger.toml`（crate 530、repo 6、asset 1、tool 3） |
| 依存の候補集合 | `provenance/candidates/spikes/`（試作用）、`provenance/candidates/main/`（本体候補） |
| cargo deny の設定と結果 | `deny.toml`、`provenance/candidates/<set>/deny-check.log` |
| cargo about の設定と出力 | `about.toml`、`provenance/about-text.hbs`、`provenance/candidates/<set>/about.json`・`about-output.txt` |
| 追補ファイル | `provenance/notices-supplement/`（51件） |
| 第三者表示（連結＋鮮度の値） | `provenance/candidates/<set>/THIRD-PARTY-NOTICES.txt`（`cargo xtask notices`） |
| 検査スクリプト | `xtask/`（依存なし。notices／check-notices／check-supplements／check-assets／check） |
| LICENSE 実物なしクレートの一覧 | `provenance/no-license-file.md` |
| 依存の資産走査 | `provenance/dependency-assets.md` |
| 要再確認リストの判定 | `provenance/recheck/recheck-list.md` |
| ワークスペースの骨組み | `Cargo.toml`（7クレート＋xtask、依存なし）、`rust-toolchain.toml`（1.98.1）、`LICENSE`（Apache-2.0 全文、apache.org から取得、sha256 cfc7749b…） |

### 件数

G1a の部品候補を足した後（2026-12-21T08:46 の再生成。足す前の値は括弧内）。

- 台帳の crate 530 件（483）。試作用の Cargo.lock 297（296）、本体候補 522（383）、重なり 289（196）。本体候補の増分は主に xcap 0.10 が引く Linux／macOS 向けのクレートで、対象ターゲットには入らない。うち x86_64-pc-windows-msvc のビルドに入るもの 285 件（280）：試作 117（116）、本体候補 281（275）。
- 判定：allow 526（479）、deny 4（libfuzzer-sys〔NCSA〕、option-ext〔MPL-2.0〕、target-lexicon 0.12.16／0.13.5〔Apache-2.0 WITH LLVM-exception〕。**4件とも対象ターゲットのビルドに入らない**ので関門には掛からない）。
- 第三者表示の載せ方（対象ターゲット 285 件）：cargo about だけ 235、cargo about＋追補 50。ほかに Rust 標準ライブラリの追補 1（台帳 kind=tool）。追補は計 51 件。
- Apache-2.0 の NOTICE ファイルを持つ依存：0 件（対象ターゲットのクレートの配布物を再帰的に探して無し）。
- LICENSE 実物なし：31 件（増減なし）。うち対象ターゲットに入る 7 件（clipboard-win、harfrust、profiling、profiling-procmacros、quantette、zune-core、zune-jpeg）は、配布物の `.cargo_vcs_info.json` の commit からリポジトリの LICENSE 本文を取り、追補にした。残り 24 件は対象ターゲット外（macOS／Linux 向けなど）で表示の対象外と記録した。
- cargo about が LICENSE 実物があるのに汎用本文で出したもの：42 件（41。増えたのは windows-registry 0.6.1）。配布物の本文を写した追補を自動で作った。

### ツールの導入

- cargo-deny 0.22.3：`cargo install --locked cargo-deny` で導入（00:33〜00:44）。
- cargo-about 0.9.3：既定の機能では実行ファイルが入らず、`cargo install --locked cargo-about --version 0.9.3 --features cli` で導入（〜00:53）。
- 両方とも、同梱の Cargo.lock の serde／serde_core／serde_derive 1.0.229 が yanked という警告が出た（`--locked` なのでそのまま）。台帳 kind=tool に checksum と Cargo.lock の写しを記録。

## 3. G0 の合格条件（3.2.3）への自己判定

| 条件 | 自己判定 | 根拠 |
|---|---|---|
| 試作と本体候補の Cargo.lock の全クレートに台帳の記録があり、LICENSE の実物（または「無し」の明記と判定）が紐づく | **満たす** | 530/530。実物なし 31 件は「無し」と扱いを明記 |
| `cargo deny check` が通る（対象ターゲットで絞った設定） | **満たす** | 両集合で licenses／bans／sources／advisories のエラー 0（bans は複数版の警告だけ：本体候補 30、試作 18〔17。xcap 0.9 と 0.10 の2版が増えた〕。windows 系は windows-capture 2.0.1 が windows 0.62 を引くため 2 版。上限は ADR-009 で決める。licenses の警告は「許可一覧の SPDX のうち使われなかったもの」だけ：試作 2、本体候補 1） |
| 第三者表示にライセンス不明・本文欠落が無く、対象ターゲットの全クレートと supplement の全項目が載る | **満たす** | cargo about `--fail` が成功。対象ターゲットの全クレート（117／281）の名前と版が表示にあることを照合（欠け 0）。追補は試作 32・本体候補 51 件を連結。汎用本文で著作権行が落ちる 49 件（実物なし 7＋代用 42）は追補で本文を補った |
| LICENSE 実物なしクレートの一覧があり、全件に扱いが書かれている | **満たす** | `no-license-file.md`（31 件、未記入 0） |
| 表示の先頭に Cargo.lock と追補一覧のハッシュがあり、鮮度検査が通る | **満たす** | `cargo xtask check` が両集合で ok。追補を1バイト変えたとき・Cargo.lock を変えたときに検査が落ちることも確かめた |
| 資産の持ち込み走査（5.5）が通る | **一部** | 5.5-1（リポジトリ内）は ok（未登録の .png を置くと落ちることも確認）。5.5-2（依存）は G1a 反映後の集合でもやり直し、exe に入る埋め込みは無し（配布物全体を見る形に広げた）。5.5-3（exe の中のフォント署名）は exe がまだ無いので未実施 |
| 要再確認リストの全項目に、実物にもとづく判定と確認手段が書かれている | **一部（合格扱いにしない）** | 全 38 項目に確認手段と判定を記録。判定済み 27、一部判定 6（L8、F1・F5・F9・F12・F14）、未判定 5（F2・F6・F7・F11・F15。G2 の実測待ち（G1b は行わないため、実測は自前試作側だけで取る）） |
| QuickShot の根拠が SHA 固定で保全されている（3.2.5） | **満たす** | c4da0a5…（master HEAD＝v1.3.2）。Cargo.toml・Cargo.lock・README（英・中）・assets/fonts/LICENSE を保全し、git blob SHA が tree と一致 |
| F3 の出典を調査役が記録し、別セッションが記録の存在を確かめる | **前半のみ** | 出典（ShareX 公開 changelog 18.0.0・19.0.1）を記録。別セッションの確認は未実施 |

**総合**：G0 の「台帳・関門・第三者表示・鮮度検査・実物なし一覧・QuickShot の保全」は満たした。要再確認リストの実測待ち（11項目）と、exe の走査、F3 の別セッション確認が残るので、**G0 全体としては未完了**（G2 以降で閉じる項目がある）。

## 4. 未決定のまま残したもの・範囲外にしたもの

- **候補集合の中身は暫定**です。依存の候補は DESIGN 3.2 と PLAN-v2 3.4／6章から計画者が拾い（windows のフィーチャーの組も暫定）、G1a の部品一覧を 5章のとおり足した。本体候補には二者択一の候補（rqrr と rxing、arboard と clipboard-win、quantette と color_quant など）を両方入れてある。
- rxing 0.9.4 が image を `=0.25.8` に固定するため、本体候補の image は 0.25.8 で解決された（最新 0.25.10 と同居できない）。ADR-006（rqrr か rxing か）の材料。
- 判断項目（PLAN-v2 0.6 の D 項目、判断 #5）は一つも決めていない。G1b（QuickShot のビルド・実行）は、2026-12-21 の本人決定で行わないことが確定し、D8 は閉じた（`thread-msg-decisions.txt`、PLAN-v2 0.6 D8）。G1 は G1a で完結し、部品の実測は G2 の自前の試作で取る。
- `NOTICE`（自作分）は置いていない。著作権者の名義が未決定（D21）のため。
- 範囲外として行っていないもの：ADR-001 の文書化（14章「最初の一歩」4 は実装側の作業）、`AGENTS.md`／`CLAUDE.md` へのクリーンルーム条文の写し、`provenance/forbidden-patterns.toml` と `xtask check-access`、仕様書（16章）。
- git：7章のとおりローカルで初回コミットした。リモートの作成と push はしていない。

## 5. G1a の部品候補と G0-3 の候補集合の突き合わせ（G1a 合格条件の反映。2026-12-21）

突き合わせた元：`docs/g1a-report.md` の (c)（c-1 の部品一覧と、c-2「G2 と G0-3 へ渡す主な候補」の 9 系統）。G1a 報告 U-7 のとおり、台帳への反映は台帳役（この報告）が行う。

**版の扱い**：足したクレートの版は crates.io の最新で解決した。QuickShot の Cargo.lock の固定版（xcap 0.9.4、png 0.17.16 など）に合わせてはいない。ただし U-4（xcap を 0.9 系と 0.10 系のどちらで測るか）が未決定なので、試作用の集合にだけ 0.9 系も置いた。

| G1a の候補（c-2 の 9 系統） | 候補集合での扱い | 台帳の版（対象ターゲットの集合） |
|---|---|---|
| xcap | **足した**。本体候補・試作に 0.10 系、試作に 0.9 系（`xcap09` の別名。U-4 用） | 0.10.2（試作・本体候補）、0.9.11（試作） |
| arboard | 既にあった | 3.7.0（試作・本体候補） |
| global-hotkey | 既にあった | 0.11.0（試作・本体候補） |
| tray-icon（＋muda） | 既にあった | tray-icon 0.28.0、muda 0.22.3（本体候補） |
| image（＋png） | image は既にあった。png を**足した**（本体候補） | image 0.25.10（試作）／0.25.8（本体候補。rxing の固定による）、png 0.18.1（試作・本体候補） |
| windows／windows-sys／windows-registry | windows は既にあった。windows-sys 0.61 と windows-registry 0.6 を**足した**（本体候補。windows との一系統化は ADR-009） | windows 0.101.0・0.62.2、windows-sys 0.61.2・0.59.0、windows-registry 0.6.1 |
| winresource（ビルド時） | **足した**（本体候補の `[build-dependencies]`） | 0.1.34（本体候補） |
| toml | 既にあった | 1.2.3（本体候補） |
| rfd | **足した**（本体候補。比べるかは U-5 で未決定） | 0.15.4（本体候補） |

c-1 にあって候補集合に足さなかったもの：

- winit、softbuffer、fontdue、notify-rust：G1a が「計画の方式では使わない見込み（比較の参考に記録だけ）」としたため。G1a 報告に版つきで記録がある。
- serde（本体候補に既にある、1.0.230）、anyhow（推移的に入っている、1.0.105）、tempfile（推移的に入るが対象ターゲット外、3.27.0）、time（入っていない）：c-2 の主な候補に挙がっていない汎用の部品なので、直接は足していない。
- macOS だけで使う部品：対象ターゲットの外。

結果：c-2 の 9 系統（クレート数 13）は、すべて台帳と候補集合にある。足した後の候補集合で、cargo deny（エラー 0）、cargo about `--fail`（成功）、`cargo xtask check`（両集合 ok、追補 51 件が1対1、鮮度一致）が通った。依存の資産走査（5.5-2）も足した後の集合でやり直した（`provenance/dependency-assets.md` の追記）。

**U-6（ビルド時に外部ツールを呼ぶ依存の台帳での書き方）**：G1a が「G0 の判断に任せた」ので、台帳の書き方としてこう扱った（D 項目ではない）。winresource はクレートとして記録し（対象ターゲットの集合に入るので第三者表示にも載せる）、呼ぶ外部ツール（リソースコンパイラ）は、本体で採用してビルドに使う時点で kind = tool の項目を足す。exe に入るのはツールの出力（アイコン等のリソース）だけで、素材は資産の持ち込み走査の対象。`provenance/manual/build-tools.toml` に書き、台帳の winresource の notes に反映した。

**未決定のまま**：U-4（xcap の版）、U-5（rfd を比べるか）。どちらも候補に置いただけで、決めていない。

## 6. 訂正

- 前回（後続作業 1・2）の報告で、`provenance/tools/build_ledger.py` の更新時刻 01:20:16 を「誰が変えたか分からない」と書いたのは誤り。私（このセッション）が文言を直した時刻でした。

## 7. ローカルの初回コミット

- `kakitashi/` の現在の状態（骨組み・台帳・成果物一式）をローカルでコミットした。リモートの作成と push はしていない。
- コミット前の検査（2026-12-21T08:57）：`cargo xtask check --set spikes|main` が両方 ok、`cargo test -p xtask` が通過、`cargo check --workspace` が ok、ワークスペースの `cargo deny check` が ok。
- 秘密・私的データらしいファイル（.env、鍵、認証情報）と、監査用フォルダの差分メモは `kakitashi/` の中に無いことを確かめた（後者は開いていない。置き場は `kakitashi/` の外）。
- 改行の扱い：この PC の git はシステム設定で `core.autocrlf=true`。最初のコミットでは CRLF や混在の 28 ファイル（根拠の写しの LICENSE 類 17、ledger.toml、候補集合の Cargo.toml・about-output.txt など）が LF に変えられて保存されたので、`.gitattributes`（`* -text`）を置いて変換を止め、`git add --renormalize .` で保存し直してから、そのコミットを直した（push 前のローカルのコミット）。直した後、保存した中身と作業ツリーのバイトが全ファイルで一致することを確かめた。
- 別の場所への `git clone`（ローカル、スクラッチパッド）でも `cargo xtask check --set spikes|main` が両方 ok になり、取り出した中身が HEAD と一致した。ただし根拠の写しのパスが長い（最長でおよそ 200 文字）ため、深いフォルダに clone すると Windows の 260 文字制限で取り出しが失敗した。`git -c core.longpaths=true` を付けると取り出せた（設定は変えていない）。浅い場所（`C:\dev\…` 程度）なら問題ない。
- **初回コミット（`git log -1` の先頭ハッシュ）：`3ce50925d998bf24f3ff35eb5c7177f3d637e019`**（2026-12-21 08:57:30 +0900、ブランチ main）。
- この追記は、その後の2つ目のコミット（報告への追記だけ）に入れた。
