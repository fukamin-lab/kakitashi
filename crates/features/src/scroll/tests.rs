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

fn held(frame: &[[u8; 4]]) -> Still<[u8; 4]> {
    Still::assume(frame.to_vec(), frame.to_vec())
}

#[test]
fn exact_bgra_append_and_safe_partial_result() {
    let a = window(0);
    let b = window(70);
    let c = window(135);
    let mut s = Stitcher::new(W, H, held(&a)).unwrap();
    assert_eq!(s.push(held(&a)), Step::Still);
    assert_eq!(s.push(held(&b)), Step::Appended(70));
    assert_eq!(s.push(Still::assume(c.clone(), vec![])), Step::Undecided);
    // Failed validation must not replace the reference frame or its check.
    assert_eq!(s.push(held(&c)), Step::Appended(65));
    let changed = vec![[0; 4]; W * H];
    assert_eq!(s.push(held(&changed)), Step::Undecided);
    let out = s.finish();
    assert_eq!(out.trim, Trim::default());
    assert_eq!(out.width, W);
    assert_eq!(
        out.pixels,
        [&a[..], &b[(H - 70) * W..], &c[(H - 65) * W..]].concat()
    );
}

#[test]
fn first_join_needs_sixty_rows_of_motion() {
    let a = window(0);
    let mut s = Stitcher::new(W, H, held(&a)).unwrap();
    assert_eq!(s.push(held(&window(46))), Step::Undecided);
    assert_eq!(s.push(held(&window(59))), Step::Undecided);
    assert_eq!(s.push(held(&window(60))), Step::Appended(60));
    // Later joins may be small.
    assert_eq!(s.push(held(&window(64))), Step::Appended(4));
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
    let mut s = Stitcher::new(W, H, held(&a)).unwrap();
    assert_eq!(s.push(held(&b)), Step::Undecided);
    assert_eq!(s.finish().pixels, a);

    let a = window(0);
    let b = window(72);
    let mut s = Stitcher::new(W, H, held(&a)).unwrap();
    let changing = b
        .iter()
        .map(|&[b, g, r, a]| [b, g.wrapping_add(100), r, a])
        .collect::<Vec<_>>();
    assert_eq!(s.push(Still::assume(b.clone(), changing)), Step::Undecided);
    assert_eq!(s.finish().pixels, a);
}

#[test]
fn invalid_geometry_and_height_limit() {
    let none = |w, h, f: Vec<u8>, c: Vec<u8>| Stitcher::new(w, h, Still::assume(f, c)).is_none();
    assert!(none(usize::MAX, 128, vec![], vec![]));
    assert!(none(W, H, vec![0; W * H - 1], vec![0; W * H - 1]));
    assert!(none(W, H, vec![0; W * H], vec![0; W * H - 1]));
    let a = window(0);
    let b = window(50);
    let mut s = Stitcher::new(W, H, held(&a)).unwrap();
    s.result = Some(ResultImage {
        pixels: vec![[0; 4]; W * (MAX_ROWS - 1)],
        width: W,
        trim: Trim::default(),
    });
    assert_eq!(s.push(held(&b)), Step::Limit);
    assert_eq!(s.finish().pixels.len(), W * (MAX_ROWS - 1));
}

/// A small animated patch: 3 of the 4 x 128 row segments stay untouched.
fn animate(frame: &[[u8; 4]], v: u8) -> Vec<[u8; 4]> {
    let mut f = frame.to_vec();
    for y in 10..30 {
        for x in 0..40 {
            f[y * W + x] = [v, v, v, 255];
        }
    }
    f
}

#[test]
fn gate_needs_two_equal_frames_fifty_ms_apart() {
    let mut g = StillGate::new(W, H);
    let a = window(0);
    assert_eq!(g.push(0, a.clone()), Gate::Settling);
    assert!(g.still().is_none());
    assert_eq!(g.push(17, a.clone()), Gate::Settling);
    assert_eq!(g.push(51, a.clone()), Gate::Still);
    assert!(g.still().unwrap().frame == a);
    // A region that changes is animation only once it kept changing for four
    // frames; until then nothing is released.
    for (t, v) in [(68, 9), (85, 200), (102, 50)] {
        assert_eq!(g.push(t, animate(&a, v)), Gate::Settling);
        assert!(g.still().is_none());
    }
    assert_eq!(g.push(119, animate(&a, 120)), Gate::Still);
    let pair = g.still().unwrap();
    assert!(pair.frame == a && pair.check == animate(&a, 120));
    // A frame showing part of the next position is a displacement.
    let mut torn = animate(&a, 7);
    torn[..W * 32].copy_from_slice(&window(40)[..W * 32]);
    assert_eq!(g.push(136, torn), Gate::Moving);
    assert!(g.still().is_none());
    assert_eq!(g.push(153, window(40)), Gate::Moving);
    assert!(g.still().is_none());
    assert_eq!(g.push(194, window(40)), Gate::Settling);
    assert_eq!(g.push(203, window(40)), Gate::Still);
    // Time running backwards, a wrong frame size and a reset all restart.
    assert_eq!(g.push(190, window(40)), Gate::Moving);
    assert_eq!(g.push(250, window(40)), Gate::Still);
    assert_eq!(g.push(260, vec![[0; 4]; 3]), Gate::Moving);
    assert!(g.still().is_none());
    assert_eq!(g.push(270, window(40)), Gate::Settling);
    g.reset();
    assert!(g.still().is_none());
    // One frame held a long time is still only one sample.
    assert_eq!(g.push(1000, window(40)), Gate::Settling);
    assert!(g.still().is_none());
}

#[test]
fn gate_restarts_after_a_one_off_change() {
    let mut g = StillGate::new(W, H);
    let a = window(0);
    let loaded = animate(&a, 33);
    g.push(0, a.clone());
    assert_eq!(g.push(60, a.clone()), Gate::Still);
    // A late image: changes once, then stays.
    assert_eq!(g.push(77, loaded.clone()), Gate::Settling);
    assert_eq!(g.push(94, loaded.clone()), Gate::Settling);
    assert!(g.still().is_none());
    // Quiet for two frames: the hold restarts with the latest frame.
    assert_eq!(g.push(111, loaded.clone()), Gate::Settling);
    assert_eq!(g.push(150, loaded.clone()), Gate::Settling);
    assert_eq!(g.push(161, loaded.clone()), Gate::Still);
    let pair = g.still().unwrap();
    assert!(pair.frame == loaded && pair.check == loaded);
}

#[test]
fn gated_pairs_join_and_confirm_needs_the_same_screen() {
    let mut g = StillGate::new(W, H);
    let a = window(0);
    g.push(0, a.clone());
    g.push(60, a.clone());
    let mut s = Stitcher::new(W, H, g.still().unwrap()).unwrap();
    // A later frame of the same screen may replace the check sample.
    let later = animate(&a, 77);
    assert!(s.confirm(later));
    assert!(!s.confirm(window(30)));
    assert!(!s.confirm(vec![[0; 4]; 5]));
    g.push(100, window(80));
    g.push(160, window(80));
    assert_eq!(s.push(g.still().unwrap()), Step::Appended(80));
}

#[test]
fn locate_reports_position_without_joining() {
    let a = window(0);
    let mut s = Stitcher::new(W, H, held(&a)).unwrap();
    assert_eq!(s.locate(&a), Located::Same);
    // Before the first join, small motions cannot prove the crop either.
    assert_eq!(s.locate(&window(30)), Located::Unknown);
    assert_eq!(s.locate(&window(75)), Located::Below(75));
    assert!(s.result.is_none());
    assert_eq!(s.push(held(&window(70))), Step::Appended(70));
    assert_eq!(s.locate(&window(20)), Located::Above(50));
    assert_eq!(s.locate(&window(100)), Located::Below(30));
    assert_eq!(s.locate(&window(1000)), Located::Unknown);
    assert_eq!(s.locate(&vec![[0; 4]; W * H]), Located::Unknown);
    assert_eq!(s.locate(&[]), Located::Unknown);
    assert_eq!(s.finish().pixels.len(), W * (H + 70));
}

/// Mostly fixed strip on the left; content only in a 20 row band at the
/// right, `shift` rows lower.
fn sparse(shift: usize) -> Vec<[u8; 4]> {
    let tile = window(0);
    (0..W * H)
        .map(|i| {
            let (x, y) = (i % W, i / W);
            match y.checked_sub(shift) {
                _ if x < 131 => tile[i],
                Some(r) if (40..60).contains(&r) => tile[r * W + x],
                _ => [200, 200, 200, 255],
            }
        })
        .collect()
}

#[test]
fn gate_sees_a_one_pixel_creep_either_way() {
    for creep in [4, 6] {
        let mut g = StillGate::new(W, H);
        g.push(0, sparse(5));
        assert_eq!(g.push(60, sparse(5)), Gate::Still);
        // Few rows change: the screen is held, but the change is a motion.
        assert!(super::held(&gray(&sparse(5)), &gray(&sparse(creep)), W, H));
        assert_eq!(g.push(77, sparse(creep)), Gate::Moving);
        assert!(g.still().is_none());
    }
}
