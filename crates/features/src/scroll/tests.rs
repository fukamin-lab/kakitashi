// SPDX-License-Identifier: Apache-2.0
use super::*;

const W: usize = 195; // partial strip at the right edge
const H: usize = 128;

fn window(y: usize) -> Vec<[u8; 4]> {
    (W * y..W * (y + H))
        .map(|i| {
            let v = (i.wrapping_mul(173).wrapping_add(i * i / 271)) as u8;
            [v, v.wrapping_add(25), v.wrapping_add(90), 255]
        })
        .collect()
}

#[test]
fn exact_bgra_append_and_safe_partial_result() {
    let a = window(0);
    let b = window(46);
    let c = window(111);
    let mut s = Stitcher::new(W, H, a.clone()).unwrap();
    assert_eq!(s.push(&a, a.clone(), &a), Step::Still);
    assert_eq!(s.push(&a, b.clone(), &b), Step::Appended(46));
    assert_eq!(s.push(&b, c.clone(), &[]), Step::Undecided);
    // Failed validation must not replace the reference frame.
    assert_eq!(s.push(&b, c.clone(), &c), Step::Appended(65));
    let changed = vec![[0; 4]; W * H];
    assert_eq!(s.push(&c, changed.clone(), &changed), Step::Undecided);
    let out = s.finish();
    assert_eq!(out.trim, Trim::default());
    assert_eq!(out.width, W);
    assert_eq!(
        out.pixels,
        [&a[..], &b[(H - 46) * W..], &c[(H - 65) * W..]].concat()
    );
}

#[test]
fn repeated_rows_and_unstable_samples_cannot_authorize_a_join() {
    let tile = window(0);
    let periodic = |start: usize| {
        (start..start + W * H)
            .map(|i| tile[i % (W * 16)])
            .collect::<Vec<_>>()
    };
    let a = periodic(0);
    let b = periodic(W * 5);
    let mut s = Stitcher::new(W, H, a.clone()).unwrap();
    assert_eq!(s.push(&a, b.clone(), &b), Step::Undecided);
    assert_eq!(s.finish().pixels, a);

    let a = window(0);
    let b = window(32);
    let mut s = Stitcher::new(W, H, a.clone()).unwrap();
    let changing = b
        .iter()
        .map(|&[b, g, r, a]| [b, g.wrapping_add(100), r, a])
        .collect::<Vec<_>>();
    assert_eq!(s.push(&a, b.clone(), &changing), Step::Undecided);
    assert_eq!(s.finish().pixels, a);
}

#[test]
fn invalid_geometry_and_height_limit() {
    assert!(Stitcher::<u8>::new(usize::MAX, 128, vec![]).is_none());
    assert!(Stitcher::<u8>::new(W, H, vec![0; W * H - 1]).is_none());
    let a = window(0);
    let b = window(50);
    let mut s = Stitcher::new(W, H, a.clone()).unwrap();
    s.result = Some(ResultImage {
        pixels: vec![[0; 4]; W * (MAX_ROWS - 1)],
        width: W,
        trim: Trim::default(),
    });
    assert_eq!(s.push(&a, b.clone(), &b), Step::Limit);
    assert_eq!(s.finish().pixels.len(), W * (MAX_ROWS - 1));
}
