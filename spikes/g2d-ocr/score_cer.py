"""G2(d) の採点：文字誤り率（CER）。標準ライブラリだけ。
正規化（PLAN-v2 3.4 (d)）：(1) Unicode NFKC、(2) 空白（改行・CJK の間のスペースを含む）をすべて除く。
生の CER：改行だけを除き、空白・全角半角はそのまま。
CER = 編集距離(OCR, 正解) / 正解の文字数。編集距離は Myers/Hyyrö のビット並列法（Python の多倍長整数）。
使い方：python -X utf8 -I -B score_cer.py <outdir>   （<outdir>/results/*.truth.txt と *.ocr.txt を読む）
"""
import collections, os, re, sys, unicodedata


def edit_distance(a, b):
    """Levenshtein 距離（挿入・削除・置換が各1）。Hyyrö 2001 のビット並列法。"""
    if len(a) < len(b):
        a, b = b, a
    m = len(b)
    if m == 0:
        return len(a)
    peq = collections.defaultdict(int)
    for i, ch in enumerate(b):
        peq[ch] |= 1 << i
    pv, mv, score = (1 << m) - 1, 0, m
    mask = (1 << m) - 1
    high = 1 << (m - 1)
    for ch in a:
        eq = peq.get(ch, 0)
        xv = eq | mv
        xh = (((eq & pv) + pv) ^ pv) | eq
        ph = mv | (~(xh | pv) & mask)
        mh = pv & xh
        if ph & high:
            score += 1
        elif mh & high:
            score -= 1
        ph = ((ph << 1) | 1) & mask
        mh = (mh << 1) & mask
        pv = mh | (~(xv | ph) & mask)
        mv = ph & xv
    return score


def norm(s):
    return "".join(unicodedata.normalize("NFKC", s).split())


def raw(s):
    return s.replace("\r", "").replace("\n", "")


def main():
    out = sys.argv[1]
    rd = os.path.join(out, "results")
    rows = []
    for fn in sorted(os.listdir(rd)):
        if not fn.endswith(".ocr.txt"):
            continue
        cid = fn[: -len(".ocr.txt")]
        base = re.sub(r"-(direct|down\d+|tiles)$", "", cid)
        truth = open(os.path.join(rd, base + ".truth.txt"), encoding="utf-8").read()
        ocr = open(os.path.join(rd, fn), encoding="utf-8").read()
        tn, on = norm(truth), norm(ocr)
        tr, orr = raw(truth), raw(ocr)
        cer_n = edit_distance(on, tn) / max(1, len(tn))
        cer_r = edit_distance(orr, tr) / max(1, len(tr))
        # 順序に依らない指標：正解の文字の多重集合のうち、OCR の結果に現れなかった割合（並びの誤りを除いた「読めなかった・誤った文字」）
        ct, co = collections.Counter(tn), collections.Counter(on)
        miss = 1 - sum((ct & co).values()) / max(1, len(tn))
        rows.append((cid, len(tn), cer_n, cer_r, miss))
    with open(os.path.join(out, "g2d-cer.tsv"), "w", encoding="utf-8", newline="\n") as f:
        f.write("cond\ttruth_chars_norm\tCER_norm\tCER_raw\tbag_miss_norm\n")
        for r in rows:
            f.write(f"{r[0]}\t{r[1]}\t{r[2]:.4f}\t{r[3]:.4f}\t{r[4]:.4f}\n")
    # 分類ごとの集計（拡大の条件と大きい画像は別に）
    agg = collections.defaultdict(lambda: [0, 0.0, 0.0, 0.0])
    for cid, n, cn, cr, bm in rows:
        if cid.startswith("big"):
            continue
        m = re.search(r"-x(\d)$", cid)
        cat = cid.split("-")[0] + (f"(upscale x{m.group(1)})" if m else "")
        agg[cat][0] += n
        agg[cat][1] += cn * n
        agg[cat][2] += cr * n
        agg[cat][3] += bm * n
    with open(os.path.join(out, "g2d-cer-summary.tsv"), "w", encoding="utf-8", newline="\n") as f:
        f.write("category\ttruth_chars_norm(all conditions)\tCER_norm(weighted)\tCER_raw(weighted)\tbag_miss_norm(weighted)\n")
        for cat, (n, cn, cr, bm) in agg.items():
            f.write(f"{cat}\t{n}\t{cn / n:.4f}\t{cr / n:.4f}\t{bm / n:.4f}\n")
    print(open(os.path.join(out, "g2d-cer-summary.tsv"), encoding="utf-8").read())
    for r in rows:
        print(f"{r[0]:45s} n={r[1]:6d} CER_norm={r[2]*100:6.2f}%  CER_raw={r[3]*100:6.2f}%  miss={r[4]*100:6.2f}%")


if __name__ == "__main__":
    # 自己検査
    assert edit_distance("kitten", "sitting") == 3
    assert edit_distance("", "abc") == 3 and edit_distance("abc", "abc") == 0
    assert edit_distance("今日は晴れ", "今日は雨") == 2
    main()
