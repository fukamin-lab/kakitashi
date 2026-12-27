# Surface Pro 12（ARM64）でのネイティブビルド検証

- 状態：**手順1（到達確認）で停止**。Surface に接続できなかったため、手順2〜5は未実施
- 確認日時：2026-12-27 09:04〜09:06 JST
- 対象コミット：45f25b6（製品コードは変更していない）

## 1. 確認した事実

確認はすべて、この PC（Windows 11 x64）から行った。IP アドレスと tailnet 名は、この文書には書かない。

| 経路 | 試したこと | 結果 |
|---|---|---|
| Tailscale の状態 | `tailscale status` | ホスト `fukamin-lab`（windows）は `offline, last seen 21h ago`。最終確認は 2026-12-26 11:50 JST ごろ（02:50 UTC） |
| Tailscale の疎通 | `tailscale ping`（5秒待ちを2回） | 2回とも `timed out`、`no reply` |
| SSH | 既存の SSH 設定 `fukamin-lab` で1回（15秒待ち） | `ssh: connect to host <Tailscale IP> port 22: Connection timed out`（終了コード 255） |
| LAN の名前解決 | `fukamin-lab.local` | 該当なし。`fukamin-lab` は Tailscale のアドレスにだけ解決される |
| LAN の近隣機器 | 近隣テーブルにあったルーター以外の2台へ、22番ポートの接続を各1回 | 2台とも接続拒否。どの機器かは特定していない |

- この PC の経路は TCP 接続の段階で時間切れになった。依頼元が中継経由で見た失敗（SSH バナー交換での時間切れ）とは、止まった段階が違う。
- LAN 全体の走査はしていない。中継（Oracle VM）経由の再試行もしていない。

## 2. 推定

- `fukamin-lab` が Surface Pro 12 だと見ている。根拠は、SSH 設定のユーザー名が依頼にある `fy7st` と一致し、OS が Windows であること。機種と ARM64 であることは、接続できていないので未確認。
- 届かない原因は、スリープ、電源オフ、ネットワーク未接続、Tailscale の停止のどれか。この PC からは区別できない。

## 3. 未実施

| 手順 | 内容 |
|---|---|
| 2 | Surface の OS ビルド、Rust、MSVC（ARM64）、Windows SDK、空き容量の確認 |
| 3 | リポジトリ側の実現可能性の分析（依存、C++ シム、WinRT 定義、rten、アーキテクチャ依存の前提） |
| 4 | 試しビルド |
| 5 | クロスコンパイルと x64 エミュレーションの評価 |

Surface には何もインストールも変更もしていない。手順3と、手順5の机上評価は Surface なしでも進められるが、「届かなければ報告して止める」という指示に従い、着手していない。

## 4. 再開の条件

1. Surface を起動してスリープを解除し、ネットワークにつなぐ。
2. Surface の Tailscale が接続済みになっている。
3. この PC の `tailscale status` で `fukamin-lab` の `offline` が消え、`ssh fukamin-lab hostname` が応答する。

ビルド中にスリープへ入ると接続が切れるので、電源につないでおくのがよい。

## 5. 判定

- ネイティブビルド：**判定できない**。「可能」「追加があれば可能」「不可能」のどれを選ぶ根拠もまだない。
- クロスコンパイル：**未評価**。
