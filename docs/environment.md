# 環境の記録（G-1。PLAN-v2 3.1・0.2・14章「最初の一歩」1）

- 記録者：claude-code セッション b0d03e0f-afb5-47b2-9161-792aabfbf1c8（調査・台帳役）
- 取得日時：2026-12-21T00:33:32+09:00 〜 00:35:00+09:00（JST）
- 取得手段：読み取りだけのコマンド（PowerShell 7 と Windows PowerShell 5.1。管理者権限なし）。各項目に手段を書く。
- **この PC が本人のふだん使う PC かは未確認**です。記録はこのセッションが動いている PC の値です（PLAN-v2 14章の最後の項目）。本人の確認（P0-3 の「本人が確かめる」）は済んでいません。

## 1. OS

| 項目 | 値 | 取得手段 |
|---|---|---|
| エディション | Microsoft Windows 11 Pro（EditionID = Professional） | `Get-CimInstance Win32_OperatingSystem`（Caption）、レジストリ `HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion`（EditionID） |
| 版 | 26H2（DisplayVersion） | 同レジストリ |
| ビルド | 10.0.26300.10251（CurrentBuild 26300、UBR 10251） | `Win32_OperatingSystem.Version`、同レジストリ（CurrentBuild、UBR） |
| アーキテクチャ | 64 ビット（x64） | `Win32_OperatingSystem.OSArchitecture` |
| 備考 | レジストリの `ProductName` は「Windows 10 Pro」と出る（Windows 11 でも残る既知の値と見られるが、根拠は確認していない）。`winver` の画面表示は見ていない（未確認） | — |

## 2. モニタ構成

取得手段：`EnumDisplayMonitors`＋`GetMonitorInfoW`＋`GetDpiForMonitor(MDT_EFFECTIVE_DPI)`（スレッドを Per-Monitor-Aware V2 にして物理 px で取得）、`QueryDisplayConfig`＋`DisplayConfigGetDeviceInfo`（ソース名・ターゲット名・`DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO`）、`root\wmi` の `WmiMonitorID`／`WmiMonitorBasicDisplayParams`。スクリプトは PowerShell の `Add-Type` で Win32 API を呼んだだけ（読み取りのみ）。

| 項目 | DISPLAY1 | DISPLAY2 |
|---|---|---|
| 主モニタ | はい | いいえ |
| 接続 | 内蔵（outputTechnology = 0x80000000 = INTERNAL） | 外部 DisplayPort（outputTechnology = 0xA） |
| 製造者コード／型番（EDID） | AUO（型番の名前は空） | TGD／MP156Y2-M |
| 物理サイズ（EDID、cm） | 29 × 17 | 42 × 24 |
| 解像度（物理 px） | 1920 × 1080 | 1920 × 1080 |
| 倍率（有効 DPI） | **125％（120 DPI）** | **100％（96 DPI）** |
| 配置（仮想画面の座標、物理 px） | (0,0)–(1920,1080) | (1920,0)–(3840,1080)（主の右に横並び、上端そろえ） |
| 作業領域 | (0,0)–(1920,1020) | (1920,0)–(3840,1032) |
| リフレッシュレート | 約 60.01 Hz（14080000/234624） | 60.00 Hz（14850000/247500） |
| 回転 | なし（rotation = 1 = IDENTITY） | なし |
| HDR（advancedColorEnabled） | **オフ** | **オフ** |
| advancedColorSupported | true | true |
| wideColorEnforced | true | true |
| bitsPerColorChannel | 6 | 8 |

- 枚数：2 枚。**倍率混在（125％／100％）の構成が手元で作れる**（G2(a)(b)、9.4 の手動手順の対象）。
- HDR：両方とも有効になっていない。HDR を有効にして試せるか（モニタが HDR 表示に対応しているか）は**未確認**です。`advancedColorSupported = true` は Windows 11 の自動色管理などの「高度な色」全般の対応を示す値で、HDR 対応を意味するとは限らないため、HDR の試験可否は判定していません。G2(a) の「HDR モニタでの見え方」は、現時点では「未検証」の扱いになる見込みです。
- 4K：この構成には無い（未検証の対象）。

## 3. GPU

| 項目 | 値 | 取得手段 |
|---|---|---|
| アダプタ | Intel(R) Graphics（VideoProcessor = Intel(R) Graphics Family） | `Get-CimInstance Win32_VideoController` |
| ドライバ | 32.0.101.9028（日付 2026-09-11） | 同上 |
| AdapterRAM | 4293918720（約 4 GiB。WMI の値で、共有メモリの実量とは限らない） | 同上 |
| 外付け GPU | 列挙されたのは上の 1 つだけ | 同上 |
| CPU（参考） | Intel(R) Core(TM) Ultra 7 165U | `Win32_Processor.Name` |
| 物理メモリ（参考） | 約 31.5 GiB | `Win32_ComputerSystem.TotalPhysicalMemory` |

## 4. IME・言語

| 項目 | 値 | 取得手段 |
|---|---|---|
| 言語一覧 | ja（日本語）だけ | Windows PowerShell 5.1 の `Get-WinUserLanguageList`（PowerShell 7 では空で返ったので 5.1 で取得） |
| 入力方式 | 0411:{03B5835F-F03C-411B-9CE2-AA23E1171E36}{A76C93D9-5523-4E90-AAFA-4DB112F9AC76} | 同上（InputMethodTips） |
| 入力方式の名前 | **Microsoft IME**（日本語） | `HKLM:\SOFTWARE\Microsoft\CTF\TIP\{03B5835F-…}\LanguageProfile\0x00000411\{A76C93D9-…}` の Description |
| 既定の入力方式の上書き | なし | `Get-WinDefaultInputMethodOverride` |
| Google 日本語入力 | 入っていない（`HKLM:\SOFTWARE\Google\Google Japanese Input` が無く、アンインストール一覧にも無い） | `Test-Path`、アンインストール一覧のレジストリ |
| ATOK など他の IME | アンインストール一覧に見当たらない | 同上 |
| Microsoft IME の版（新しい IME／以前のバージョン） | **未確認**（設定画面の確認が要る） | — |

## 5. 隔離ビルドに使える仕組み（参考）

G-1 の時点では G1b の前提3として取った。G1b は 2026-12-21 の本人決定で行わないことが確定し、D8 は閉じた（thread-msg-decisions.txt、PLAN-v2 0.6 D8）ので、この節は参考の記録として残すだけ。

| 項目 | 値 | 取得手段 |
|---|---|---|
| Windows サンドボックス | `C:\Windows\System32\WindowsSandbox.exe` が存在する。機能が有効と**推定**（`Get-WindowsOptionalFeature` は管理者権限が要り、確認できなかった＝未確認） | `Test-Path` |
| ハイパーバイザ | 動作中（HypervisorPresent = True） | `Win32_ComputerSystem.HypervisorPresent` |

## 6. Windows 標準 OCR（参考。G2(d) の前提）

| 項目 | 値 | 取得手段 |
|---|---|---|
| 利用できる認識言語 | ja だけ（en-US は入っていない） | Windows PowerShell 5.1 から `[Windows.Media.Ocr.OcrEngine]::AvailableRecognizerLanguages` |
| OCR 言語の機能（Language.OCR~~~） | 未確認（`Get-WindowsCapability` は管理者権限が要った） | — |

- G2(d) の「`ja-JP` のエンジンで英語を読ませたときの精度（`en-US` との比較）」は、en-US の OCR が無いので、このままでは比較できない見込み（入れるかは G2(d) の開始時に本人が決める。言語機能の追加は OS の設定変更になる）。

## 7. 開発ツール（G0 で使ったもの）

| 項目 | 値 | 取得手段 |
|---|---|---|
| rustc | 1.98.1（48a229ceaefd4985c50990b14116b6d856af0985、2026-09-01）、host x86_64-pc-windows-msvc、LLVM 22.1.8 | `rustc -vV` |
| cargo | 1.98.1（797e8a9bc 2026-08-05） | `cargo --version` |
| rustup | stable-x86_64-pc-windows-msvc のみ。ターゲットは x86_64-pc-windows-msvc のみ | `rustup show` |
| cargo-deny | 0.22.3（2026-12-21 に `cargo install --locked` で導入） | `cargo deny --version` |
| cargo-about | 0.9.3（2026-12-21 に `cargo install --locked --features cli` で導入） | `cargo about --version` |
| git | 2.56.0.windows.3 | `git --version` |
| Python（台帳生成スクリプト） | 3.14 系（`python -X utf8 -I -B` で実行。標準ライブラリだけ） | `which python` |

## 8. 取得できなかった・未確認の項目（まとめ）

- この PC が本人のふだん使う PC か（本人の確認待ち）。
- `winver` の画面表示（コマンドの値だけを記録）。
- HDR を有効にした試験ができるか（両モニタとも HDR はオフ。HDR 表示への対応は未確認）。
- Microsoft IME の版（新しい IME か以前のバージョンか）。
- Windows サンドボックスの機能が有効か（exe の存在だけ確認。管理者権限の確認は未実施）。
- OCR 言語機能のインストール状態（管理者権限が要る。認識言語の一覧では ja のみ）。
- 本人がふだん使う Snipping Tool の起動キー（U0 の観察項目 SB-1・SB-2。この記録の範囲外）。
