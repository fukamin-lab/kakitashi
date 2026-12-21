# UX の原典の照合（U0。PLAN-v2 15.4.1・15.5「原典の照合」）

- 記録者：claude-code セッション 4ba0ddfb-ba28-40d2-8206-1ab65dfd0222（設計役。U0 の調査役を兼ねる。実装役ではない）
- 照合の日時：2026-12-21 21:26〜21:40 JST（取得はこの時間帯）
- 取得の方法：公開ページを Web から読み取った（外部送信ではない。PLAN-v2 11章の補足）。取得はこのセッションが起動した読み取り専用のサブエージェント（Web 取得役）が行い、本文の逐語の引用と URL・取得の成否を返させた。このセッション自身はページの全文を見ていない。引用は各ページの著作権に配慮して短くしている。
- 扱い（区分 I）：原典は**設計の考え方**として使う。図版・アイコン・画像は写さない（PLAN-v2 4章 第2条・第5条4）。
- 照合の対象：PLAN-v2 15.4.1 の表（N1〜N10、RU1〜RU6、LX-*、W-*）と、15.4.2・3.4(a) で使っている数値。

## 0. 結論（食い違いの有無）

| 区分 | 結果 |
|---|---|
| Nielsen の10原則（N1〜N10） | **食い違いなし。** 名称・順序・内容が原典と一致 |
| Laws of UX（LX-*、12件） | **数値・名称の食い違いなし**（Doherty の 400 ms は一致）。言い回しの差が3件（LX-Jakob、LX-Tesler、LX-Miller。下の 2 節）。どれも対応表の判断は変わらない |
| WCAG 2.2（W-*、14件） | **番号・水準（A／AA）・数値の食い違いなし。** 計画の要約に原典の数値が抜けているもの2件（1.4.4 の 200％、2.2.1 の「10倍」）。計画が「記憶」としていた Web 以外への手引き（WCAG2ICT）は実在し、2.2 も対象 |
| Refactoring UI（RU1〜RU6） | **本文では照合できなかった**（書籍は有償で、公開ページは目次まで）。章題で裏付けがあるのは RU1・RU2・RU4・RU5。RU3 は一部だけ。**RU6（ボタンの主・副・控えめの階層）は章題に見当たらない**（食い違いの候補。下の 3 節） |
| Windows のデザインの指針（参考） | 計画の 15.4.2「デザイントークン」の例（4 px 刻み、文字 12・14・16・20）は Microsoft の指針の値と一部ずれる（文字の尺度に 16 が無い、など）。計画の値は「例」なので食い違いではなく、**U1 で決めるときの材料**として記録する（下の 5 節） |

**PLAN-v2 15.4.1 の表を直す必要**：原則の名称・番号・水準の誤りは無かったので、表を書き換える必要は無い。数値の補記（W-1.4.4 に 200％、W-2.2.1 に「既定の 10 倍以上」）と、RU6 の出典の扱い（本文確認まで [未確認] と付ける）は、計画の改訂の担当が判断する（このセッションは PLAN-v2 を書き換えない）。

## 1. Nielsen の10原則

- 出典：Jakob Nielsen, "10 Usability Heuristics for User Interface Design", Nielsen Norman Group. https://www.nngroup.com/articles/ten-usability-heuristics/
- 版：初出 1994-04-24。ページの表示は "Last reviewed Jan. 30, 2024"。本文に「2020 年に説明と例を更新した」「10原則そのものは 1994 年から変わっていない」とある。1990 年に Rolf Molich と作り、1994 年に 249 件の問題の因子分析で整えた、とある。
- 取得：成功（全文）。2026-12-21。

| ID | PLAN-v2 の記述 | 原典の名称（逐語） | 照合 |
|---|---|---|---|
| N1 | システムの状態を見えるようにする | Visibility of System Status | 一致 |
| N2 | 実世界（利用者の言葉と慣習）に合わせる | Match Between the System and the Real World | 一致（説明の冒頭は "The design should speak the users' language."） |
| N3 | 利用者の制御と自由（取り消し、やり直し、出口） | User Control and Freedom | 一致（説明の冒頭は "Users often perform actions by mistake."） |
| N4 | 一貫性と標準 | Consistency and Standards | 一致 |
| N5 | エラーを起こさせない | Error Prevention | 一致 |
| N6 | 覚えさせずに、見て分かるようにする | Recognition Rather than Recall | 一致 |
| N7 | 柔軟性と効率（慣れた人の近道） | Flexibility and Efficiency of Use | 一致（説明は「初心者からは隠れた近道が熟練者を速くする」趣旨） |
| N8 | 美的で最小限のデザイン | Aesthetic and Minimalist Design | 一致 |
| N9 | エラーを認識し、診断し、回復できるようにする | Help Users Recognize, Diagnose, and Recover from Errors | 一致（説明に「平易な言葉で、エラーコードを出さず」とある。15.4.2 のエラー・警告の行と整合） |
| N10 | ヘルプと文書 | Help and Documentation | 一致 |

## 2. Laws of UX

- 出典：Jon Yablonski, Laws of UX. https://lawsofux.com/ （各法則の個別ページ）
- ページの更新日：取得した内容には表示が無かった（未確認）。
- 取得：12 ページすべて成功。2026-12-21。

| ID | PLAN-v2 の記述 | 原典（ページ名と要約の逐語・抜粋） | 照合 |
|---|---|---|---|
| LX-Fitts | 距離が短く大きいほど速く正確 | Fitts's Law：「目標を得る時間は、目標までの距離と大きさの関数」（Paul Fitts, 1954） | 一致 |
| LX-Hick | 選択肢が多いほど決めるのに時間がかかる | Hick's Law：「決める時間は選択肢の数と複雑さとともに増える」（Hick と Hyman, 1952） | 一致（原典は「複雑さ」も含む） |
| LX-Jakob | 他で慣れたものと同じように動くことを期待する | Jakob's Law：「利用者は、ほとんどの時間を**他のサイト**で過ごす」。慣れたサイトと同じ動きを好む | **言い回しの差**：原典は Web サイトについての言葉。計画は「他で慣れたもの（OS や Snipping Tool）」へ広げて読んでいる。読み替えであることを U1 の根拠欄で明示すればよい |
| LX-Doherty | 応答が約 400 ms 以内なら待たされたと感じにくい | Doherty Threshold：「人とコンピュータが互いを待たない速さ（<400ms）でやり取りすると生産性が上がる」。由来は Doherty と Thadani, 1982, IBM Systems Journal（それ以前の基準は 2 秒） | **数値は一致（400 ms）**。原典の主張は「生産性」で、「待たされたと感じにくい」は計画の言い換え。3.4(a) の合格線「長時間待機後の初回は 400 ms 以下」の根拠として使うのは差し支えない（[記憶] の印は外せる） |
| LX-Tesler | 複雑さは無くならないので、作り手の側で引き受ける | Tesler's Law（別名 The Law of Conservation of Complexity）：「どのシステムにも、減らせない一定の複雑さがある」（Larry Tesler, 1980 年代半ば） | **一部未確認**：「減らせない」は一致。「誰が引き受けるか（作り手の側）」の部分は、取得した要約には無かった（本文の詳細は未照合） |
| LX-Miller | 一度に扱える量は少ないので、まとまりに分ける | Miller's Law：「平均的な人が作業記憶に保てるのは 7（±2）項目」（George Miller, 1956） | **一部未確認**：数値（7±2）は計画に書かれていない。「まとまりに分ける（チャンク化）」の記述は、取得した要約には無かった |
| LX-Proximity | 近くのものは関係があると受け取られる | Law of Proximity：「近くにあるものはまとまって見える」 | 一致 |
| LX-CommonRegion | 同じ枠・背景の中は一つのまとまり | Law of Common Region：「はっきりした境界の領域を共有する要素はまとまって見える」 | 一致 |
| LX-Similarity | 似た見た目は同じ種類 | Law of Similarity：「似た要素は、離れていても一つのまとまりとして知覚される」 | 一致 |
| LX-VonRestorff | 周りと違うものは記憶に残り目に付く | Von Restorff Effect（別名 Isolation Effect）：「似たものが並ぶとき、違う1つが最も記憶に残る」（1933） | 一致 |
| LX-PeakEnd | 山場と終わりの印象で評価される | Peak-End Rule：「体験は、山場と終わりでどう感じたかで大きく判断される」（Kahneman ら, 1993） | 一致 |
| LX-Aesthetic | 見た目が良いと使いやすいと感じられる | Aesthetic-Usability Effect：「美しいデザインは、より使いやすいと受け取られることが多い」 | 一致 |

## 3. Refactoring UI

- 出典：Adam Wathan, Steve Schoger, *Refactoring UI*（PDF の書籍。公開ページの記述は「50 章、200 ページ以上」「218 ページの PDF」）。https://www.refactoringui.com/ （https://www.refactoringui.com/book も同じ内容）
- 著者の表記：公開ページは Adam Wathan の一人称で書かれ、Steve Schoger と組んでいると書いている。共著の表記そのものは公開ページで確認していない。
- 取得：トップページは成功（目次まで）。著者の公開記事 "7 Practical Tips for Cheating at Design"（medium.com）は **HTTP 403 で取得できなかった**。書籍の本文は有償のため読んでいない（海賊版は使わない）。
- **照合の限界**：章題は「その話題を扱う」ことしか示さない。中身（何を推奨しているか）は本文を読むまで未確認。

| ID | PLAN-v2 の記述 | 公開の目次で見つかった章題（逐語） | 照合 |
|---|---|---|---|
| RU1 | 階層は大きさだけでなく、太さと色の濃淡で作る。重要でないものを弱めて重要なものを立たせる | "Size isn't everything"、"De-emphasize to emphasize"、"Balance weight and contrast"（部「Hierarchy is Everything」） | 章題で裏付けあり。本文は未確認 |
| RU2 | 余白は多めから始めて詰める。決まった刻みから選ぶ | "Start with too much white space"、"Establish a spacing and sizing system"（部「Layout and Spacing」） | 章題で裏付けあり。本文は未確認 |
| RU3 | 文字の大きさは尺度から選び、太さの種類を絞り、行の高さを文字の大きさに合わせる | "Establish a type scale"、"Line-height is proportional"（部「Designing Text」）。「太さを絞る」に当たる章題は無い（近いのは第1部の "Limit your choices"） | **一部だけ裏付け**。「太さの種類を絞る」は未確認 |
| RU4 | 灰色の段階と主色の濃淡を先に決める。色だけで意味を伝えない | "Define your shades up front"、"Greys don't have to be grey"、"You need more colors than you think"、"Don't rely on color alone"（部「Working with Color」） | 章題で裏付けあり。本文は未確認 |
| RU5 | 影と重なりで奥行きを示す | "Use shadows to convey elevation"、"Shadows can have two parts"、"Overlap elements to create layers"（部「Creating Depth」） | 章題で裏付けあり。本文は未確認 |
| RU6 | ボタンなどの操作にも重みの階層を付ける（主・副・控えめ） | **該当する章題が見つからない。** トップページには部品集の分類として "Button styles" があるだけ | **食い違いの候補（裏付けなし）**。第2部の "Semantics are secondary" がこの話題を扱う可能性はあるが、それは計画者・本セッションの記憶で、公開ページでは確かめていない。本文を確かめるまで、RU6 を根拠に使う行（15.4.2 には現在 RU6 を引く行は無い）は [未確認] として扱う |

- 参考：目次の部は「Starting from Scratch」「Hierarchy is Everything」「Layout and Spacing」「Designing Text」「Working with Color」「Creating Depth」「Working with Images」「Finishing Touches」「Leveling Up」の9つ。

## 4. WCAG 2.2 と、Web 以外への手引き（WCAG2ICT）

### 4.1 WCAG 2.2

- 出典：W3C, *Web Content Accessibility Guidelines (WCAG) 2.2*. https://www.w3.org/TR/WCAG22/ 。取得した版は **W3C Recommendation 12 December 2024**（https://www.w3.org/TR/2024/REC-WCAG22-20241212/。初版は 2023-10-05、2024-12-12 に正誤を反映して再公開）。
- 取得：成功（対象の達成基準はすべて逐語で読んだ）。2026-12-21。

| ID | 原典の題（逐語） | 水準 | 原典の要件（抜粋） | PLAN-v2 との照合 |
|---|---|---|---|---|
| W-1.4.1 | Use of Color | A | 色を、情報・操作・応答の促し・要素の区別の**唯一の**視覚的手段にしない | 一致 |
| W-1.4.3 | Contrast (Minimum) | AA | 文字は 4.5:1 以上。大きい文字は 3:1 以上。「大きい文字」は 18 pt 以上、または太字で 14 pt 以上（CJK はそれに相当する大きさ） | 一致。U1 では「大きい文字」の定義（18 pt／太字 14 pt）を論理 px に直して使う（下の 4.2 の換算） |
| W-1.4.4 | Resize Text | AA | 支援技術なしで **200％まで**拡大しても内容と機能を失わない | 番号・水準は一致。**計画の要約に 200％の数値が無い**（補記の候補）。「Windows の文字サイズの設定に追従する」は計画の読み替え |
| W-1.4.11 | Non-text Contrast | AA | 隣の色に対して 3:1 以上 | 一致 |
| W-1.4.13 | Content on Hover or Focus | AA | 閉じられる（Dismissible）、上に乗せられる（Hoverable）、勝手に消えない（Persistent）の3条件 | 一致 |
| W-2.1.1 | Keyboard | A | すべての機能をキーボードで操作できる | 一致 |
| W-2.1.2 | No Keyboard Trap | A | キーボードだけでフォーカスを外へ移せる | 一致 |
| W-2.2.1 | Timing Adjustable | A | 時間制限を解除・調整・延長できる（調整は**既定の 10 倍以上**の幅など） | 一致。**数値（10 倍）が計画の要約に無い**（補記の候補）。撮影後の小窓の「消えるまでの時間を延ばせる」の目安になる |
| W-2.4.3 | Focus Order | A | 意味と操作性を保つ順でフォーカスが移る | 一致 |
| W-2.4.7 | Focus Visible | AA | キーボードのフォーカスの表示が見えるモードがある | 一致 |
| W-2.5.8 | Target Size (Minimum) | AA（2.2 で新設） | ポインタの対象は **24×24 CSS px** 以上。例外：間隔、同等の手段、文中、ユーザーエージェントの部品、必須 | 一致 |
| W-3.3.1 | Error Identification | A | 自動で検出した入力エラーを特定し、文字で説明する | 一致 |
| W-3.3.3 | Error Suggestion | AA | 直し方が分かるなら示す（安全や目的を損なう場合を除く） | 一致 |
| W-4.1.2 | Name, Role, Value | A | 名前と役割をプログラムから取得できる | 一致 |

### 4.2 WCAG2ICT（計画の [記憶]「WCAG を Web 以外へ当てる手引きがあったはず」の確認）

- 出典：W3C, *Guidance on Applying WCAG 2 to Non-Web Information and Communications Technologies (WCAG2ICT)*. https://www.w3.org/TR/wcag2ict-22/ 。取得した版は **W3C Group Note 11 December 2025**（https://www.w3.org/TR/2025/NOTE-wcag2ict-22-20251211/）。
- 取得：成功。2026-12-21。2.5.8 の「当て方」の節は、取得役の要約でしか読めていない（逐語は未確認）。
- 性格：**規範ではない手引き**（Note。「要件を定めない、情報としての手引き」と本文にある）。WCAG 2.0・2.1・2.2 を対象にしている。→ **計画の記憶は正しかった。**
- Kakitashi に関係する記述
  - **CSS px の読み替え**：「Web 以外のソフトは CSS px を使わないので、CSS の基準 px に近い、プラットフォームの密度に依存しない単位を使う」。例として **Windows は effective pixels（epx）** を挙げている（逐語の Note 1）。→ 計画 15.4.1 の「24×24 CSS px を論理 px と読み替える」は、この手引きと一致する。
  - **大きい文字の換算**：「Web 以外の評価では 1 pt を 1.333 CSS px とする」。→ 1.4.3 の「大きい文字」は 18 pt ≒ 24 epx、太字 14 pt ≒ 18.67 epx（計算はこのセッションによる）。
  - **2.5.8**：「ユーザーエージェント」を「ユーザーエージェントまたはプラットフォームのソフト」に、「同じページ」を「同じ文書またはソフト」に読み替えて、そのまま当てる（要約による）。
  - **4.1.2**：標準の部品は多くの場合そのまま満たす。ソフトの UI はプラットフォームのアクセシビリティの仕組みを使うのが通常の最善（逐語の Note 2・3）。→ 計画 15.4.2 の「自前描画の部品は UI Automation の情報を出さないと読み上げられない」と整合する。

## 5. Windows のデザインの指針（参考。PLAN-v2 15.5「Windows 11 らしい見た目の決まりも確かめる」）

- 出典：Microsoft Learn, Windows app design（Fluent Design）。区分 I。取得：7 ページすべて成功。2026-12-21。各ページの updated_at はページ内の値。
- **Segoe Fluent Icons などのアイコンは使わない**（PLAN-v2 4章 第5条4）。下の 5.6 はその方針を確かめるための記録で、使うためのものではない。

| # | 項目 | 指針の値（抜粋） | 出典（updated_at） | 計画との関係 |
|---|---|---|---|---|
| 5.1 | 角丸 | 最上位の器（アプリの窓、フライアウト、ダイアログ）は **8 px**。ページ内の部品（ボタンなど）は **4 px**。一時的に重なる UI は 8 px、ただしツールチップは 4 px。最大化・スナップ時の窓の角は丸めない | https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/geometry （2026-02-19） | 15.4.2 デザイントークン「角丸の段階」の材料（U1） |
| 5.2 | 余白 | ボタンどうし・ボタンとフライアウト・部品と見出しの間は **8 epx**、部品とラベル・内容の領域の間は **12 epx**、面と端の文字の間は **16 epx**。**「4 px の格子」という記述は取得したページには無かった** | https://learn.microsoft.com/en-us/windows/apps/design/basics/content-basics （2026-10-14） | 計画の「4 px 刻みの余白」は指針の値（8・12・16・48）と矛盾しないが、指針が「4 px 刻み」を定めているとは確認できなかった |
| 5.3 | 文字の尺度 | 既定のフォントは Segoe UI Variable。Caption 12/16、Body 14/20、Body Strong 14/20（Semibold）、Body Large 18/24、Subtitle 20/28、Title 28/36、Title Large 40/52、Display 68/92（大きさ/行の高さ、epx）。最小は「Semibold 14 px、Regular 12 px」。Bold と Italic は尺度に無く、強調は Semibold | https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/typography （2026-07-14） | **計画の例「12・14・16・20」とずれる**（指針には 16 が無く 18 がある）。また計画 U1 のモックの文字は「Yu Gothic UI、Segoe UI」で、指針の既定（Segoe UI Variable）と違う。どちらも U1 で決める材料 |
| 5.4 | 色 | 明・暗の2つのテーマ。アクセントの色は自動で作られ、控えめに使う。アプリのテーマの既定は利用者の Windows の設定 | https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/color （2026-10-14） | 15.4.2 の「灰色の段階と主色1つ」と整合 |
| 5.5 | コントラスト テーマ | 色をハードコードしない。システムの色を使う。4つの組み込みテーマ（Aquatic、Desert、Dusk、Night sky）で試す。一時的な面（フライアウト、ダイアログ）は 2 px の枠を推奨。灰色の文字のシステム色は無効の内容にだけ使う | https://learn.microsoft.com/en-us/windows/apps/design/accessibility/high-contrast-themes （2026-08-29） | 15.4.2「コントラスト テーマ・文字サイズ」の行（D19 の材料） |
| 5.6 | 奥行き | 高さの値：Window 128、Dialog 128、Flyout 32、Tooltip 16、Card 8、Control 2、Layer 1。Windows 11 は基層と内容の層の2層 | https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/layering （2026-02-19） | 15.4.2 デザイントークン「影の段階」の材料（U1） |
| 5.7 | アイコンのフォント | Segoe Fluent Icons：「設計と開発のためにダウンロードしてよいが、別のプラットフォームへ同梱してはならない」。推奨の大きさ 16・20・24・32・40・48・64 | https://learn.microsoft.com/en-us/windows/apps/design/iconography/segoe-fluent-icons-font （2026-10-14。ページの後半約 31k 文字は未読） | 第5条4（OS のアイコンフォントを使わない）の判断を変える材料は無い。アイコンの大きさ 16・20・24 は 15.6 U1 の「16・20・24 論理 px」と同じ |

## 6. 照合できなかったもの・残る不足

- Refactoring UI の本文（RU1〜RU6 の中身。とくに RU3 の「太さを絞る」と RU6）。書籍を読むには購入が要る。本人が持っているか、購入するかは本人の判断（費用が要るので、このセッションは決めない）。
- Laws of UX の LX-Tesler（誰が複雑さを引き受けるか）と LX-Miller（チャンク化）の本文の詳細。
- WCAG2ICT の 2.5.8 の節の逐語。
- Laws of UX の各ページ、Microsoft の Snipping Tool のページの更新日（表示が無かった）。
