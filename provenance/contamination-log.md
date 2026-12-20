# 誤閲覧・来歴の疑いの記録（PLAN-v2 4章 第6条、3.3 G1a）

## 1. 誤閲覧（4章 第6条）

| 日時 | セッション | 対象 | 見た範囲 | 対応 |
|---|---|---|---|---|
| — | — | 2026-12-21 時点で記録なし | — | — |

補足（2026-12-21、調査・台帳役 claude-code/b0d03e0f-afb5-47b2-9161-792aabfbf1c8）：
- QuickShot は SHA 固定のために、ファイル名の一覧（GitHub API の tree）と、Cargo.toml・Cargo.lock・README.md・README.zh-CN.md・assets/fonts/LICENSE だけを取得した。読んだのは Cargo.toml の `[package]` 節、README のライセンス表記の行、assets/fonts/LICENSE の本文。Cargo.lock は中身を読まずにハッシュだけを取った。ソースコード（src/、build.rs、scripts/）は開いていない。
- 区分 II の Snapt・screenit・Snipping Tool Ultralite・nano-snipper・snipdeck は clone せず、LICENSE・README・Cargo.toml（Ultralite は THIRD_PARTY_NOTICES.md も）だけを取得し、読んだのはライセンスの記述だけ。
- このセッションは調査・台帳役で、実装役を務めない（4章 第9条）。依存クレート（区分 I の候補）の配布物は、F1・F9・F10 の確認と資産の走査のために一部を読んだ（xcap、arboard、image、ab_glyph、owned_ttf_parser、imageproc、rqrr）。

## 2. 来歴の疑い（PLAN-v2 3.3「監査で来歴に疑いが出た場合」）

- 対象：QuickShot（`https://github.com/simmzl/QuickShot`）、固定 SHA `c4da0a5ec9f8287244600f827f8a64a0929ff831`（master の HEAD＝v1.3.2）
- 出典：G1a 監査報告 `docs/g1a-report.md` の「(d) 来歴上の懸念」D-1〜D-6（監査役セッション。報告の作成日 2026-12-21。監査の取得日時 2026-12-21T00:32:40+09:00）。報告ファイルの SHA-256 `3513ee819400f1c20aaacb9b12e937f7dbadaf58c603b723e3dcc3e440d97f0c`。写しは `provenance/audits/quickshot-c4da0a5e.md`（同一の SHA-256）。
- 転記：2026-12-21T01:23+09:00、調査・台帳役 claude-code/b0d03e0f-afb5-47b2-9161-792aabfbf1c8。報告の記載だけを写した（QuickShot のファイルと、監査役の作業メモは開いていない）。
- 全体の位置づけ（報告による）：どれも「外部コードを持ち込んだ証拠」ではなく、来歴を確かめられないことの記録。ADR-001 が A（純スクラッチ）でコードは移植しないので、Kakitashi の配布物への影響は無い。影響は、実装役へ渡す挙動の説明の範囲（線引き）だけ。
- 線引き基準（報告 U-1）：本人が「現行維持（緩めない）」と決定（2026-12-21、後続作業の割り当てによる伝達）。したがって下の D-2 で線引きの外に置いたファイルの説明は、実装役へ渡さないまま。

| # | 日時（確認） | ファイル・範囲 | 疑いの内容 | 根拠（確認手段。報告の記載） | 扱い（報告の記載＋転記時の補足） |
|---|---|---|---|---|---|
| D-1 | 2026-12-21 | リポジトリのルート（`LICENSE`・`LICENSE-MIT`・`LICENSE-APACHE` が無い） | LICENSE の実物が無い。ライセンスの根拠は `Cargo.toml` の `license = "MIT OR Apache-2.0"` と README の「© Simmzl」だけ | `git ls-files`（監査役）。G0 でも GitHub API の tree で同じ結果（台帳 kind=repo QuickShot、要再確認 L3） | 台帳 `verdict = reference-only` のまま |
| D-2 | 2026-12-21 | commit `d8dc179`（3,815 行追加：`native_text.rs` 全体、`present.rs`、`text.rs` の大半、`toolbar.rs` の書き直しなど）と commit `99a4976`（2,754 行追加：`snap/windows.rs`・`windows_notification.rs`・`flash.rs`・`fullscreen_save.rs`・`windows_mouse.rs` の全体など） | 大きな一括追加。対応する設計文書が無く、追加されたファイルの多くは以後一度も変更されていない | `git log --shortstat`、`git log --follow`、`git blame`（監査役） | 線引きの基準 R1・R1' で**線引きの外**（実装役へ挙動の説明を渡さない）。計画 3.3「同じ作者の他のファイルの扱いにも反映」については、報告 a-2 の判定に従う（転記時に新たな判断はしていない） |
| D-3 | 2026-12-21 | commit の作者の名義（184 件） | 作者は3つの名義（172 件・10 件・2 件）。172 件は企業のドメインのメールで、README の著作権者の表記とは別の名義。業務として書かれたコードなら権利が雇用主に属する可能性があるが、外からは確かめられない | `git log --format='%an <%ae>'`（監査役） | 記録だけ。コードを使わないので配布物への影響なし。（転記時：個人のメールアドレスと企業ドメインの名前は、この記録には写さない。必要なら報告の原本を見る） |
| D-4 | 2026-12-21 | `docs/superpowers/`（17 本） | AI の支援で書かれた形跡（TDD の作業項目に分けた実装計画と設計書。コーディングエージェント向けの作業手順の形式と読める [推定]）。コードの大半が AI の生成物である可能性があり、既存のコードを再現した部分を含むかは判定できない | 監査役がファイル名と規模を確認（中身は読んでいない） | 記録だけ。基準 R4 で設計文書も渡さない |
| D-5 | 2026-12-21 | `assets/fonts/LICENSE`（141 バイト）、`assets/fonts/lucide.ttf`（3,784 バイト） | 同梱フォントの表示の欠け。LICENSE は JetBrains Mono（OFL 1.1）にしか触れず、Lucide のアイコンフォントの表示が無い | 監査役の確認。G0 でも同じ（要再確認 L4。Lucide の上流 LICENSE は ISC＋Feather 由来分 MIT） | 記録だけ。基準 R3 で渡さない。Kakitashi はフォントを同梱しない（第5条8） |
| D-6 | 2026-12-21 | 監査の走査の範囲全体（報告 a-1） | 積極的な汚染の兆候（他プロジェクトを指すコメント、著作権表示、他製品名、「ported from」の類）は**見つからなかった** | 報告 a-1 の走査（監査役） | —（陰性の結果として記録） |
