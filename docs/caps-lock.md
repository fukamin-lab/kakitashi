# Caps Lock 位置の起動キー検証（2026-12-23 JST）

既定は **CapsLock 単押し**。Win+Alt+S も選択でき、保存済みの設定を維持する。設定例は [最小版の操作](minimal.md#起動キーと注釈の設定) を参照。今回の対応はスキャンコード 0x3A が英数に対応する日本語配列に限定した。

## 状態別の起動キーの動作

| 状態 | 登録した起動キーの動作 |
|---|---|
| 待機中 | 撮影開始 |
| 前面化待ち（ShowPending） | 取消（ShowCancelledByHotkey） |
| 初回選択・再選択で範囲が未確定 | 無視（ドラッグ中も同じ） |
| 前面で範囲確定後の編集 | 右下の「コピー」と同じ処理。成功で終了、失敗で下書き保持 |
| 文字入力中、描画・範囲調整のドラッグ中、コピー再試行中 | 無視 |
| 背景・コピー失敗後の下書き保持中 | 再開のみ。復帰後にもう一度押してコピー |

英数（0xF0）の連続通知抑止は上表の判定より先に働く。コピーする場合も待機を取り消す場合もキーを離し、最後の通知から検証機で約 600 ms 空けて押し直す。短い間隔の再押下も抑止の起点を更新する。Win+Alt+S など英数以外の起動キーにはこの時間判定はない。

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

## CapsMania の調査と採否（2026-12-23 JST）

### 対象とライセンス

Windows の Caps Lock を再割り当てする「CapsMania」の配布元は、今回の検索範囲では特定できなかった。**ライセンス名・版・SPDX 式は不明**。OSS であることも未確認。検索結果だけで非公開・不存在・ライセンスなしとは判断できない。

- GitHub 公開 API で [名前・説明等（fork 含む）](https://api.github.com/search/repositories?q=capsmania+fork%3Atrue)、[README](https://api.github.com/search/repositories?q=CapsMania+in%3Areadme)、[Issue・PR](https://api.github.com/search/issues?q=%22CapsMania%22)、[コミット](https://api.github.com/search/commits?q=%22CapsMania%22) は各 0 件。[GitLab 公開プロジェクト](https://gitlab.com/api/v4/projects?search=capsmania) も 0 件。表記違いの CapsLockMania、Caps Mania や国内のソフト配布情報からも一致する製品を確認できなかった。
- 同名の [Capsmania](https://www.taptap.cn/app/740671) はボトルとキャップのゲーム。さらに機能・名称から逆引きし、[kanade-k-1228/CapsLock](https://github.com/kanade-k-1228/CapsLock#readme)、[miozus/CapslockMagic](https://github.com/miozus/CapslockMagic#readme)、[aixiuh/CapslockMagic](https://github.com/aixiuh/CapslockMagic#readme)、[reclaimed/CapsUnlocked](https://github.com/reclaimed/CapsUnlocked#readme) の公開メタデータと README を照合した。4 件とも CapsMania という別名の記載は見つからず、いずれのライセンスや処理方式も CapsMania に帰属させていない。
- 対象を特定するには、作者名、配布ページ、リポジトリ URL など照合できる手掛かりが必要。フックの有無や登録方法、トグル抑止、押下・解放・同時押し、時間判定はすべて当該製品については不明。第三者のソースは取得・移植していない。

### 独自に実装する場合の比較案

以下は Microsoft の公開 API に基づく設計案。CapsMania の動作を裏付ける資料は得られていない。

1. 専用のメッセージループで [SetWindowsHookExW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowshookexw) に WH_KEYBOARD_LL を指定する。撮影は常駐窓に通知して処理し、フック内では待たない。設定解除・終了時には [UnhookWindowsHookEx](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-unhookwindowshookex) で解除する。
2. [キー情報](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-kbdllhookstruct) のスキャンコードと解放フラグ、修飾キーの押下状態で対象を判定する。Shift・Ctrl などを先に押す現行候補は、Caps の初回押下で一致を確定できる。対象外は後続へ渡し、一致した押下・反復・対応する解放だけを [コールバックの非ゼロ返却](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc) で止め、通常のトグルを抑える。修飾キーが先に離れても同じ押下を追跡する。日本語配列で物理解放を識別できるか、IME や Caps が実際に変化しないかは別途実測が必要。
3. **Caps を先に押して別キーを待つ**操作まで必要なら、押下時に撮影せず、別キーで組み合わせを確定し、単独のまま離したときだけ単押しと判定する。反復を新規押下に数えず、判定に固定時間を要しない半面、単押しの起動が解放まで遅れる。今回の 6 候補はこの操作を必要としない。

### 再利用と保守

併用時には、別の常駐ツールが Caps の入力を先に消費・変換すると、登録に成功しても Kakitashi には元のキーが届かない可能性がある。例えば [CapsUnlocked の FAQ](https://github.com/reclaimed/CapsUnlocked#readme) は Caps の入力を取り除いて別の操作に割り当てる動作を説明している。上表は他のリマップツールとの併用試験を含まない。単押しだけを変更する設定か、Shift・Ctrl 付きも対象かによって影響範囲が変わる。

ライセンス不明のため Apache-2.0 との両立を確認できない。さらに現行のクリーンルーム方針では、許容ライセンスでも第三者コードの直接移植は行わず、GPL 系は公開された挙動だけを参考にする。ライブラリなら依存・来歴・更新の監査、別プログラムの同梱なら加えて配布・常駐・終了と競合の管理、コードの複製なら修正の追随を自分たちで負う。独自フックにも全キーの処理負荷とタイムアウト時の障害対応が残る。

**採否**　既存の 6 候補は上表の実測を根拠に維持する。追加依存・同梱・フックは採用しない。単押しの速い押し直しが必須になったときは、まず実機の物理解放を識別できるかを検証する。既定は CapsLock 単押しとする。

## 実装と制約

- 新規設定と起動時の欠落・不正値には `CapsLock` を使う。再読み込みで値が不正なら現在の登録を維持する。登録がないときに英数非対応の配列や CapsLock 単押しの競合で既定が使えない場合は `Win+Alt+S` を試す。設定の不備や代替登録は通知し、設定ファイルの値は自動修正しない。

- [日本語 106 キーの実装例](https://github.com/microsoft/Windows-driver-samples/blob/main/input/layout/fe_kbds/jpn/106/kbd106.c#L467-L493) と実測に合わせた。0x3A の MapVirtualKeyW 結果は VK_DBE_ALPHANUMERIC (F0)。Shift だけを付けたときは VK_CAPITAL (14) で届いた。単押しを 14 で登録しても IME オフの試験では 0/3。
- [RegisterHotKey](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey) の MOD_NOREPEAT 付きでは単押しが IME オフで 1/3、オンで 3/3。オフでは解放が見えず、押し直しても通知されなかった。単押しだけこのフラグを外し、両方で 3/3 を確認した。
- 解放なしに押下を 4 個入れると単押しは 4 通、IME オンでは修飾付き F0 でも 4 通届いた。Shift+CapsLock は 1 通。F0 に限り、前面化待ちの判定前にメッセージ時刻で連続通知をまとめる。最初は即時に処理し、最後の通知から [Windows のリピート開始待ち](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-systemparametersinfow) に 100 ms を加えた時間（最短 450 ms、この機種は 600 ms）を空ける。短い間隔の別打鍵もまとめられる。物理的な解放の厳密な検出はできない。
- 常駐窓の登録 ID は従来と同じ。前面化待ちの取消と下書き保持中の復帰では、キーを離してから押し直す。既定の CapsLock では最後の通知から検証機で約 600 ms 空ける。待機中は Esc を登録しない。下書き保持時だけ一時登録する Esc、トレイ、常駐の起動・交代は変更なし。
- [WH_KEYBOARD_LL](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc) は採用しない。正常時は対象の押下・反復・解放を捕捉して処理を止め、切替を抑える設計が可能。ただし全キーの同期コールバック、メッセージ処理、取り付け・解除、押下状態の管理が必要。待機時の負荷は小さくても入力のたびに処理が増え、タイムアウトで無通知に解除される場合や別デスクトップまで含めた完全な抑止は保証できない。単押しは既存 API で選べるため、この負担を増やさない。
