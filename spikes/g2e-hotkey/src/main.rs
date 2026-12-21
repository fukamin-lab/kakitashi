//! G2(e) 起動キーの登録試験（PLAN-v2 3.4 (e)）のうち、キーを押さずに確かめられる部分。
//!
//! - 登録の可否：RegisterHotKey を呼び、結果を記録したら**すぐに**解除する（保持は 1 ms 未満。本人のキーを奪わない。17.2）。
//!   キーの押下（合成入力を含む）は一切しない。OS や Snipping Tool の標準動作が同時に起きるかは、押さないと分からないので未実施。
//! - 割り当ての変更：試験専用のキー（Ctrl+Alt+Shift+F13／F14／F15）だけで、古いキーが外れて新しいキーが登録されていること、
//!   失敗したときの巻き戻しを、別プロセスからの登録の可否で確かめる（押さない）。
//! - キーボードフックは使わない（計画の「やらないこと」）。
//! 出典（区分 I）：Microsoft の公式ドキュメント（RegisterHotKey・UnregisterHotKey・ERROR_HOTKEY_ALREADY_REGISTERED、
//! Virtual-Key Codes）と global-hotkey 0.11 の公開 API。
//!
//! 使い方：g2e-hotkey all <outdir>
//!         g2e-hotkey try <mods> <vk>    … 別プロセスから1回だけ登録を試し、すぐ外す（結果を標準出力へ）
//!         g2e-hotkey hold <mods> <vk> <ms> … 別プロセスで登録を保持する（巻き戻しの試験用）

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use g2common::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const MOD_WIN_: u32 = 0x0008;
const MOD_ALT_: u32 = 0x0001;
const MOD_SHIFT_: u32 = 0x0004;
const MOD_CONTROL_: u32 = 0x0002;
const MOD_NOREPEAT_: u32 = 0x4000;

fn try_register(mods: u32, vk: u32) -> (bool, u32, f64) {
    unsafe {
        let t0 = Instant::now();
        let r = RegisterHotKey(None, 0x6A01, HOT_KEY_MODIFIERS(mods | MOD_NOREPEAT_), vk);
        let le = GetLastError().0;
        let ok = r.is_ok();
        if ok {
            let _ = UnregisterHotKey(None, 0x6A01);
        }
        let held_us = t0.elapsed().as_secs_f64() * 1e6;
        (ok, if ok { 0 } else { le }, held_us)
    }
}

fn name(mods: u32, vk: u32) -> String {
    let mut s = String::new();
    if mods & MOD_CONTROL_ != 0 {
        s += "Ctrl+";
    }
    if mods & MOD_WIN_ != 0 {
        s += "Win+";
    }
    if mods & MOD_ALT_ != 0 {
        s += "Alt+";
    }
    if mods & MOD_SHIFT_ != 0 {
        s += "Shift+";
    }
    s += &match vk {
        0x2C => "PrtSc".to_string(),
        0x7C..=0x87 => format!("F{}", vk - 0x7C + 13),
        _ => ((vk as u8) as char).to_string(),
    };
    s
}

/// 別プロセスで登録を試す（その場で外す）。true = 空いていた（登録できた）
fn probe_other_process(mods: u32, vk: u32) -> (bool, String) {
    let exe = std::env::current_exe().unwrap();
    let o = Command::new(exe).args(["try", &mods.to_string(), &vk.to_string()]).output().unwrap();
    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (s.starts_with("ok"), s)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("try") => {
            let (ok, le, us) = try_register(a[2].parse().unwrap(), a[3].parse().unwrap());
            println!("{} lasterr={le} held_us={us:.0}", if ok { "ok" } else { "fail" });
            return;
        }
        Some("hold") => {
            let mods: u32 = a[2].parse().unwrap();
            let vk: u32 = a[3].parse().unwrap();
            unsafe {
                let r = RegisterHotKey(None, 0x6A02, HOT_KEY_MODIFIERS(mods | MOD_NOREPEAT_), vk);
                println!("{}", if r.is_ok() { "holding" } else { "hold-failed" });
                use std::io::Write;
                std::io::stdout().flush().unwrap();
                std::thread::sleep(Duration::from_millis(a[4].parse().unwrap()));
                let _ = UnregisterHotKey(None, 0x6A02);
            }
            return;
        }
        Some("all") => {}
        _ => {
            eprintln!("usage: g2e-hotkey all <outdir> | try <mods> <vk> | hold <mods> <vk> <ms>");
            return;
        }
    }
    let out = PathBuf::from(&a[2]);
    let f = out.join("g2e-hotkey.tsv");
    let _ = std::fs::remove_file(&f);
    let lg = |l: &str| {
        append_line(&f, l).unwrap();
        println!("{l}");
    };
    lg(&format!("# {}  PrintScreenKeyForSnippingEnabled(HKCU\\Control Panel\\Keyboard)={}", local_now(), read_prtsc()));
    // ---- 1. 登録の可否（windows 直接。登録できたら即座に外す）
    lg("section\tkey\tresult\tlast_error\theld_us(登録から解除まで)");
    let keys: Vec<(u32, u32)> = vec![
        (MOD_WIN_ | MOD_ALT_, b'S' as u32),
        (MOD_WIN_ | MOD_SHIFT_, b'S' as u32),
        (0, 0x2C),                     // PrtSc
        (MOD_WIN_ | MOD_ALT_, b'V' as u32), // キュー貼りの既定キー
        (MOD_WIN_, b'V' as u32),       // 参考：OS のクリップボードの履歴
        (MOD_WIN_, 0x2C),              // 参考：Win+PrtSc（OS の全画面保存）
        (MOD_ALT_, 0x2C),              // 参考：Alt+PrtSc
        (MOD_WIN_ | MOD_ALT_, 0x2C),   // 参考：Win+Alt+PrtSc（ゲームバーの既定）
    ];
    for &(m, vk) in &keys {
        let (ok, le, us) = try_register(m, vk);
        lg(&format!("register(windows)\t{}\t{}\t{}\t{us:.0}", name(m, vk), if ok { "OK" } else { "FAIL" }, le));
    }
    // 登録が残っていないこと：別プロセスから同じ結果になるか
    for &(m, vk) in &keys {
        let (_ok, s) = probe_other_process(m, vk);
        lg(&format!("after-release check(other process)\t{}\t{s}\t\t", name(m, vk)));
    }
    // ---- 2. global-hotkey クレート経由（同じキー。登録できたら即座に外す）
    {
        use global_hotkey::GlobalHotKeyManager;
        use global_hotkey::hotkey::{Code, HotKey, Modifiers};
        let mgr = GlobalHotKeyManager::new().unwrap();
        let ck: Vec<(Option<Modifiers>, Code, &str)> = vec![
            (Some(Modifiers::SUPER | Modifiers::ALT), Code::KeyS, "Win+Alt+S"),
            (Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyS, "Win+Shift+S"),
            (None, Code::PrintScreen, "PrtSc"),
            (Some(Modifiers::SUPER | Modifiers::ALT), Code::KeyV, "Win+Alt+V"),
        ];
        for (m, c, n) in ck {
            let hk = HotKey::new(m, c);
            let t0 = Instant::now();
            let r = mgr.register(hk);
            let ok = r.is_ok();
            if ok {
                let _ = mgr.unregister(hk);
            }
            let us = t0.elapsed().as_secs_f64() * 1e6;
            lg(&format!("register(global-hotkey 0.11)\t{n}\t{}\t{}\t{us:.0}", if ok { "OK" } else { "FAIL" }, r.err().map(|e| e.to_string()).unwrap_or_default()));
        }
    }
    // ---- 3. 割り当ての変更（試験専用キーだけ）
    lg("section\tstep\tresult\t\t");
    let k1 = (MOD_CONTROL_ | MOD_ALT_ | MOD_SHIFT_, 0x7C); // Ctrl+Alt+Shift+F13
    let k2 = (MOD_CONTROL_ | MOD_ALT_ | MOD_SHIFT_, 0x7D); // F14
    let k3 = (MOD_CONTROL_ | MOD_ALT_ | MOD_SHIFT_, 0x7E); // F15
    unsafe {
        let reg = |id: i32, k: (u32, u32)| RegisterHotKey(None, id, HOT_KEY_MODIFIERS(k.0 | MOD_NOREPEAT_), k.1).is_ok();
        let r = reg(1, k1);
        lg(&format!("rebind\tregister K1={}\t{r}\t\t", name(k1.0, k1.1)));
        lg(&format!("rebind\tother process tries K1 (expect fail=held)\t{}\t\t", probe_other_process(k1.0, k1.1).1));
        // 変更：古いキーを外してから新しいキーを登録
        let _ = UnregisterHotKey(None, 1);
        let r = reg(1, k2);
        lg(&format!("rebind\tchange K1->K2={}: unregister K1, register K2\t{r}\t\t", name(k2.0, k2.1)));
        lg(&format!("rebind\tother process tries K1 (expect ok=released)\t{}\t\t", probe_other_process(k1.0, k1.1).1));
        lg(&format!("rebind\tother process tries K2 (expect fail=held)\t{}\t\t", probe_other_process(k2.0, k2.1).1));
        // 失敗と巻き戻し：K3 を別プロセスが保持している間に K2->K3 へ変える
        let exe = std::env::current_exe().unwrap();
        let mut holder = Command::new(exe).args(["hold", &k3.0.to_string(), &k3.1.to_string(), "3000"]).stdout(std::process::Stdio::piped()).spawn().unwrap();
        {
            use std::io::BufRead;
            let mut line = String::new();
            std::io::BufReader::new(holder.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
            lg(&format!("rebind\tanother process holds K3={}\t{}\t\t", name(k3.0, k3.1), line.trim()));
        }
        let _ = UnregisterHotKey(None, 1);
        let r3 = reg(1, k3);
        let le = GetLastError().0;
        lg(&format!("rebind\tchange K2->K3: register K3\t{r3}\tlasterr={le} (1409=ERROR_HOTKEY_ALREADY_REGISTERED)\t"));
        let rb = if !r3 { reg(1, k2) } else { false };
        lg(&format!("rebind\trollback: re-register K2\t{rb}\t\t"));
        lg(&format!("rebind\tother process tries K2 after rollback (expect fail=held)\t{}\t\t", probe_other_process(k2.0, k2.1).1));
        let _ = holder.wait();
        let _ = UnregisterHotKey(None, 1);
        lg(&format!("rebind\tcleanup: other process tries K2 (expect ok)\t{}\t\t", probe_other_process(k2.0, k2.1).1));
    }
    lg(&format!("# end {}", local_now()));
}

fn read_prtsc() -> String {
    let o = Command::new("reg").args(["query", r"HKCU\Control Panel\Keyboard", "/v", "PrintScreenKeyForSnippingEnabled"]).output();
    match o {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).split_whitespace().last().unwrap_or("?").to_string(),
        _ => "(値なし＝OS の既定)".into(),
    }
}
