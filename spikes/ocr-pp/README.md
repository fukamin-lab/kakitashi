# 前回の測定と rten の関門

自作の合成画像専用。製品に組み込まない。[O1](../../docs/spikes/ocr-o1.md) の w1 と
[測定](../../docs/ocr-accuracy-spike.md) の公式モデル・Python 環境を用意し、
target/ocr-accuracy を作業場所として pp.py を実行。既存 .ms は再利用するため空の results で始める。
results/pp へ ../ocr-o1/w1 の manifest.tsv と *.ref をコピーし、
python -I -B -X utf8 ../../spikes/g2d-ocr/retest.py results/pp で採点する。
正解を検出・認識には渡さない。
