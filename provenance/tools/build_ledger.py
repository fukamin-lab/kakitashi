"""来歴台帳（provenance/ledger.toml）の crate 項目を、実物から機械的に作る（PLAN-v2 3.2.1・3.2.2）。

使い方（kakitashi/ で実行）:
    python -X utf8 -I -B provenance/tools/build_ledger.py --session <セッションID>

入力（すべてローカル。ネットワークは使わない）:
  provenance/candidates/<set>/Cargo.lock                         依存の版と checksum
  provenance/candidates/<set>/metadata-all.json                  cargo metadata（全ターゲット）
  provenance/candidates/<set>/metadata-x86_64-pc-windows-msvc.json  cargo metadata --filter-platform
  provenance/candidates/<set>/about.json                         cargo about generate --format json の出力（ライセンス本文の判定）
  ~/.cargo/registry/src/*/<name>-<version>/                      crates.io の配布物（展開済み）
  provenance/manual/*.toml                                       手で書く項目（kind=repo/tool/asset、LICENSE 実物なしの扱い）

出力:
  provenance/ledger.toml               1件＝1対象
  provenance/evidence/<name>/<revision>/   LICENSE 類の写し（配布物から）
  provenance/no-license-file.md        LICENSE 実物なしクレートの一覧
  provenance/candidates/summary.json   件数の集計
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import sys
import tomllib
from datetime import datetime, timezone, timedelta
from pathlib import Path

JST = timezone(timedelta(hours=9))
SETS = ["spikes", "main"]
TARGET = "x86_64-pc-windows-msvc"
ALLOWED = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "BSL-1.0", "Unicode-3.0", "Unicode-DFS-2016"}
# クレートごとの例外（PLAN-v2 5.2）。MPL-2.0 は改変しない依存としてだけ。
EXCEPTIONS = {}  # name -> set(licenses)。deny.toml の [[licenses.exceptions]] と同じにする
LICENSE_RE = re.compile(r"^(licen[cs]e|copying|unlicen[cs]e|copyright|notice|authors|patents)([-_.].*)?$", re.I)
NOTICE_RE = re.compile(r"^notice([-_.].*)?$", re.I)
ASSET_EXT = {".ttf", ".otf", ".ttc", ".woff", ".woff2", ".ico", ".cur", ".svg", ".png", ".jpg", ".jpeg", ".bmp", ".gif"}


def sha256(p: Path) -> str:
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(65536), b""):
            h.update(b)
    return h.hexdigest()


def tq(s: str) -> str:
    """TOML の基本文字列へ。"""
    return json.dumps(s, ensure_ascii=False)


# --- SPDX 式の簡易評価（AND / OR / WITH / 括弧）---
def tokenize(expr):
    return re.findall(r"\(|\)|[A-Za-z0-9.+\-]+", expr.replace("/", " OR "))


def parse(tokens):
    pos = 0

    def or_expr():
        nonlocal pos
        node = and_expr()
        while pos < len(tokens) and tokens[pos].upper() == "OR":
            pos += 1
            node = ("OR", node, and_expr())
        return node

    def and_expr():
        nonlocal pos
        node = atom()
        while pos < len(tokens) and tokens[pos].upper() == "AND":
            pos += 1
            node = ("AND", node, atom())
        return node

    def atom():
        nonlocal pos
        t = tokens[pos]
        if t == "(":
            pos += 1
            n = or_expr()
            pos += 1  # ')'
            return n
        pos += 1
        if pos < len(tokens) and tokens[pos].upper() == "WITH":
            exc = tokens[pos + 1]
            pos += 2
            return ("LIC", f"{t} WITH {exc}")
        return ("LIC", t)

    return or_expr()


def satisfiable(node, allowed):
    k = node[0]
    if k == "LIC":
        return node[1] in allowed
    if k == "OR":
        return satisfiable(node[1], allowed) or satisfiable(node[2], allowed)
    return satisfiable(node[1], allowed) and satisfiable(node[2], allowed)


def verdict_for(name, expr):
    if not expr:
        return "deny", "Cargo.toml に license が無い（license-file だけ、または無し）。個別判断"
    try:
        tree = parse(tokenize(expr))
    except Exception:  # noqa: BLE001
        return "deny", f"SPDX 式を解釈できない: {expr}"
    if satisfiable(tree, ALLOWED):
        return "allow", ""
    if name in EXCEPTIONS and satisfiable(tree, ALLOWED | EXCEPTIONS[name]):
        return "allow-with-exception", f"例外ライセンス {sorted(EXCEPTIONS[name])}（deny.toml の例外と同じ）"
    return "deny", f"許可リストで満たせない: {expr}"


def registry_dirs():
    base = Path.home() / ".cargo" / "registry" / "src"
    return [d for d in base.iterdir() if d.is_dir()] if base.exists() else []


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--session", required=True)
    args = ap.parse_args()
    root = Path.cwd()
    prov = root / "provenance"
    now = datetime.now(JST).isoformat(timespec="seconds")

    crates = {}  # (name, version) -> info
    for s in SETS:
        cdir = prov / "candidates" / s
        lock = tomllib.loads((cdir / "Cargo.lock").read_text(encoding="utf-8"))
        meta_all = json.loads((cdir / "metadata-all.json").read_text(encoding="utf-8"))
        meta_t = json.loads((cdir / f"metadata-{TARGET}.json").read_text(encoding="utf-8"))
        about_path = cdir / "about.json"
        about = json.loads(about_path.read_text(encoding="utf-8")) if about_path.exists() else None
        in_meta_target = {(p["name"], p["version"]) for p in meta_t["packages"]}
        # 実際の機能解決での対象ターゲットの集合（cargo tree --target ... -e normal,build）。cargo about の集合と一致する。
        tree_lines = (cdir / f"tree-{TARGET}.txt").read_text(encoding="utf-8").split("\n")
        in_target = {(l.split(" ")[0], l.split(" ")[1].lstrip("v")) for l in tree_lines if l.strip()}
        pkgs = {(p["name"], p["version"]): p for p in meta_all["packages"]}
        # cargo about の判定：crate ごとの本文の判定
        about_by = {}
        if about:
            for lic in about.get("licenses", []):
                synthesized = not lic.get("source_path")
                for used in lic.get("used_by", []):
                    c = used.get("crate", {})
                    key = (c.get("name"), c.get("version"))
                    about_by.setdefault(key, set()).add((lic.get("id"), synthesized))
        for p in lock["package"]:
            if p.get("source") is None:
                continue  # 擬似パッケージ自身
            key = (p["name"], p["version"])
            info = crates.setdefault(key, {"name": p["name"], "version": p["version"], "source": p["source"], "checksum": p.get("checksum"), "sets": [], "target_sets": [], "meta_only_sets": [], "about_ids": set()})
            info["sets"].append(s)
            if key in in_target:
                info["target_sets"].append(s)
            elif key in in_meta_target:
                info["meta_only_sets"].append(s)
            meta = pkgs.get(key)
            if meta:
                info["license"] = meta.get("license")
                info["license_file"] = meta.get("license_file")
                info["repository"] = meta.get("repository")
                info["manifest_path"] = meta.get("manifest_path")
            info["about_ids"] |= about_by.get(key, set())

    ledger_lines = []
    ledger_lines.append("# 来歴台帳（PLAN-v2 3.2.1）。1件＝1対象。")
    ledger_lines.append("# kind=crate の項目は provenance/tools/build_ledger.py が実物（Cargo.lock・cargo metadata・配布物・cargo about の判定）から生成する。手で直さない。")
    ledger_lines.append("# kind=repo/tool/asset と、LICENSE 実物なしの扱いは provenance/manual/*.toml に手で書き、ここへ連結される。")
    ledger_lines.append("# 追加の項目（計画 3.2.1 の外）：sets（どの候補集合に載るか）、vcs_sha（配布物の .cargo_vcs_info.json）、repository、about_detected（cargo about が本文から判定した SPDX）。")
    ledger_lines.append(f"# 生成日時：{now}")
    ledger_lines.append("")

    no_license = []
    synth_with_files = []
    asset_hits = []
    summary = {"generated_at": now, "total": 0, "targets_yes": 0, "by_set": {s: 0 for s in SETS}, "verdict": {}, "no_license_file": 0, "notice_file_yes": 0}
    manual_overrides = {}
    for mf in sorted((prov / "manual").glob("*.toml")):
        data = tomllib.loads(mf.read_text(encoding="utf-8"))
        for o in data.get("crate_override", []):
            manual_overrides[(o["name"], o["version"])] = o

    for key in sorted(crates, key=lambda k: (k[0].lower(), k[1])):
        c = crates[key]
        name, version = key
        rev = c["checksum"]
        pdir = Path(c["manifest_path"]).parent if c.get("manifest_path") else None
        lic_files = []
        notice = None
        vcs_sha = None
        if pdir and pdir.exists():
            cand = [f for f in pdir.iterdir() if f.is_file() and LICENSE_RE.match(f.name)]
            if c.get("license_file"):
                lf = (pdir / c["license_file"]).resolve()
                if lf.exists() and lf not in [x.resolve() for x in cand]:
                    cand.append(lf)
            ev = prov / "evidence" / name / rev
            for f in sorted(cand, key=lambda x: x.name.lower()):
                h = sha256(f)
                ev.mkdir(parents=True, exist_ok=True)
                dst = ev / f.name
                shutil.copyfile(f, dst)
                lic_files.append({"path": f"provenance/evidence/{name}/{rev}/{f.name}", "sha256": h})
                if NOTICE_RE.match(f.name):
                    notice = {"file": f.name, "sha256": h}
            vi = pdir / ".cargo_vcs_info.json"
            if vi.exists():
                try:
                    vcs_sha = json.loads(vi.read_text(encoding="utf-8")).get("git", {}).get("sha1")
                except Exception:  # noqa: BLE001
                    pass
            if c["target_sets"]:
                for dp, _dn, fn in os.walk(pdir):
                    for x in fn:
                        if Path(x).suffix.lower() in ASSET_EXT:
                            asset_hits.append((name, version, os.path.relpath(os.path.join(dp, x), pdir).replace("\\", "/")))
        real_license_files = [lf for lf in lic_files if not NOTICE_RE.match(Path(lf["path"]).name)]
        verdict, vnote = verdict_for(name, c.get("license"))
        targets = "yes" if c["target_sets"] else "no"
        notice_mode = "cargo-about" if targets == "yes" else "none"
        notes = []
        if vnote:
            notes.append(vnote)
        if targets == "no":
            notes.append(f"{TARGET} のビルドに入らない（表示の対象外。台帳には残す）")
        if c["meta_only_sets"] and targets == "no":
            notes.append("cargo metadata --filter-platform には載るが、実際の機能解決（cargo tree／cargo about）ではビルドに入らない")
        synth = sorted(i for i, sy in c["about_ids"] if sy and i)
        if synth and targets == "yes":
            notes.append(f"cargo about が本文を配布物のファイルでなく SPDX の汎用本文で出した：{synth}（著作権行なし）")
        mo = manual_overrides.get(key)
        if targets == "yes" and real_license_files and synth:
            synth_with_files.append((name, version, synth, [Path(x["path"]).name for x in real_license_files]))
            # 配布物にある本文（evidence の写し）をそのまま追補にする（著作権行を落とさないため。PLAN-v2 5.4-1）
            sup_name = f"{name}-{version}.txt"
            parts = [f"{name} {version}",
                     f"cargo about がこのクレートの本文を SPDX の汎用本文（{', '.join(synth)}）で出したため、crates.io の配布物（checksum {rev}）にある本文ファイルをそのまま載せる。"]
            for lf in real_license_files:
                parts.append("")
                parts.append(f"---- {Path(lf['path']).name} (sha256 {lf['sha256']}) ----")
                parts.append((root / lf["path"]).read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").rstrip("\n"))
            (prov / "notices-supplement" / sup_name).write_text("\n".join(parts) + "\n", encoding="utf-8", newline="\n")
            if not (mo and mo.get("notice")):
                notice_mode = f"cargo-about+supplement:{sup_name}"
                notes.append(f"追補 notices-supplement/{sup_name} で配布物の本文を載せる")
        if not real_license_files:
            no_license.append({"name": name, "version": version, "targets": targets, "license": c.get("license"), "repository": c.get("repository"), "vcs_sha": vcs_sha, "override": mo})
            notes.append("配布物に LICENSE の実物が無い（no-license-file.md）")
        if mo:
            if mo.get("notice"):
                notice_mode = mo["notice"]
            if mo.get("verdict"):
                verdict = mo["verdict"]
            if mo.get("notes"):
                notes.append(mo["notes"])
        if notice and targets == "yes":
            notes.append(f"NOTICE ファイルあり（{notice['file']}）。cargo about の出力に載るかを第三者表示で確かめる")
        summary["total"] += 1
        summary["targets_yes"] += targets == "yes"
        for s in c["sets"]:
            summary["by_set"][s] += 1
        summary["verdict"][verdict] = summary["verdict"].get(verdict, 0) + 1
        summary["notice_file_yes"] += bool(notice)

        L = ledger_lines
        L.append("[[entry]]")
        L.append('kind = "crate"')
        L.append(f"name = {tq(name)}")
        L.append(f"version = {tq(version)}")
        L.append(f"source = {tq('https://crates.io/crates/' + name + '/' + version)}")
        L.append(f"revision = {tq(rev or '')}  # Cargo.lock の checksum（crates.io 配布物の SHA-256）")
        if c.get("repository"):
            L.append(f"repository = {tq(c['repository'])}")
        if vcs_sha:
            L.append(f"vcs_sha = {tq(vcs_sha)}")
        L.append(f"license_spdx = {tq(c.get('license') or '')}  # 配布物の Cargo.toml の license")
        L.append("about_detected = [" + ", ".join(tq(i + ("（汎用本文）" if sy else "")) for i, sy in sorted(x for x in c["about_ids"] if x[0])) + "]  # cargo about が表示に使った本文の SPDX（汎用本文＝配布物のファイルが無く SPDX の標準文で代用）")
        if lic_files:
            L.append("license_files = [")
            for lf in lic_files:
                L.append(f"  {{ path = {tq(lf['path'])}, sha256 = {tq(lf['sha256'])} }},")
            L.append("]")
        else:
            L.append('license_files = "無し"')
        L.append(f"evidence = {tq(f'provenance/evidence/{name}/{rev}/' if lic_files else '無し')}")
        L.append(f"checked_by = {tq(args.session)}")
        L.append(f"checked_at = {tq(now)}")
        L.append(f"method = {tq('cargo generate-lockfile / cargo fetch / cargo metadata --filter-platform ' + TARGET + ' / 配布物（~/.cargo/registry/src）の LICENSE 類を走査 / cargo about generate --format json')}")
        L.append(f"verdict = {tq(verdict)}")
        L.append(f"notice = {tq(notice_mode)}")
        L.append(f"notice_file = {tq('yes' if notice else 'no')}" + (f"\nnotice_file_sha256 = {tq(notice['sha256'])}" if notice else ""))
        L.append(f"targets = {tq(targets)}")
        L.append("sets = [" + ", ".join(tq(s) for s in c["sets"]) + "]")
        L.append("target_sets = [" + ", ".join(tq(s) for s in c["target_sets"]) + "]  # 対象ターゲットのビルドに入る候補集合（cargo tree の集合）")
        L.append(f"notes = {tq('／'.join(notes))}")
        L.append("")

    # 手で書く項目（repo / tool / asset など）を連結
    for mf in sorted((prov / "manual").glob("*.toml")):
        txt = mf.read_text(encoding="utf-8")
        body = "\n".join(l for l in txt.splitlines() if not l.startswith("[[crate_override]]"))
        data = tomllib.loads(txt)
        if data.get("entry"):
            ledger_lines.append(f"# ---- 手で書いた項目：{mf.relative_to(root).as_posix()} ----")
            # entry だけを書き戻す（crate_override は除く）
            for e in data["entry"]:
                ledger_lines.append("[[entry]]")
                for k, v in e.items():
                    if isinstance(v, list):
                        if v and isinstance(v[0], dict):
                            ledger_lines.append(f"{k} = [")
                            for d in v:
                                ledger_lines.append("  { " + ", ".join(f"{kk} = {tq(str(vv))}" for kk, vv in d.items()) + " },")
                            ledger_lines.append("]")
                        else:
                            ledger_lines.append(f"{k} = [" + ", ".join(tq(str(x)) for x in v) + "]")
                    else:
                        ledger_lines.append(f"{k} = {tq(str(v))}")
                ledger_lines.append("")
                summary.setdefault("manual_entries", 0)
                summary["manual_entries"] += 1

    (prov / "ledger.toml").write_text("\n".join(ledger_lines) + "\n", encoding="utf-8")
    tomllib.loads((prov / "ledger.toml").read_text(encoding="utf-8"))  # 構文の確認

    summary["no_license_file"] = len(no_license)
    summary["no_license_file_targets_yes"] = sum(1 for n in no_license if n["targets"] == "yes")
    summary["dependency_asset_files"] = [{"crate": a, "version": b, "path": p} for a, b, p in asset_hits]
    (prov / "candidates" / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")

    # no-license-file.md
    M = ["# LICENSE 実物なしクレートの一覧（PLAN-v2 3.2.2-2）", "",
         f"生成：{now}（`provenance/tools/build_ledger.py`。配布物の最上位と Cargo.toml の `license-file` を走査）", "",
         "「LICENSE 実物なし」は、crates.io の配布物に LICENSE／COPYING 等の本文ファイルが1つも無いこと。`cargo about` 0.9.3 はこの場合 SPDX の汎用本文で代用し、著作権行が入らない（G0 で確認：about.json の該当ライセンスの `source_path` が空）。対象ターゲットに入るものは、リポジトリの該当 commit から本文を取って追補にした。", "",
         f"件数：{len(no_license)} 件（うち {TARGET} のビルドに入るもの {summary['no_license_file_targets_yes']} 件）", "",
         "| クレート | 版 | ターゲットに入るか | Cargo.toml の license | 配布物の vcs SHA | 扱い |", "|---|---|---|---|---|---|"]
    for n in no_license:
        o = n["override"] or {}
        how = o.get("treatment", "**未記入**")
        M.append(f"| {n['name']} | {n['version']} | {n['targets']} | {n['license'] or '（無し）'} | {n['vcs_sha'] or '（無し）'} | {how} |")
    M += ["", "## 参考：LICENSE の実物はあるが、cargo about が汎用本文で出したクレート（対象ターゲットに入るもの）", "",
          "配布物に本文ファイルはあるが、cargo about が表示に選んだライセンス（二重ライセンスのうちの一方など）のファイルが無い、または本文の判定が閾値に届かなかったもの。表示には配布物のファイルから写した本文を追補で足すかを G3 までに決める（未決定）。", "",
          f"件数：{len(synth_with_files)} 件", "", "| クレート | 版 | 汎用本文で出したライセンス | 配布物にある本文ファイル |", "|---|---|---|---|"]
    for n, v, sy, files in synth_with_files:
        M.append(f"| {n} | {v} | {', '.join(sy)} | {', '.join(files)} |")
    summary["synthesized_with_files"] = len(synth_with_files)
    (prov / "no-license-file.md").write_text("\n".join(M) + "\n", encoding="utf-8")

    print(json.dumps({k: v for k, v in summary.items() if k != "dependency_asset_files"}, ensure_ascii=False, indent=1))
    print("dependency asset files:", len(asset_hits))
    for n in no_license:
        print("NO-LICENSE", n["name"], n["version"], n["targets"], n["license"], n["repository"], n["vcs_sha"])


if __name__ == "__main__":
    sys.exit(main())
