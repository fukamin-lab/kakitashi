# 要再確認リスト（PLAN-v2 3.2.4）の判定記録

- 記録者：claude-code セッション b0d03e0f-afb5-47b2-9161-792aabfbf1c8（調査・台帳役。QuickShot のソースは読んでいない。区分 II のリポジトリはコードを開いていない）
- 確認は読み取りだけ（Issue・PR・メールなどの送信はしていない）。
- 判定の区分：**判定済み**（実物で決着）／**一部判定**（実物で分かった部分と、実測待ちの部分がある）／**未判定**（この段階の手段では決まらない。確かめる場所を書く）／**記録のみ**（計画が記録だけで足りるとした項目）
- 共通の確認手段
  - **[CIO]** crates.io API `GET https://crates.io/api/v1/crates/<name>`（2026-12-21T00:37:35+09:00 取得。生データ `provenance/recheck/cratesio-2026-12-21.json`。取得スクリプト `provenance/tools/cratesio_versions.py`）
  - **[CRATE]** crates.io の配布物：`cargo fetch` で展開したもの（`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/<name>-<ver>/`、Cargo.lock の checksum で同一性を固定）、または `https://static.crates.io/crates/<n>/<n>-<v>.crate`（2026-12-21T00:52:48+09:00 取得）
  - **[MS]** Microsoft Learn／microsoft.com のページを取得エージェント（WebFetch）で読み、逐語の引用を得た（2026-12-21、各 HTTP 200）
  - **[GH]** `git ls-remote` で SHA を固定し、その SHA の LICENSE・README・Cargo.toml だけを raw 取得（台帳 kind=repo の項目）

## 版数（V）

判定の考え方：資料の値のどちらが正しいかではなく、「2026-12-21 時点の crates.io の最新安定版」と、資料の値がその時点で実在する版かを記録する。採用する版は候補集合の Cargo.lock（`provenance/candidates/<set>/Cargo.lock`）で固定した。

| # | 対象 | 判定 | 結果 | 手段 |
|---|---|---|---|---|
| V1 | global-hotkey | 判定済み | 最新安定版 **0.11.0**（DESIGN の値と一致）。0.8.0 は古い版 | [CIO] |
| V2 | tray-icon | 判定済み | 最新安定版 **0.28.0**（DESIGN と一致）。0.24.x は古い版 | [CIO] |
| V3 | arboard | 判定済み | 最新安定版 **3.7.0**（DESIGN と一致）。3.6.1 は古い版 | [CIO] |
| V4 | display-info | 判定済み | 最新安定版 **0.5.10**（DESIGN と一致）。ライセンスは Apache-2.0 | [CIO] |
| V5 | ort | 判定済み | 安定版なし。最新は **2.0.0-rc.15**（2026-10-19、MIT OR Apache-2.0。DESIGN と一致）。rc.13 は古い | [CIO] |
| V6 | ocrs | 判定済み（記録） | 最新 **0.14.0**（DESIGN の「0.12〜0.14 系」の上端。0.12.2 は古い）。不採用 | [CIO] |
| V7 | rqrr | 判定済み | 最新 **0.11.0**（2026-09-02）。0.10.1 は古い版。ライセンス `(MIT OR Apache-2.0) AND ISC` | [CIO] |
| V8 | gif | 判定済み | 最新 **0.14.2**。0.13.1 は古い版 | [CIO] |
| V9 | xcap | 判定済み | 最新 **0.10.2**（2026-12-19 公開）。資料の 0.10.1・0.9.x はどちらも最新ではない。ライセンス Apache-2.0 | [CIO] |
| V10 | egui／eframe | 判定済み | 両方とも最新 **0.38.1**（2026-12-15）。DESIGN の 0.38.0、PATHS-AB の eframe 0.36 は古い | [CIO] |
| V11 | 古い値の疑い | 判定済み | rusqlite **0.44.0**（DESIGN 0.32/0.33 は古い）、directories **6.0.0**（5.0.0 は古い。計画は使わない）、toml **1.2.3+spec-1.1.0**（0.8.x は古い）、openh264 **0.9.10**（0.6.0 は古い）、vello **0.12.1**（0.5.0 は古い）、gif **0.14.2**（0.13.1 は古い）。REVIEW の指摘どおり DESIGN の値は古かった | [CIO] |

## ライセンス表記・来歴（L）

| # | 対象 | 判定 | 結果 | 手段 |
|---|---|---|---|---|
| L1 | cosmic-text | 判定済み | 0.19.0 の配布物の Cargo.toml は `MIT OR Apache-2.0`、本文ファイルは LICENSE-MIT と LICENSE-APACHE。**Zlib は含まない**（PARTS-SURVEY の「OR Zlib」は誤り。Zlib を含むのは fontdue 0.9.5 の `MIT OR Apache-2.0 OR Zlib`） | [CRATE] cosmic-text-0.19.0（sha256 be17b688…）、[CIO] |
| L2 | opencv クレート | 判定済み（記録） | 0.102.0 の Cargo.toml は `MIT`、LICENSE は MIT（「Copyright 2016-2018 — The OpenCV-Rust binding developpers」）。DESIGN の「MIT（バインディング）」が実物と一致。PARTS-SURVEY の「Apache-2.0」は OpenCV 本体のことと見られる（本体は確認していない）。不採用 | [CRATE] opencv-0.102.0（sha256 b23fa780…） |
| L3 | QuickShot | 判定済み | 根拠の SHA を **c4da0a5ec9f8287244600f827f8a64a0929ff831**（master の HEAD＝タグ v1.3.2）に固定。その SHA のルートに LICENSE 類は**無い**（tree で確認）。根拠は Cargo.toml の `license = "MIT OR Apache-2.0"` と README（英・中）の「MIT or Apache-2.0 … © Simmzl」だけ。GitHub API の license 判定は null。判定 `reference-only`（ADR-001=A） | [GH]、台帳 kind=repo QuickShot |
| L4 | Lucide | 判定済み（記録） | lucide-icons/lucide の HEAD 800d7ece… の LICENSE は **ISC ＋ Feather 由来のアイコンについて MIT**（Copyright (c) 2013-present Cole Bemis）。REVIEW の「Feather 由来の MIT 表示も要る」が実物と一致。QuickShot の assets/fonts/LICENSE は JetBrains Mono（OFL-1.1）だけを書き、lucide.ttf の表示は無い。全置換するので使わない | [GH] |
| L5 | nano-snipper | 記録のみ | HEAD ff9fde5e… の Cargo.toml と README は MIT と書くが、**LICENSE ファイルの実物は無い**（tree で確認。GitHub API の license=null）。`reference-only` | [GH] |
| L6 | snipdeck | 記録のみ | HEAD a098b938… の LICENSE は **MIT**（Copyright (c) 2026 Hasan Salihoğlu）。DESIGN の結論は実物と一致（ただし根拠に挙げた PATHS-AB には記載が無かった）。`reference-only` | [GH] |
| L7 | Snipping Tool Ultralite | 記録のみ | HEAD bac83746… の LICENSE は MIT（著作権行：Snipping Tool UL contributors／Real-Fruit-Snacks）。THIRD_PARTY_NOTICES.md は HydroShot v1.1.3（commit f84df6b6…、MIT）由来と記載。**上流 Real-Fruit-Snacks/HydroShot は 404**（2026-12-21T00:51:14+09:00）で、MIT でない版があったかは確かめられない。`reference-only` | [GH] |
| L8 | ocr-rs | 一部判定 | 2.4.1 のクレートは `Apache-2.0`（LICENSE も Apache-2.0）。README は PP-OCRv4/v5/v6（tiny・small・medium）のモデルを `models/` に置く方式で、**モデルのファイルはクレートに含まれない**。PP-OCRv6 の small/medium が日本語対応、tiny は日本語非対応と README に記載。**「モデルも Apache-2.0」の裏付けは README に無い**（README に license の記述なし）。モデルの配布元（PaddleOCR）のライセンスは未確認。代替を採るときに確認する | [CRATE] ocr-rs-2.4.1（sha256 e1df6571…） |
| L9 | clipboard-rs | 判定済み | 0.3.6 の配布物に **LICENSE（MIT、Copyright (c) 2024 桃树夭）がある**。Cargo.toml も `MIT` | [CRATE] clipboard-rs-0.3.6（sha256 ccca87ae…） |
| L10 | directories → dirs-sys → option-ext | 判定済み | directories 6.0.0 → dirs-sys 0.5.0（無条件の依存）→ option-ext 0.2.0（**MPL-2.0**、無条件の依存）。**Windows でも MPL-2.0 を引き込む**。計画は directories を使わない（6.10）。本体候補では tray-icon 0.28.0 → dirs 7.0.0 → dirs-sys → option-ext が Cargo.lock に載るが、dirs は Linux／BSD 限定の任意依存なので **x86_64-pc-windows-msvc のビルドには入らない**（cargo tree で確認。台帳 option-ext は targets=no、verdict=deny のまま関門に掛からない） | [CRATE] directories-6.0.0、dirs-sys-0.5.0、tray-icon-0.28.0 の Cargo.toml、[CIO]、cargo tree |
| L11 | unicode-ident | 判定済み | 1.0.27 は `(MIT OR Apache-2.0) AND Unicode-3.0`。Unicode-3.0 は許可リストにある。本体候補・試作の両方で対象ターゲットに入る（proc-macro2 経由のビルド時依存） | [CIO]、台帳 |
| L12 | Snapt・screenit | 記録のみ | Snapt（HEAD 4db42325…）は MIT（LICENSE 実物あり）。screenit（HEAD 18dc5cab…）は資料の「Apache-2.0」に対し実物は **MIT OR Apache-2.0**（LICENSE-MIT と LICENSE-APACHE）。GPL 由来コードの混入はコードを開かない方針なので判定しない。`reference-only` で固定 | [GH] |

## 挙動・事実（F）

| # | 対象 | 判定 | 結果 | 手段 | 残り |
|---|---|---|---|---|---|
| F1 | xcap の Windows での取得経路 | 一部判定 | xcap 0.10.2 の配布物：**既定（`wgc` 機能なし）のモニタ撮影は GDI の `BitBlt`**、`wgc` 機能を付けると WGC（`GraphicsCaptureItem`）。DXGI Desktop Duplication（`DuplicateOutput1`）は HDR 取得の関数（`capture_monitor_with_preview` 等）と、`wgc` なしの録画器で使う。資料の「既定は DXGI」（PATHS-AB）も「WGC」（PARTS-SURVEY）も、0.10.2 の静止画の既定とは一致しない | [CRATE] xcap-0.10.2 の Cargo.toml の features と src/windows/capture.rs・impl_monitor.rs・mod.rs（ファイル名と分岐の確認） | 速さと写り方は G2(a) |
| F2 | QuickShot「0.2 秒未満」「約 2 MB」 | 未判定 | README の主張として記録するだけ。G1b（QuickShot のビルド・実行）は 2026-12-21 の本人決定で行わないことが確定し、D8 は閉じた（thread-msg-decisions.txt、PLAN-v2 0.6 D8・3.2.4 F2）。QuickShot の値は測らず、計画のどの判断にも使わない | — | G2 の実測待ち（G1b は行わないため、実測は自前試作側だけで取る。QuickShot との比較はしない） |
| F3 | ShareX の履歴と SQLite | 判定済み（出典の記録） | ShareX の公開 changelog（https://getsharex.com/changelog）に、**ShareX 18.0.0（2025-08-12）**「History & image history is now using SQLite database instead of JSON text.」「History.json will be automatically migrated to History.db on ShareX startup.」、**19.0.1（2026-01-20）**「Use `Microsoft.Data.Sqlite` library instead of `System.Data.SQLite` library.」とある（ソースは開いていない）。注：取得したページは長く、逐語で読めたのは前半約 4 万字。13.1.0 の「History is now stored as JSON instead of XML」は要約にしか出ておらず未照合。計画のとおり、この記述は仕様から外し、出典だけを残す | [MS 以外] 取得エージェント（WebFetch）、2026-12-21 | 段の完了時の別セッションが記録の存在を確かめる（第7条） |
| F4 | `WDA_EXCLUDEFROMCAPTURE` は Windows 10 2004 以降 | 判定済み | 公式：「WDA_EXCLUDEFROMCAPTURE 0x00000011 … Introduced in Windows 10 Version 2004.」「Setting the display affinity to WDA_EXCLUDEFROMCAPTURE on previous version of Windows will behave as if WDA_MONITOR is applied.」 | [MS] https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity | 実際の写り方は G2(a)・段6 |
| F5 | WGC の `IsBorderRequired` は実質 Windows 11 以降 | 一部判定 | 公式の要件：「Windows 10, version 2104 (introduced in 10.0.20348.0)」、API contract「Windows.Foundation.UniversalApiContract (introduced in v12.0)」（ページの表記のまま。「2104」の表記は取得エージェントが要注意と報告）。この PC（ビルド 26300）は 20348 以上。クライアントの Windows 10 で使えないかは、Windows 10 のビルド番号との比較が記憶頼りなので未確認（対象は Windows 11 専用なので影響は小さい） | [MS] https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.isborderrequired | 段6の開始時（F12 と一緒に） |
| F6 | `OcrEngine.MaxImageDimension` は 2600 px | 未判定 | 公式ページは「Gets the maximum image pixel dimensions supported by the OCR engine.」とだけあり、**数値の記載が無い** | [MS] https://learn.microsoft.com/en-us/uwp/api/windows.media.ocr.ocrengine.maximagedimension | G2(d) で実行時の値を読む |
| F7 | `RegisterHotKey` は UIPI で遮断されない | 未判定 | 公式ページに UIPI・昇格した窓についての記述は**無い**（OS 既定のホットキーが前面のアプリの登録で上書きされうる、という記述だけ） | [MS] https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey | G2(e) の実測待ち（G1b は行わないため、実測は自前試作側だけで取る） |
| F8 | Windows 10 のサポート終了と個人向け延長 | 判定済み | Windows 10 Home/Pro：「Windows 10 will reach end of support on October 14, 2025.」表の Retirement Date「10/15/2025 6:59:59 AM」。個人向け ESU：「You can enroll in ESU any time until the program ends on October 12, 2027.」「Both enrollment options provide extended security updates through October 12, 2027.」（対象 OS は Windows 11 専用に確定済みなので、判断への影響は無い） | [MS] https://learn.microsoft.com/en-us/lifecycle/products/windows-10-home-and-pro 、https://learn.microsoft.com/en-us/windows/whats-new/extended-security-updates 、https://www.microsoft.com/en-us/windows/extended-security-updates | — |
| F9 | arboard が PNG を併記するか | 一部判定 | arboard 3.7.0 の Windows 実装の `set_image` は、`EmptyClipboard` の後に **登録形式「PNG」を先に、続けて `CF_DIBV5`** を書く（コメントに「一部のアプリは最初の形式を使うので PNG を先に置く」）。`CF_DIB` は明示しては書かない（OS の自動変換に任せる形。自動変換の有無は未確認） | [CRATE] arboard-3.7.0 src/platform/windows.rs | 貼り付け先での結果は G2(c) |
| F10 | image クレートの WebP 書き出しは可逆のみ | 記録のみ | image 0.25.10 の `WebPEncoder` は「Right now only **lossless** encoding is supported.」（`new_lossless` だけ）。v1 は WebP を使わない | [CRATE] image-0.25.10 src/codecs/webp/encoder.rs | — |
| F11 | `PrtSc` 等の `RegisterHotKey` と OS の標準動作 | 未判定 | 実機での試験が要る | — | G2(e) |
| F12 | WGC の枠なし取得のアクセス要求 | 一部判定 | 公式：枠を消すには「your app must get consent from the user by calling GraphicsCaptureAccess.RequestAccessAsync, passing in the value GraphicsCaptureAccessKind.Borderless.」、`RequestAccessAsync` の注記「you must declare the graphicsCaptureWithoutBorder capability in your app's package manifest.」。**パッケージ化しないアプリでの扱いはページに記載が無い**（未確認） | [MS] …/graphicscapturesession.isborderrequired 、…/graphicscaptureaccess.requestaccessasync 、…/graphicscaptureaccesskind | 段6の開始時に実機で確かめる |
| F13 | 所有者なし（`OpenClipboard(NULL)`）で開くと書き込みが失敗する、という公式の記述 | 判定済み（記述の有無） | 公式に記述あり：OpenClipboard「If an application calls OpenClipboard with hwnd set to NULL, EmptyClipboard sets the clipboard owner to NULL; this causes SetClipboardData to fail.」、EmptyClipboard にも同趣旨 | [MS] …/nf-winuser-openclipboard 、…/nf-winuser-emptyclipboard | 実際の挙動は G2(c) |
| F14 | UIA のクライアント側のタイムアウト設定 | 一部判定 | 公式：`IUIAutomation2` に `get_/put_ConnectionTimeout`（要素の取得で提供側の応答を待つ時間）と `get_/put_TransactionTimeout`（要素の情報の取得で待つ時間）がある。最小クライアント Windows 8。**効くかどうかは未確認** | [MS] https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nn-uiautomationclient-iuiautomation2 | 段E の開始時（G1a で QuickShot の扱いも見る） |
| F15 | トレイのバルーンと通知センター・応答不可モード | 未判定 | 公式ページに通知センター・集中モードの記述は**無い**。`NIIF_RESPECT_QUIET_TIME`（新しい利用者の最初のログオンから1時間の「quiet time」には出さない）の記述だけ | [MS] https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-notifyicondataw | G2(c) の期間中に小さく試す |

## 集計

- 判定済み（記録のみ・出典の記録を含む）：V1〜V11（11件）、L1〜L7・L9〜L12（11件）、F3・F4・F8・F10・F13（5件）
- 一部判定：L8、F1・F5・F9・F12・F14（6件）
- 未判定：F2・F6（G2(d)）・F7（G2(e)）・F11（G2(e)）・F15（G2(c)）（5件）。いずれも G2 の実測待ち（G1b は 2026-12-21 の本人決定で行わないことが確定し D8 は閉じたため、実測は自前試作側だけで取る。F2 は QuickShot の主張を記録するだけで判断に使わない）
- G0 の合格条件「要再確認リストの全項目に、実物にもとづく判定と確認手段が書かれている」に対しては、全項目に確認手段と現時点の判定（未判定を含む）を書いた。機材や実測が要る項目は「未検証」のまま G2 以降へ回す（合格扱いにしない）。
