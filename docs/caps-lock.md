# Caps Lock 位置の起動キー検証（2026-12-23 JST）

既定は Win+Alt+S のまま。設定例は [最小版の操作](minimal.md#起動キーと注釈の設定) を参照。今回の対応はスキャンコード 0x3A が英数に対応する日本語配列に限定した。

## この PC で確認したこと

Microsoft 日本語 IME、HKL 04110411、キーボード種別 7 / 副種別 2。
前面の専用 EDIT と、別プロセスの非表示窓に分けて検証した。後者が本体と同じ条件で RegisterHotKey を行い、WM_HOTKEY を数えた。前者への [SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) には仮想キー指定を使わず、修飾キーを含めたスキャンコードの押下・解放を使った。
各回、前後で [GetKeyState](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getkeystate) の VK_CAPITAL 下位ビットと IME の開閉・変換モードを比較した。最後に初期状態（Caps オフ、IME オフ、変換モード 0x19）への復帰を確認。試験プログラムは製品に含めない。

全候補で登録成功。毎回修飾キーも離し、約 750 ms 以上空けて各条件 3 回ずつ測定した。前面欄は 0x3A に対する通常・システム・IME のキーメッセージのみ。修飾キー自身や Raw Input は含めない。

| 設定 | 登録 VK | 受信 IME 切 / 入 | Caps 反転 | 前面 EDIT 切 / 入 | 使い分け |
|---|---|---|---|---|---|
| CapsLock | F0 | 3/3 ・ 3/3 | なし | なし / 解放のみ | 1 キーで済むが英数切替を占有。素早い押し直しに制約 |
| Shift+CapsLock | 14 | 3/3 ・ 3/3 | なし | 解放のみ / 解放のみ | 英数単押しを残し、連打抑止も安定。通常の Caps 切替を占有 |
| Ctrl+CapsLock | F0 | 3/3 ・ 3/3 | なし | なし / 解放のみ | 上記 2 操作を残せる。Ctrl も離して押し直す |
| Alt+CapsLock | F0 | 3/3 ・ 3/3 | なし | なし / システムキー解放のみ | 2 キー。Alt 自体でメニューが反応するアプリに注意 |
| Win+CapsLock | F0 | 3/3 ・ 3/3 | なし | なし / 解放のみ | この PC では登録可。Windows 予約のため将来の競合に注意 |
| Ctrl+Shift+CapsLock | F0 | 3/3 ・ 3/3 | なし | なし / 解放のみ | 誤操作を減らしやすいが 3 キー必要 |

登録時は全候補で IME 開閉・変換モードに変化なし。未登録の対照では単押しで IME の開閉が反転し、Shift 付きで Caps が反転した。Ctrl、Alt、Ctrl+Shift では対照でも両状態が変わらなかった。Alt の初期試験では試験が途中で止まった。メニュー待ちの可能性があり、表の試験では Alt 自体の解放を既定の窓処理に渡していない。実アプリでのメニュー干渉は未確定。

これは実機上の合成入力による登録・配送試験。物理打鍵、実際の長押し、変換途中、他配列、各アプリ、Caps 設定での本体の一連の操作は未検証。配列ごとに [日本語 IME のキー操作](https://support.microsoft.com/ja-jp/windows/hardware/input-devices/microsoft-japanese-ime) は異なる。

## 実装と制約

- [日本語 106 キーの実装例](https://github.com/microsoft/Windows-driver-samples/blob/main/input/layout/fe_kbds/jpn/106/kbd106.c#L467-L493) と実測に合わせた。0x3A の MapVirtualKeyW 結果は VK_DBE_ALPHANUMERIC (F0)。Shift だけを付けたときは VK_CAPITAL (14) で届いた。単押しを 14 で登録しても IME オフの試験では 0/3。
- [RegisterHotKey](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey) の MOD_NOREPEAT 付きでは単押しが IME オフで 1/3、オンで 3/3。オフでは解放が見えず、押し直しても通知されなかった。単押しだけこのフラグを外し、両方で 3/3 を確認した。
- 解放なしに押下を 4 個入れると単押しは 4 通、IME オンでは修飾付き F0 でも 4 通届いた。Shift+CapsLock は 1 通。F0 に限り、前面化待ちの判定前にメッセージ時刻で連続通知をまとめる。最初は即時に処理し、最後の通知から [Windows のリピート開始待ち](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-systemparametersinfow) に 100 ms を加えた時間（最短 450 ms、この機種は 600 ms）を空ける。短い間隔の別打鍵もまとめられる。物理的な解放の厳密な検出はできない。
- 常駐窓の登録 ID は従来と同じ。待機中の押し直しは取消、下書き保持中は復帰。待機中は Esc を登録しない。下書き保持時だけ一時登録する Esc、トレイ、常駐の起動・交代は変更なし。
- [WH_KEYBOARD_LL](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc) は採用しない。正常時は対象の押下・反復・解放を捕捉して処理を止め、切替を抑える設計が可能。ただし全キーの同期コールバック、メッセージ処理、取り付け・解除、押下状態の管理が必要。待機時の負荷は小さくても入力のたびに処理が増え、タイムアウトで無通知に解除される場合や別デスクトップまで含めた完全な抑止は保証できない。単押しは既存 API で選べるため、この負担を増やさない。
