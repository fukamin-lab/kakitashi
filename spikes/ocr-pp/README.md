# 前回の測定と rten の関門

自作の合成画像専用。製品に組み込まない。[O1](../../docs/spikes/ocr-o1.md) の w1 と
[測定](../../docs/ocr-accuracy-spike.md) の公式モデル・Python 環境を用意し、
target/ocr-accuracy を作業場所として pp.py を実行。既存 .ms は再利用するため空の results で始める。
results/pp へ ../ocr-o1/w1 の manifest.tsv と *.ref をコピーし、
python -I -B -X utf8 ../../spikes/g2d-ocr/retest.py results/pp で採点する。
正解を検出・認識には渡さない。

## P2-1 再現手順

リポジトリのルートで次を実行する。モデルの版・ハッシュは
[pack.txt](../../crates/ocr-pp/pack.txt) を参照。測定専用の example は製品では配布しない。
`target/pp-gate` は新しい測定先に替えてもよい。

```powershell
python -I -B scripts/pp_pack.py fetch
$savedFlags = $env:RUSTFLAGS
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo run --locked --release -p kakitashi-ocr-pp --example gate -- target/pp-models target/ocr-o1/w1 target/pp-gate
python -I -B -X utf8 spikes/ocr-pp/score.py target/pp-gate
```

採点は前回の ORT 出力も照合する。スコアの非ゼロ終了時に後続の実装には進まない。
同一入力での推論差を調べるには、前回の測定環境内で以下を実行する。
出力は先頭ページからの累計で、検出の判定差は 0.2 をまたいだ画素数を指す。

```powershell
cargo build --locked --release -p kakitashi-ocr-pp --example replay
$t = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).target_directory
Push-Location target/ocr-accuracy
try {
    python -I -B -X utf8 ../../spikes/ocr-pp/compare.py "$t/release/examples/replay.exe" article-Meiryo-16px-dark.0 code-Consolas-14px-light.0 ui-9pt-100pct-light.0 ui-10pt-125pct-light.0
    python -I -B -X utf8 ../../spikes/ocr-pp/compare.py "$t/release/examples/replay.exe" article-YuGothic-16px-light.0
} finally {
    Pop-Location
    $env:RUSTFLAGS = $savedFlags
}
```

