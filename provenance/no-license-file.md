# LICENSE 実物なしクレートの一覧（PLAN-v2 3.2.2-2）

生成：2026-12-21T08:46:56+09:00（`provenance/tools/build_ledger.py`。配布物の最上位と Cargo.toml の `license-file` を走査）

「LICENSE 実物なし」は、crates.io の配布物に LICENSE／COPYING 等の本文ファイルが1つも無いこと。`cargo about` 0.9.3 はこの場合 SPDX の汎用本文で代用し、著作権行が入らない（G0 で確認：about.json の該当ライセンスの `source_path` が空）。対象ターゲットに入るものは、リポジトリの該当 commit から本文を取って追補にした。

件数：31 件（うち x86_64-pc-windows-msvc のビルドに入るもの 7 件）

| クレート | 版 | ターゲットに入るか | Cargo.toml の license | 配布物の vcs SHA | 扱い |
|---|---|---|---|---|---|
| block2 | 0.6.2 | no | MIT | b4167b582b2f75f9a1be75495c41b765344fd03c | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| clipboard-win | 5.5.0 | yes | BSL-1.0 | a71229f8eab05000491982a0e6b4b3e66b3e0c6c | 配布物の vcs SHA（a71229f8eab0…）の github.com/DoumanAsh/clipboard-win から本文（LICENSE）を取り、追補 notices-supplement/clipboard-win-5.5.0.txt で載せる（著作権行を含む）。写し：provenance/evidence/clipboard-win/<checksum>/repo-a71229f8eab05000491982a0e6b4b3e66b3e0c6c/ |
| cookie-factory | 0.3.3 | no | MIT | d36b805dbd7dd65f2df947235c5bcc573afe2c76 | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| dispatch2 | 0.3.1 | no | Zlib OR Apache-2.0 OR MIT | 8852b424193ca41602281b3d7540d7c8ed51e49a | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| drm-fourcc | 2.2.0 | no | MIT | 7b9f80060ffd4b35cd236437e65a17fb517d163c | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| gbm-sys | 0.4.0 | no | MIT | 2b4047f8e5ab4d050d4ed88f5ee2515069478fac | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| gl | 0.14.0 | no | Apache-2.0 | ea503e8d5fb6d73c6030e6191ce738cd3bf3433e | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| gl_generator | 0.14.0 | no | Apache-2.0 | ea503e8d5fb6d73c6030e6191ce738cd3bf3433e | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| harfrust | 0.5.2 | yes | MIT | efdae3142ab76a2f1524d72cff9e3dfdc5afd7ca | 配布物の vcs SHA（efdae3142ab7…）の github.com/harfbuzz/harfrust から本文（LICENSE）を取り、追補 notices-supplement/harfrust-0.5.2.txt で載せる（著作権行を含む）。写し：provenance/evidence/harfrust/<checksum>/repo-efdae3142ab76a2f1524d72cff9e3dfdc5afd7ca/ |
| khronos_api | 3.1.0 | no | Apache-2.0 | f150967b1c44ae888e6676f93f639ebc82771bdc | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| libappindicator-sys | 0.10.0 | no | Apache-2.0 OR MIT | d9cfa26a20f9f1f91869d0253acd7d5adeda9999 | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| libwayshot-xcap | 0.3.3 | no | BSD-2-Clause | 4351de93758fa02e3c01b712aabbb8fdb8d7ef19 | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2 | 0.6.5 | no | MIT | d7d2fa23ceaa5e6096c923b081040e5d81b3b9df | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-app-kit | 0.3.2 | no | Zlib OR Apache-2.0 OR MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-core-audio | 0.3.2 | no | Zlib OR Apache-2.0 OR MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-core-audio-types | 0.3.2 | no | Zlib OR Apache-2.0 OR MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-core-foundation | 0.3.2 | no | Zlib OR Apache-2.0 OR MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-core-graphics | 0.3.2 | no | Zlib OR Apache-2.0 OR MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-core-media | 0.3.2 | no | Zlib OR Apache-2.0 OR MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-core-video | 0.3.2 | no | Zlib OR Apache-2.0 OR MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-encode | 4.1.0 | no | MIT | 8d214f5477365ffcbcbb7de058c86ed9a518efb7 | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-foundation | 0.3.2 | no | MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-io-surface | 0.3.2 | no | Zlib OR Apache-2.0 OR MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-screen-capture-kit | 0.3.2 | no | Zlib OR Apache-2.0 OR MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| objc2-ui-kit | 0.3.2 | no | Zlib OR Apache-2.0 OR MIT | 7b1abfd750a2cacaea71d6a56ecfb83cb7de560b | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| profiling | 1.0.18 | yes | MIT OR Apache-2.0 | 8271551172eb6fa4cba47369aedd93790c623df9 | 配布物の vcs SHA（8271551172eb…）の github.com/aclysma/profiling から本文（LICENSE-MIT, LICENSE-APACHE）を取り、追補 notices-supplement/profiling-1.0.18.txt で載せる（著作権行を含む）。写し：provenance/evidence/profiling/<checksum>/repo-8271551172eb6fa4cba47369aedd93790c623df9/ |
| profiling-procmacros | 1.0.18 | yes | MIT OR Apache-2.0 | 8271551172eb6fa4cba47369aedd93790c623df9 | 配布物の vcs SHA（8271551172eb…）の github.com/aclysma/profiling から本文（LICENSE-MIT, LICENSE-APACHE）を取り、追補 notices-supplement/profiling-procmacros-1.0.18.txt で載せる（著作権行を含む）。写し：provenance/evidence/profiling-procmacros/<checksum>/repo-8271551172eb6fa4cba47369aedd93790c623df9/ |
| quantette | 0.6.0 | yes | MIT OR Apache-2.0 | 066855ad3efb4143c3b901c812f80b9b17f8f303 | 配布物の vcs SHA（066855ad3efb…）の github.com/IanManske/quantette から本文（LICENSE-MIT, LICENSE-APACHE）を取り、追補 notices-supplement/quantette-0.6.0.txt で載せる（著作権行を含む）。写し：provenance/evidence/quantette/<checksum>/repo-066855ad3efb4143c3b901c812f80b9b17f8f303/ |
| rsqlite-vfs | 0.2.0 | no | MIT | 3d8318430bacd7d6a1aafdf5b5e54fb0fee8d451 | x86_64-pc-windows-msvc のビルドに入らない（cargo tree／cargo about で確認）。表示の対象外なので追補しない。将来ターゲットに入るなら、リポジトリの該当 SHA から本文を取って追補するか採用を見直す |
| zune-core | 0.4.12 | yes | MIT OR Apache-2.0 OR Zlib | f8fbb123d5ed04441e8324a555bfcda0cb1bd28f | 配布物の vcs SHA（f8fbb123d5ed…）の github.com/etemesi254/zune-image から本文（LICENSE.md, LICENSE-ZLIB）を取り、追補 notices-supplement/zune-core-0.4.12.txt で載せる（著作権行を含む）。写し：provenance/evidence/zune-core/<checksum>/repo-f8fbb123d5ed04441e8324a555bfcda0cb1bd28f/ |
| zune-jpeg | 0.4.21 | yes | MIT OR Apache-2.0 OR Zlib | fa2c767a01d7d9373911d0bf63e0588553d67e0e | 配布物の vcs SHA（fa2c767a01d7…）の github.com/etemesi254/zune-image から本文（LICENSE.md, LICENSE-ZLIB）を取り、追補 notices-supplement/zune-jpeg-0.4.21.txt で載せる（著作権行を含む）。写し：provenance/evidence/zune-jpeg/<checksum>/repo-fa2c767a01d7d9373911d0bf63e0588553d67e0e/ |

## 参考：LICENSE の実物はあるが、cargo about が汎用本文で出したクレート（対象ターゲットに入るもの）

配布物に本文ファイルはあるが、cargo about が表示に選んだライセンス（二重ライセンスのうちの一方など）のファイルが無い、または本文の判定が閾値に届かなかったもの。表示には配布物のファイルから写した本文を追補で足すかを G3 までに決める（未決定）。

件数：42 件

| クレート | 版 | 汎用本文で出したライセンス | 配布物にある本文ファイル |
|---|---|---|---|
| ab_glyph | 0.2.33 | Apache-2.0 | LICENSE |
| ab_glyph_rasterizer | 0.1.10 | Apache-2.0 | LICENSE |
| chrono | 0.4.46 | MIT | LICENSE.txt |
| chrono-tz | 0.10.4 | MIT | LICENSE |
| dpi | 0.1.2 | MIT | LICENSE, LICENSE-LIBM-MIT |
| exr | 1.74.3 | BSD-3-Clause | LICENSE.md |
| libm | 0.2.16 | MIT | LICENSE.txt |
| nalgebra | 0.32.6 | BSD-3-Clause | LICENSE |
| owned_ttf_parser | 0.25.3 | Apache-2.0 | LICENSE |
| palette_math | 0.7.7 | MIT | LICENSE-APACHE, LICENSE_MIT |
| ryu | 1.0.23 | Apache-2.0 | LICENSE-APACHE, LICENSE-BOOST |
| simd_helpers | 0.1.1 | MIT | LICENSE |
| wide | 0.7.33 | MIT | LICENSE-ZLIB.md |
| windows | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows | 0.62.2 | MIT | license-apache-2.0, license-mit |
| windows-collections | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-collections | 0.3.2 | MIT | license-apache-2.0, license-mit |
| windows-core | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-core | 0.62.2 | MIT | license-apache-2.0, license-mit |
| windows-future | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-future | 0.3.2 | MIT | license-apache-2.0, license-mit |
| windows-implement | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-implement | 0.60.2 | MIT | license-apache-2.0, license-mit |
| windows-interface | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-interface | 0.59.3 | MIT | license-apache-2.0, license-mit |
| windows-link | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-link | 0.2.1 | MIT | license-apache-2.0, license-mit |
| windows-numerics | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-numerics | 0.3.1 | MIT | license-apache-2.0, license-mit |
| windows-reference | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-registry | 0.6.1 | MIT | license-apache-2.0, license-mit |
| windows-result | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-result | 0.4.1 | MIT | license-apache-2.0, license-mit |
| windows-strings | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-strings | 0.5.1 | MIT | license-apache-2.0, license-mit |
| windows-sys | 0.59.0 | MIT | license-apache-2.0, license-mit |
| windows-sys | 0.61.2 | MIT | license-apache-2.0, license-mit |
| windows-targets | 0.52.6 | MIT | license-apache-2.0, license-mit |
| windows-threading | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows-threading | 0.2.1 | MIT | license-apache-2.0, license-mit |
| windows-time | 0.101.0 | MIT | license-apache-2.0, license-mit |
| windows_x86_64_msvc | 0.52.6 | MIT | license-apache-2.0, license-mit |
