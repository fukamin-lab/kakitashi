# provenance/ — 来歴台帳と第三者表示（G0。PLAN-v2 3.2・5.3・5.4）

## 中身

| パス | 内容 |
|---|---|
| `ledger.toml` | 来歴台帳（1件＝1対象）。crate 530件＋手書き11件（repo 6、asset 1、tool 4）。2026-12-21T08:46 の生成分に、2026-12-22 にアイコン埋め込み用の Windows SDK rc.exe を追加。crate 項目は生成物で手で直さない |
| `manual/*.toml` | 手で書く台帳項目（repo・tool・asset）と、クレートごとの扱い（`crate_override`：LICENSE 実物なしの扱い、ビルド時に外部ツールを呼ぶ依存の注記〔`build-tools.toml`、G1a U-6〕） |
| `no-license-file.md` | LICENSE 実物なしクレートの一覧と扱い（生成物） |
| `dependency-assets.md` | 依存の配布物の資産ファイルと `include_bytes!` の走査（5.5-2） |
| `notices-supplement/` | 第三者表示の追補ファイル（台帳の `notice = …supplement:<file>` と1対1） |
| `evidence/<name>/<revision>/` | LICENSE 類の写し（crate は配布物から、`repo-<sha>/` はリポジトリの該当 commit から） |
| `candidates/<set>/` | 依存の候補集合（`spikes`＝G0-2 試作用、`main`＝G0-3 本体候補）。擬似パッケージの Cargo.toml／Cargo.lock、cargo metadata・cargo tree・cargo deny・cargo about の出力、`THIRD-PARTY-NOTICES.txt`（生成物） |
| `recheck/` | 要再確認リスト（3.2.4）の判定記録と crates.io の生データ |
| `audits/` | G1a の監査報告。`quickshot-c4da0a5e.md` は原本 `docs/g1a-report.md` の写し（バイト単位で同一、SHA-256 `3513ee81…7f0c`。2026-12-21T01:23 に配置。原本を直したら写しも置き直す） |
| `access-log/` | アクセスの記録（第7条） |
| `contamination-log.md` | 誤閲覧（第6条）と、来歴の疑い（3.3。G1a 報告 D-1〜D-6 を転記） |
| `tools/` | 台帳生成（`build_ledger.py`）と crates.io の照会（`cratesio_versions.py`）。Python 標準ライブラリだけ |
| `about-text.hbs` | cargo about のテキスト出力のひな形 |

## Windows 版の配布用表示（workspace）

配布時にはリポジトリ直下の [THIRD-PARTY-NOTICES.txt](../THIRD-PARTY-NOTICES.txt) を exe に同梱する。下記の候補集合 `main` と `spikes` は調査記録専用。配布物の作成・公開は別工程。

```powershell
cargo xtask notices --set workspace
cargo xtask check-notices --set workspace
cargo xtask check --set workspace
```

依存更新時に 1 行目で生成し、差分を確認してコミットする。2 行目は書き込まず再生成結果と全バイトを比較する。3 行目は同じ検査に加えて追補の対応とリポジトリ全体の資産検査を行う。生成・再照合には Python 3.11 以上の標準ライブラリと Cargo のローカルキャッシュを使う。

- `cargo tree --workspace --frozen --target x86_64-pc-windows-msvc --edges normal,build` で有効な依存を求める。通常依存とビルド時だけの依存を含む。ロックにだけある版は別欄に記載し、有効な依存と区別する。
- 全外部パッケージの名前・版・配布物チェックサムを台帳の allow と照合する。本文には証跡の SHA-256 を検証したライセンス原文を使い、同じバイト列の本文だけをまとめる。追補と自作分の LICENSE も含める。台帳・原文・追補に不足があれば生成を止める。
- リリースビルドでは、Cargo を再帰起動せず、記録したロック、マニフェスト、台帳、生成器、原文、追補と表示本文のハッシュを検査する。不一致時はビルドを止める。通常のビルドに Python は不要。

## 候補集合の表示を作り直す手順（kakitashi/ で。ネットワークは 1・2 と 4 の advisories だけ）

```sh
# 1. 依存の解決と取得（候補集合ごと）
cargo generate-lockfile --manifest-path provenance/candidates/<set>/Cargo.toml   # 版を上げるときだけ
cargo fetch --manifest-path provenance/candidates/<set>/Cargo.toml
# 2. 一覧
cargo metadata --format-version 1 --locked --manifest-path … > metadata-all.json
cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc … > metadata-x86_64-pc-windows-msvc.json
cargo tree --frozen -m … --target x86_64-pc-windows-msvc -e normal,build --prefix none --no-dedupe | sed -E 's/ \(.*$//' | sort -u | grep -v '^kakitashi-candidates' > tree-x86_64-pc-windows-msvc.txt
# 3. 第三者表示の材料
cargo about generate --frozen --fail -m … -c about.toml --format json -o …/about.json
cargo about generate --frozen --fail -m … -c about.toml -o …/about-output.txt provenance/about-text.hbs
# 4. 関門
cargo deny --locked --manifest-path … --config deny.toml check --show-stats licenses bans sources advisories
# 5. 台帳・一覧・追補（自動分）
python -X utf8 -I -B provenance/tools/build_ledger.py --session "<セッションID>"
# 6. 第三者表示の連結と検査
cargo xtask notices --set <set>
cargo xtask check --set <set>
```

## 注意（G0 で分かったこと）

- **対象ターゲットの集合は `cargo tree`（実際の機能解決）で決める。** `cargo metadata --filter-platform` は 13 件ほど多く出す（G1a 反映後の再生成で、試作 130 対 117、本体候補 294 対 281）。cargo about の集合は cargo tree と一致した。
- **cargo about 0.9.3 は、配布物の本文ファイルが `license-mit` のような小文字名だったり、二重ライセンスの片方のファイルしか無かったりすると、SPDX の汎用本文で代用する**（著作権行が落ちる。windows 系クレートの「Copyright (c) Microsoft Corporation」など）。build_ledger.py はこうしたクレート（G1a 反映後 42件）について、配布物の本文を写した追補を自動で作る。
- cargo about は `--frozen`（ネットワークなし）で使う。オンラインだとリポジトリから LICENSE を取りに行くが、取得元と版が記録に残らないため。
- `about.toml` の `no-clearly-defined` は 0.9.3 では真偽値で書けない（外した）。cargo-about 0.9.3 の導入には `--features cli` が要る。
- `deny.toml` の `--config` は 0.22.3 では `check` の前（グローバルな位置）に書く。
