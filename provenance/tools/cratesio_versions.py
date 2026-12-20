"""crates.io の公開 API から、クレートの最新安定版・ライセンス表記・リポジトリを読み取る（読み取りのみ）。

使い方: python -I -B provenance/tools/cratesio_versions.py <出力JSON> <crate> [<crate> ...]
- User-Agent は汎用名（個人情報を含めない）。
- 1 秒に 1 回までに抑える（crates.io のクローラー方針に合わせる）。
"""
import json
import sys
import time
import urllib.request
from datetime import datetime, timezone, timedelta

JST = timezone(timedelta(hours=9))
UA = "kakitashi-provenance-check (read-only)"


def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": "application/json"})
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.load(r)


def main():
    out_path = sys.argv[1]
    result = {"checked_at": datetime.now(JST).isoformat(timespec="seconds"), "method": "GET https://crates.io/api/v1/crates/<name>", "crates": {}}
    for name in sys.argv[2:]:
        try:
            d = get(f"https://crates.io/api/v1/crates/{name}")
            c = d["crate"]
            vers = d.get("versions", [])
            byv = {v["num"]: v for v in vers}
            stable = c.get("max_stable_version")
            newest = c.get("newest_version") or c.get("max_version")
            def info(n):
                v = byv.get(n)
                if not v:
                    return None
                return {"num": n, "license": v.get("license"), "checksum": v.get("checksum"), "created_at": v.get("created_at"), "yanked": v.get("yanked")}
            result["crates"][name] = {
                "max_stable_version": stable,
                "newest_version": newest,
                "stable_info": info(stable) if stable else None,
                "newest_info": info(newest) if newest else None,
                "repository": c.get("repository"),
                "updated_at": c.get("updated_at"),
                "recent_versions": [{"num": v["num"], "license": v.get("license"), "yanked": v.get("yanked"), "created_at": v.get("created_at")} for v in vers[:8]],
            }
        except Exception as e:  # noqa: BLE001
            result["crates"][name] = {"error": repr(e)}
        time.sleep(1.1)
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(result, f, ensure_ascii=False, indent=2)
    for k, v in result["crates"].items():
        if "error" in v:
            print(k, "ERROR", v["error"])
        else:
            si = v["stable_info"] or {}
            print(f"{k}\tstable={v['max_stable_version']}\tnewest={v['newest_version']}\tlicense={si.get('license')}\trepo={v['repository']}")


if __name__ == "__main__":
    main()
