// SPDX-License-Identifier: Apache-2.0
use super::*;

// Synthetic version 1-L, "T1-0". Each row is 21 modules, MSB on the left.
const MODULES: [u32; 21] = [
    0x1fdf7f, 0x105541, 0x17505d, 0x175e5d, 0x17415d, 0x105a41, 0x1fd57f, 0xf00, 0x19ca2f, 0x1172a,
    0xb7e7d, 0x1a94d2, 0x1575c3, 0x15c1, 0x1fcd8e, 0x105329, 0x175677, 0x17432b, 0x174e7c,
    0x1058d5, 0x1fddc7,
];
fn sample(scale: usize, invert: bool) -> Plane {
    let n = 29 * scale;
    let mut pixels = vec![255; n * n];
    for y in 0..21 * scale {
        for x in 0..21 * scale {
            if MODULES[y / scale] & (1 << (20 - x / scale)) != 0 {
                pixels[(y + 4 * scale) * n + x + 4 * scale] = 0;
            }
        }
    }
    if invert {
        for p in &mut pixels {
            *p = 255 - *p;
        }
    }
    Plane {
        bounds: Rect {
            x: 30,
            y: 20,
            w: n as _,
            h: n as _,
        },
        pixels,
    }
}
#[test]
fn sizes_and_polarity_preserve_text_and_location() {
    for scale in [1, 2, 3, 6] {
        for inv in [false, true] {
            let p = sample(scale, inv);
            let crop = Rect {
                x: 30 + 4 * scale as i32,
                y: 20 + 4 * scale as i32,
                w: 21 * scale as i32,
                h: 21 * scale as i32,
            };
            let result = read(&[p], Some(crop), || false).unwrap();
            assert_eq!(result.codes.len(), 1);
            assert!(result.codes[0].data == Payload::Text("T1-0".into()));
            assert!(crop.contains(result.codes[0].center));
        }
    }
}
#[test]
fn keep_distinct_locations_and_filter_by_center() {
    let mut second = sample(4, true);
    second.bounds.x += 200;
    let planes = [second, sample(4, false)];
    let all = read(&planes, None, || false).unwrap();
    assert_eq!(all.codes.len(), 2);
    assert!(all.codes[0].center.0 < all.codes[1].center.0);
    let outside = Rect {
        x: 30,
        y: 20,
        w: 50,
        h: 116,
    };
    assert!(
        read(&planes, Some(outside), || false)
            .unwrap()
            .codes
            .is_empty()
    );
    assert!(read(&planes, None, || true).is_none());
}
#[test]
fn no_false_text_from_noise() {
    let mut seed = 42u32;
    for kind in 0..3 {
        let mut plane = sample(4, false);
        for (i, value) in plane.pixels.iter_mut().enumerate() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *value = match kind {
                0 => 198,
                1 => {
                    if (i % 116) % 8 == 0 || (i / 116) % 8 == 0 {
                        0
                    } else {
                        255
                    }
                }
                _ => (seed >> 24) as u8,
            };
        }
        let r = plane.bounds;
        assert!(read(&[plane], Some(r), || false).unwrap().codes.is_empty());
    }
}
#[test]
fn distinguish_empty_binary_cp932_and_utf8() {
    assert!(payload(&[]) == Payload::Empty);
    assert!(payload(&[0x81]) == Payload::Binary(1));
    assert!(payload(b"a\0b") == Payload::Binary(3));
    assert!(payload(&[0x93, 0xfa, 0x96, 0x7b]) == Payload::Text("日本".into()));
    let s = "二行\n文字";
    assert!(payload(s.as_bytes()) == Payload::Text(s.into()));
}
#[test]
fn limit_browser_targets() {
    for (raw, host) in [
        ("HTTPS://user:pw@例え.テスト:8443/abc?foo", "例え.テスト"),
        ("http://[::1]:80", "[::1]"),
        ("https://a.example@b.example/#@c", "b.example"),
    ] {
        assert_eq!(web_host(raw), Some(host));
    }
    for raw in [
        "file:///C:/",
        "mailto:a@b",
        "javascript:foo",
        "WIFI:S:network;",
        "https:///",
        "http://@",
        "https://a:65536",
        "https://host/p a",
        "https://a/\"",
        "https://a/\n",
        "https://a/\u{202e}",
        "https://a\\@b",
        "https://%41",
        "https://:2/",
        "https://a:",
        "https://..",
    ] {
        assert!(web_host(raw).is_none());
    }
    assert!(web_host(&format!("https://a/{}", "x".repeat(2038))).is_some());
    assert!(web_host(&format!("https://a/{}", "x".repeat(2039))).is_none());
}
