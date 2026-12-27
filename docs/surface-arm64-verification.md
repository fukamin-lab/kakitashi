# Surface Pro 12（ARM64）でのネイティブビルド検証

- 確認日時：2026-12-27 18:45〜20:33 JST（同日 09:04 の初回は接続できず停止。経緯は 9 章）
- 対象コミット：8e0de4d（この PC の `main` を Surface へ複製）
- 製品コードは変更していない。ビルドを通すための修正は、Surface の使い捨てコピーにだけ当てた

## 1. 判定

| 問い | 判定 |
|---|---|
| 無変更のソースで、ネイティブにビルドできるか | **できない**。録画用 C++ を x64 用に固定している `crates/app/build.rs` で止まる |
| 追加があればできるか | **できる**。標準ツールの導入（3 章）と `build.rs` の小さな修正（5 章）で、exe が 3 本ともビルドできた |
| この PC からのクロスコンパイル | 可能な見込み（**未実施**）。同じ `build.rs` の修正と、この PC への ARM64 ツールの追加が必要 |
| 当面、今の x64 版を Surface で使えるか | 標準 OCR と PP の補助処理はエミュレーションで動いた。**画面操作を含むアプリ全体は未確認** |

**残る最大の未確認は、利用者の画面での操作**（常駐、ホットキー、撮影、注釈、貼り付け）。ネイティブ版でも確認していない。

## 2. Surface の環境（導入前。確認した事実）

| 項目 | 状態 |
|---|---|
| 機種 | Surface Pro 12in 1st Ed with Snapdragon。Snapdragon X Plus 8 コア、RAM 15.6 GB |
| OS | Windows 11 Home 26H2、26300.10253。**ARM64** |
| 空き容量 | C: 112.2 GB |
| あったもの | git、winget、PowerShell 7、Python 3.12（ARM64）、Windows OCR の日本語、VC++ ランタイム（ARM64 と x64） |
| なかったもの | Rust、MSVC Build Tools、Windows SDK |

## 3. 導入したもの

すべて SSH のセッション（session 0）から、画面を出さずに導入した。再起動の要求はない。

| 導入物 | 内容 |
|---|---|
| Rust 1.98.1 | ARM64 ホスト版。`rustup-init` は公式の SHA-256 と一致。利用者の PATH は変更していない |
| Visual Studio Build Tools 2022（17.14） | `Component.VC.Tools.ARM64`、`Component.Windows11SDK.26100`、`Workload.VCTools`。導入プログラムの署名は Microsoft で有効 |

- **`Workload.VCTools` も必要だった。** ARM64 のコンポーネントと SDK だけでは `ext\vcvars.bat` が入らない。その状態の `vcvarsarm64.bat` は「初期化済み」と表示するのに、`cl` が見つからない。
- `Component.VC.Tools.x86.x64` は入れていない。

## 4. 試しビルドの結果（確認した事実）

コマンド：`cargo build --release --locked --workspace --keep-going --target aarch64-pc-windows-msvc`

| 版 | 結果 |
|---|---|
| A 無変更 | **失敗**。`crates/app` のビルドスクリプトで停止。PP 補助 exe など、ほかのクレートは通る |
| C コンポーネントの検査だけ緩め、`vcvars64.bat` はそのまま | **失敗**。コンパイルは通り、リンクで停止。x64 のツールを足すだけでは解決しないことを示す |
| B ARM64 対応の修正（5 章） | **成功** |

A の最初のエラー（原文）：

```text
thread 'main' (17780) panicked at crates\app\build.rs:108:5:
MSVC x64 build tools required
```

C のエラー（原文から抜粋）：

```text
record.obj : fatal error LNK1112: モジュールのコンピューターの種類 'x64' は対象コンピューターの種類 'ARM64' と競合しています。
```

B でできた exe（3 本とも PE の machine は 0xAA64 = ARM64）：

| exe | サイズ | SHA-256 |
|---|---|---|
| kakitashi.exe | 1,500,160 | `ed35b8bb247998ab5a2b5499187145184de5ed91ae4b14d557686dc73b607173` |
| kakitashi-ocr-pp.exe | 3,999,744 | `71a6e0c61e66f319c74cb3df48d7f85b3302f230b23cc9417d07fc1522e51ef4` |
| xtask.exe | 312,832 | — |

## 5. 必要な変更

### ビルドに必須（試した修正そのもの。製品には未適用）

```diff
--- a/crates/app/build.rs
+++ b/crates/app/build.rs
@@ -88,6 +88,13 @@
 // Compile against the installed Windows SDK; no downloaded bindings or codecs.
 fn recording() {
     println!("cargo::rerun-if-changed=record");
+    let arm = env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64");
+    let native = env::var("HOST").unwrap().starts_with("aarch64");
+    let (component, vcvars) = match (arm, native) {
+        (true, true) => ("Microsoft.VisualStudio.Component.VC.Tools.ARM64", "vcvarsarm64.bat"),
+        (true, false) => ("Microsoft.VisualStudio.Component.VC.Tools.ARM64", "vcvarsamd64_arm64.bat"),
+        (false, _) => ("Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "vcvars64.bat"),
+    };
     let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
     let vswhere = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap())
         .join("Microsoft Visual Studio/Installer/vswhere.exe");
@@ -97,15 +104,15 @@
             "-products",
             "*",
             "-requires",
-            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
+            component,
             "-property",
             "installationPath",
         ])
         .output()
         .expect("Visual Studio Build Tools");
     let vc = PathBuf::from(String::from_utf8_lossy(&result.stdout).trim())
-        .join("VC/Auxiliary/Build/vcvars64.bat");
-    assert!(vc.is_file(), "MSVC x64 build tools required");
+        .join("VC/Auxiliary/Build").join(vcvars);
+    assert!(vc.is_file(), "MSVC {component} required");
     let obj = out.join("record.obj");
     let status = Command::new("cmd.exe")
         .args(["/d", "/c", "record\\compile.cmd"])
```

`(true, false)` の行はクロスコンパイル用で、**動かしていない**。残りの行のうち、x64 向けの分岐も、この修正版では動かしていない。

### 正式に対応するなら直す箇所（ビルドは止まらない）

| 箇所 | 今の状態 |
|---|---|
| `rust-toolchain.toml`、`about.toml`、`deny.toml` | 対象が x64 だけ |
| `xtask` の第三者表示の検査 | 対象を `x86_64-pc-windows-msvc` に固定。ARM64 でも合格するが、表示の対象名は x64 のまま。依存クレートの一覧は、x64 と ARM64 で同じだった |
| `scripts/test-recording.ps1` | x64 のツールに固定 |
| PP の一式の識別子 `PACK_ID` | アーキテクチャを含まない。x64 用と ARM64 用のフォルダー名が同じになり、取り違えても名前では分からない |

## 6. 動作の確認（B の exe。すべて session 0、合成画像）

| 対象 | 結果 |
|---|---|
| 単体テスト（ワークスペース全体） | `h_timing` の 1 件を除いて合格 |
| `h_timing`（照合 1 回 180 ms 以下） | 並列実行では 255.3 ms で不合格。**単独では 19.5 ms で合格**。照合の正しさではなく、時間だけの検査 |
| Windows OCR（手書きの WinRT 定義） | **12 枚すべて、この PC の結果と文字が一致**。アプリの処理を通した往復テスト（10 回）も合格 |
| PP 補助 exe（rten） | 12 枚を読めた。11 枚は PC の保存済み結果と一致。残る 1 枚も、現行の x64 版を PC で動かした結果と一致した（保存済みの結果が古かった） |
| 録画（エンコード、音声の時計、映像と音声の同期、停止、取消、切断、強制終了後の復旧） | 下の 1 件を除いて合格 |
| 録画の復旧テスト（高速投入） | **不合格。5 回中 5 回再現** |
| 起動 | プロセスは起動し、6 秒間動き続けた。**常駐の開始は確認できていない**。session 0 にはタスクトレイがなく、開始を示すログも残らなかった |

### 録画の復旧テストの不合格

10 秒分の映像を約 0.6 秒で流し込み、直後に強制終了するテスト。300 枚のうち 120 枚以上の復旧が条件。

| 環境 | 復旧した枚数 | 判定 |
|---|---|---|
| Surface、ARM64 版 | 68〜87 | 不合格 |
| Surface、x64 版（エミュレーション） | 125〜164 | 合格 |
| この PC、x64 版 | 289〜290 | 合格 |

- 復旧したファイルは読めた。短いだけで、壊れてはいない。
- 実時間で約 6.2 秒録画して強制終了するテストは合格し、5.7 秒分が残った。
- 推定：書き込みが実時間より速すぎて、エンコード待ちの映像が失われている。実際の録画への影響は小さい見込み。ハードウェアエンコーダーの使用有無と、高解像度や長時間の録画は確認していない。

### 所要時間（参考。1 回ずつの測定）

| 処理 | Surface、ARM64 版 | Surface、x64 版（エミュレーション） | この PC、x64 版 |
|---|---|---|---|
| Windows OCR 12 枚の中央値 | 0.96 秒 | 1.18 秒 | 1.84 秒 |
| PP 補助、同じ 4 枚の合計 | 26.0 秒 | 30.1 秒 | 同条件の測定なし |

この PC では別の作業も動いていたため、機種の優劣の比較には使えない。

## 7. リポジトリの分析

| 対象 | 分かったこと |
|---|---|
| 録画の C++（ADR-014） | x86 専用の命令やインラインアセンブリはない。ARM64 用にそのままコンパイルできた。問題は `build.rs` のツール指定だけ |
| Windows OCR（O2） | ポインターと 32 ビット値だけを渡す COM 呼び出し。ARM64 でも同じ定義で動いた |
| rten | AVX2／AVX-512 は x86_64 のときだけ使う。ARM64 用の NEON 実装があり、dotprod と i8mm は実行時に判定する。ライセンス調査で未確認だった **NEON 対応は確認できた** |
| 撮影、クリップボード、ホットキー、貼り付け | 通常の Win32 API（`BitBlt`、`SetClipboardData`、`RegisterHotKey`、`SendInput`）。ほかのプロセスに入り込むフックはない。**実際の画面での動作は未確認** |
| `rc.exe` | `build.rs` は x64 版を呼ぶ。Surface ではエミュレーションで動いた |

## 8. クロスコンパイルと x64 エミュレーション

### この PC からのクロスコンパイル（未実施）

確認した事実：この PC には ARM64 用の SDK ライブラリがある。Rust の `aarch64-pc-windows-msvc` と、MSVC の ARM64 ツールはない。

必要なもの：

1. `rustup target add aarch64-pc-windows-msvc`
2. Build Tools への `Component.VC.Tools.ARM64` の追加
3. 5 章の `build.rs` の修正

Rust の公式文書は、Windows 上での別アーキテクチャ向けビルドに対応するとしている（[windows-msvc](https://doc.rust-lang.org/rustc/platform-support/windows-msvc.html)、2026-12-27 検索結果で確認）。この PC に追加する許可は今回の範囲にないため、導入していない。

クロスコンパイルで分かるのは、ビルドできることまで。OCR の結果、録画、NEON の計算、画面操作は ARM64 の実機でしか確かめられない。ネイティブでビルドできるので、必須の手段ではない。

### x64 版をそのまま使う場合

- 確認した事実：同じコミットの x64 版で、Windows OCR の 12 枚と PP の 4 枚の結果が ARM64 版と一致した。録画のエンコードと復旧の単体テストも通った。
- Microsoft は、24H2 以降の x64 エミュレーションが AVX と AVX2 に対応したとしている（[Windows OS Platform Blog](https://techcommunity.microsoft.com/blog/windowsosplatform/windows-on-arm-runs-more-apps-and-games-with-new-prism-update/4475631)、2026-12-27 検索結果で確認）。
- 限界：上の測定では ARM64 版より約 16〜23% 長くかかる。電池への影響と、常駐から貼り付けまでの操作は未確認。
- 推定：フックやドライバーを使わない普通の Win32 アプリなので、当面の代わりとして使える見込みが高い。

## 9. 経過と Surface に残したもの

- 09:04 の初回は Tailscale と SSH が時間切れで停止した。18:45 に接続できた。
- 無変更ビルドの途中で SSH が 1 回切れた。直後に無線 LAN のイベントが集中しており、瞬断と見ている（推定）。以後は SSH から独立したプロセスで実行した。
- 常駐登録、タスクの登録、利用者の画面での起動はしていない。

| 残したもの | 場所 |
|---|---|
| 作業フォルダー（約 0.7 GB。ソース、ビルド、ログ、合成画像） | `C:\Users\fy7st\kakitashi-arm64-trial` |
| Rust | `C:\Users\fy7st\.cargo`、`.rustup` |
| Build Tools と SDK | 標準の場所。Windows の設定から削除できる |
| 起動確認で作られたログ（122 バイト） | `C:\Users\fy7st\AppData\Local\kakitashi\resident.log` |

全体で約 10 GB を使い、C: の空きは 102.3 GB になった。

## 10. 未決事項

1. `build.rs` の修正を製品に採用するか。
2. 利用者の画面での確認。常駐の開始、ホットキー、撮影、注釈、貼り付け、録画、拡大率、ペンとタッチ。
3. 高速投入の復旧テストの条件を、機種に依存しない形へ直すか。
4. ARM64 版を配布する場合の、第三者表示の対象名と PP の一式の識別子。
