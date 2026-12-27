# コード・文章向け OCR パックの作成と更新

標準 OCR だけなら従来どおり本体だけで動く。開発環境は Windows x64、Rust 1.98.1、Python 3.11 以上。リポジトリのルートから実行する。

```powershell
./scripts/fetch-ocr-pp.ps1
cargo xtask ocr-pack
cargo build --locked --offline --release --target-dir target -p kakitashi
```

- 取得は開発時だけ。固定 URL と SHA-256 は [pack.txt](../crates/ocr-pp/pack.txt)。モデル・辞書の4ファイルは無変換で target/pp-models に置き、Git には入れない。壊れた取得済みファイルがある場合は別の空の保存先へ取り直して照合し、旧ファイルは退避する。
- パックの処理は Python の標準ライブラリを使用。補助 exe だけを target/pp-build で静的リンクし、モデル・設定・補助 exe・通知文を一時フォルダーで照合後、target/release/ocr-pp/版ID に配置する。親の出力先が別の場合も **kakitashi.exe の隣に ocr-pp フォルダー**をそろえる。版ID は pack.txt の SHA-256 の先頭12桁。モデルは本体・常駐プロセスからダウンロードしない。
- 配置は一式を先、本体を後にする。版ごとのフォルダーなので旧版の使用中も別の版を配置できる。同じ中身ならそのまま。破損版は .damaged- 付きで退避し、使用中で退避できないときは処理を止める。旧版・中断した一時フォルダーは自動で消さない。戻すときは旧版の一式を残した上で本体を戻す。
- 読み直すたびに本体が files.txt と補助 exe を照合し、子が版とモデル・設定のハッシュを確認する。破損検出用であり、同じ場所に書き込める第三者への改ざん対策ではない。補助 exe が欠けても常駐・通常撮影・標準 OCR は動く。再配置後は新しくパネルを開いて試す。
- 本体から rten への依存は禁止。ライセンス例外なし。モデルは Apache-2.0、rten は 0.28.0 固定。19クレートの版・SHA-256、Rust、モデルを変える場合は依存の再審査と本人判断を経て pack.txt と台帳・追補を更新する。build.rs はソース変更と依存の不一致を検出する。ソース変更後は次の順で版と通知を更新する。

```powershell
python -I -B scripts/pp_pack.py refresh
cargo xtask notices --set workspace
cargo xtask check --set workspace
cargo deny check
python -B scripts/test_pp_pack.py
```

更新時は [104枚の関門](spikes/ocr-pp-gate.md) と [性能・異常系試験](spikes/ocr-pp-helper.md) を繰り返す。Rust 更新時にも同一テンソルでの比較を行う。不合格なら旧版を維持し、閾値を変えて採用しない。配布形態は未決定。
