# 依存の配布物に含まれる資産ファイルと埋め込みの走査（PLAN-v2 5.5-2）

生成：2026-12-21T01:04:03+09:00。対象：x86_64-pc-windows-msvc のビルドに入るクレート（cargo tree の集合、280 件）の配布物（~/.cargo/registry/src）。

## 1. `include_bytes!` でフォント・画像を埋め込んでいる箇所（tests／benches／examples を除く src）

| クレート | 版 | ファイル | 引数 |
|---|---|---|---|
| ab_glyph | 0.2.33 | src/font.rs | `"../../dev/fonts/OpenSans-Italic.ttf"` |
| ab_glyph | 0.2.33 | src/font.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/font.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/font.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/font.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/font_arc.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/font_arc.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/font_arc.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/font_arc.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/glyph.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/glyph.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/glyph.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/lib.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/scale.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/scale.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/ttfp.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/ttfp.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/ttfp.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/ttfp.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/ttfp.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/ttfp.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/ttfp.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/ttfp.rs | `"../../dev/fonts/Exo2-Light.otf"` |
| ab_glyph | 0.2.33 | src/variable.rs | `"../../dev/fonts/Cantarell-VF.otf"` |
| ab_glyph | 0.2.33 | src/variable.rs | `"../../dev/fonts/Cantarell-VF.otf"` |
| image | 0.25.10 | src/metadata.rs | `"../tests/images/jpg/portrait_2.jpg"` |
| image | 0.25.8 | src/metadata.rs | `"../tests/images/jpg/portrait_2.jpg"` |
| imageproc | 0.27.0 | src/drawing/text.rs | `"../../tests/data/fonts/DejaVuSans.ttf"` |
| owned_ttf_parser | 0.25.3 | src/lib.rs | `"../fonts/font.ttf"` |
| owned_ttf_parser | 0.25.3 | src/owned.rs | `"../fonts/font.ttf"` |
| owned_ttf_parser | 0.25.3 | src/owned.rs | `"../fonts/font.ttf"` |
| owned_ttf_parser | 0.25.3 | src/owned.rs | `"../fonts/font.ttf"` |
| owned_ttf_parser | 0.25.3 | src/preparse.rs | `"../fonts/font.ttf"` |
| rqrr | 0.11.0 | src/detect.rs | `"test_data/cap.png"` |
| rqrr | 0.11.0 | src/detect.rs | `"test_data/cap_connect.png"` |
| rqrr | 0.11.0 | src/detect.rs | `"test_data/cap_disconnect.png"` |
| rqrr | 0.11.0 | src/detect.rs | `"test_data/cap_size.png"` |

### 1-b. 上の各箇所の区分（2026-12-21T01:05 に行ごとに確認）

| クレート | 版 | 区分 | 件数 |
|---|---|---|---|
| ab_glyph | 0.2.33 | doc コメント（`///`・`//!`。参照先 `../../dev/fonts/` は配布物に無い） | 25 |
| owned_ttf_parser | 0.25.3 | doc コメント | 5 |
| imageproc | 0.27.0 | `#[cfg(test)]` の中 | 1 |
| rqrr | 0.11.0 | `#[cfg(test)]` の中 | 4 |
| image | 0.25.10 | `#[cfg(all(test, feature = "jpeg"))] mod tests` の中（参照先 `tests/` は配布物に無い） | 1 |
| image | 0.25.8 | 同上 | 1 |

判断：どれも release ビルドの exe には入らない。依存からフォント・画像が exe に持ち込まれる箇所は、この候補集合では見つからなかった。手続きマクロやビルドスクリプトが生成時に読み込む資産は、この走査の範囲外（未確認）。exe の中のフォント署名の走査（5.5-3）は exe がまだ無いので未実施。

## 2. 対象の拡張子（.ttf .otf .ttc .woff .woff2 .ico .cur .svg .png .jpg .bmp .gif）のファイルを含む配布物

配布物に含まれていても、`include_bytes!` 等で埋め込まれない限り exe には入らない。下表は 1 の結果と合わせた判断。

| クレート | 版 | 件数 | 例 | 判断 |
|---|---|---|---|---|
| cosmic-text | 0.19.0 | 34 | fonts/FiraMono-Medium.ttf, fonts/Inter-Regular.ttf, fonts/InterVariable-Italic.ttf … | 埋め込みなし（src から include_bytes! で参照していない）。exe に入らない |
| fontdb | 0.23.0 | 1 | tests/fonts/Tuffy.ttf | 埋め込みなし（src から include_bytes! で参照していない）。exe に入らない |
| keyboard-types | 0.8.3 | 4 | docs/keyboard_left_shift_key.svg, docs/keyboard_numpad_1_key.svg, docs/keyboard_right_shift_key.svg … | 埋め込みなし（src から include_bytes! で参照していない）。exe に入らない |
| rqrr | 0.11.0 | 4 | src/test_data/cap.png, src/test_data/cap_connect.png, src/test_data/cap_disconnect.png … | src に include_bytes! の記述はあるが、すべて doc コメントか #[cfg(test)] の中（1-b）。exe に入らない |
| tiny-skia | 0.12.0 | 121 | tests/images/gamma.png, tests/images/canvas/draw-pixmap-opacity.png, tests/images/canvas/draw-pixmap-ts.png … | 埋め込みなし（src から include_bytes! で参照していない）。exe に入らない |
| ttf-parser | 0.25.1 | 4 | examples/wasm/TTC.ttc, tests/fonts/colr_1.ttf, tests/fonts/colr_1_variable.ttf … | 埋め込みなし（src から include_bytes! で参照していない）。exe に入らない |

## 3. G1a の部品候補を足した後のやり直し（2026-12-21T08:56）

- 対象：足した後の対象ターゲットの集合（cargo tree の集合、285 件。試作 117、本体候補 281）の配布物。
- 走査の範囲を広げた：1 の走査は `src/` だけを見ていたが、`src/` の外に `lib.rs` を置くクレート（winresource 0.1.34）があったので、配布物全体の `.rs`（tests／benches／examples を除く）を見た。
- 結果：`include_bytes!` でフォント・画像の拡張子を参照する箇所は 37 件で、1 の表と同じ 6 クレート・同じ版（ab_glyph 0.2.33、image 0.25.10／0.25.8、imageproc 0.27.0、owned_ttf_parser 0.25.3、rqrr 0.11.0）。足したクレート（xcap 0.10.2・0.9.11、png 0.18.1、windows-sys 0.61.2、windows-registry 0.6.1、rfd 0.15.4、winresource 0.1.34 とその依存）からの増加は無し。判断は 1 のまま（exe に入らない）。
- 2 の表に足すもの：winresource 0.1.34 は配布物の直下に `test.ico` と `winresource_embed_properties.png` を持つ（2 件）。`lib.rs` では doc コメントの例（`res.set_icon("test.ico")`）に名前が出るだけで、埋め込みは無い。winresource はビルド時の依存で、exe には入らない（exe に入るのは本体が渡すアイコンだけ。provenance/manual/build-tools.toml）。
- 2 の表のほかのクレート・件数は、足した後の台帳の生成（`candidates/summary.json` の dependency_asset_files、170 件）と一致した。
