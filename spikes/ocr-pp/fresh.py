"""New seed and genuine hyphen counterexamples. No correction in the product."""
from bench import Path, run, struct
import runpy
import re
from PIL import Image, ImageDraw, ImageFont

score = runpy.run_path("spikes/g2d-ocr/score_cer.py")
norm, dist = score["norm"], score["edit_distance"]
root = Path("target/ocr-o1/seed")


def evaluate(name, inputs):
    n = before = after = edits = 0
    for image, ref in inputs:
        result, _ = run(image)
        assert result
        fixed = re.sub(r"(?<=[ァ-ヶ])[-‐‑–−－]", "ー", result)
        n += len(norm(ref))
        before += dist(norm(ref), norm(result))
        after += dist(norm(ref), norm(fixed))
        edits += dist(norm(result), norm(fixed))
        if name == "table":
            print("table lines",len(ref.splitlines()),len(result.splitlines()),
                  "cells per first row",len(result.splitlines()[0].split()))
    print(name,n,before,after,edits,flush=True)


for cat, key in [("small","ui-9pt-100pct"), ("large","ui-9pt-125pct"),
                 ("article","article-YuGothic-16px"), ("code","code-Consolas-14px"),
                 ("table","table-YuGothicUI-16px")]:
    files = [root / (key+"-"+tone+".0.gray") for tone in ["light","dark"]]
    evaluate(cat, [(p.read_bytes(),p.with_suffix(".ref").read_text(encoding="utf8")) for p in files])


def counterexample(size):
    rows = ["コード-レビュー", "メニュー-設定", "テスト-01", "サーバ-東京", "キー-値",
            "カテゴリ-A", "タグ-ID", "ファイル-2026", "リスト-追加", "データ-入力"]
    img = Image.new("L",(400,420),255)
    draw = ImageDraw.Draw(img)
    font = ImageFont.truetype("C:/Windows/Fonts/meiryo.ttc",size)
    for i,line in enumerate(rows):
        draw.text((24,10+40*i),line,font=font,fill=0)
    return struct.pack("<II",*img.size)+img.tobytes(), "\n".join(rows)


evaluate("hyphens",[counterexample(18),counterexample(24)])
