// SPDX-License-Identifier: Apache-2.0
use super::*;
use decode::Code;

fn panel(items: &[&str]) -> Panel {
    let mut panel = Panel::new(Kind::Qr, false);
    panel.finish(Ok(Output::Qr(Results {
        codes: items
            .iter()
            .enumerate()
            .map(|(i, s)| Code {
                center: Point(80 + 90 * i as i32, 120),
                data: Payload::Text(s.to_string()),
            })
            .collect(),
        unreadable: false,
    })));
    panel
}
fn session() -> Session {
    let bounds = Rect {
        x: 0,
        y: 0,
        w: 800,
        h: 600,
    };
    let mut s = Session::new(
        kakitashi_capture::Frame {
            bounds,
            pixels: vec![200; 800 * 600 * 4],
        },
        Brush::default(),
    )
    .unwrap();
    s.down(null_mut(), Point(10, 20), false);
    s.motion(Point(700, 350));
    s.up(Point(700, 350));
    s
}
#[test]
fn modal_panel_never_copies_the_image_and_keeps_annotations() {
    let mut s = session();
    s.command(Command::Select(Tool::Stamp));
    s.down(null_mut(), Point(110, 150), false);
    assert!(s.has_history());
    s.paint();
    let before = s.view.luma(s.bounds).unwrap();
    assert!(matches!(s.command(Command::ReadQr), Action::ReadQr));
    s.reader = Some(panel(&["text", "https://example.org"]));
    s.paint();
    assert!(before != s.view.luma(s.bounds).unwrap());
    assert!(matches!(
        active_capture(
            &mut s,
            Event::Hotkey,
            WindowState {
                visible: true,
                foreground: true,
                ..Default::default()
            }
        ),
        Action::Wait
    ));
    assert!(matches!(
        s.copy_step(false, |_| panic!(), || panic!()),
        Action::Wait
    ));
    assert!(matches!(s.command(Command::Reselect), Action::Wait));
    s.reader = None;
    s.paint();
    assert!(before == s.view.luma(s.bounds).unwrap());
    s.reader = Some(panel(&["text"]));
    assert!(matches!(s.pause(), Action::Refresh));
    assert!(s.reader.is_none() && s.has_history());
    s.resume();
    s.command(Command::Undo);
    s.paint();
    assert!(before != s.view.luma(s.bounds).unwrap());
    s.command(Command::Redo);
    s.paint();
    assert!(before == s.view.luma(s.bounds).unwrap());
}
#[test]
fn panel_actions_depend_on_payload_and_scope() {
    let s = session();
    let buttons = |mut panel: Panel| {
        panel.paint(&s.view, s.bounds, s.region.unwrap());
        panel
            .buttons
            .into_iter()
            .map(|(_, b)| b)
            .collect::<Vec<_>>()
    };
    let mut no_results = panel(&[]);
    no_results.whole = true;
    assert!(buttons(no_results) == [Button::Close]);
    assert!(buttons(panel(&[])) == [Button::Whole, Button::Close]);
    assert!(buttons(panel(&["file:///a"])) == [Button::Copy(0), Button::Close]);
    assert!(
        buttons(panel(&["https://example.org", "text"]))
            == [
                Button::Copy(0),
                Button::Open(0),
                Button::Copy(1),
                Button::All,
                Button::Close
            ]
    );
    let p = panel(&["a", "b", "c", "d", "e", "f"]);
    assert_eq!(p.joined().unwrap(), "a\nb\nc\nd\ne\nf");
    assert!(!buttons(p).contains(&Button::Copy(5)));
    let mut p = panel(&[""]);
    p.results.as_mut().unwrap().codes[0].data = Payload::Binary(3);
    assert!(buttons(p) == [Button::Close]);
}
#[test]
fn timeout_and_closed_receivers_discard_late_results() {
    let (tx, rx) = mpsc::sync_channel(1);
    let mut p = Panel::new(Kind::Qr, false);
    p.job = Some(Job {
        rx,
        slot: Arc::default(),
    });
    p.started -= LIMIT;
    assert!(matches!(
        p.poll(),
        Some(Event::QrFinished {
            status: Status::Timeout,
            ..
        })
    ));
    assert!(tx.send(Ok(Output::Text("late".into()))).is_err());
    assert!(p.results.is_none());
}
#[test]
fn require_a_fresh_click_for_external_actions() {
    let mut p = panel(&["https://example.org"]);
    let inside = Point(30, 30);
    p.buttons.push((
        Rect {
            x: 20,
            y: 20,
            w: 100,
            h: 32,
        },
        Button::Open(0),
    ));
    let mut msg = MSG {
        message: WM_LBUTTONUP,
        ..Default::default()
    };
    assert!(p.input(&msg, inside).is_none());
    msg.message = WM_LBUTTONDOWN;
    assert!(p.input(&msg, inside).is_none());
    msg.message = WM_LBUTTONUP;
    assert!(p.input(&msg, Point(0, 0)).is_none());
    msg.message = WM_LBUTTONDOWN;
    p.input(&msg, inside);
    msg.message = WM_LBUTTONUP;
    assert!(p.input(&msg, inside) == Some(Button::Open(0)));
    msg.message = WM_KEYDOWN;
    for key in [VK_C, VK_RETURN, VK_0, VK_ESCAPE] {
        msg.wParam = key as usize;
        msg.lParam = 1 << 30;
        assert!(p.input(&msg, inside).is_none());
        msg.lParam = 0;
        assert!(p.input(&msg, inside) == (key == VK_ESCAPE).then_some(Button::Close));
    }
}
#[test]
fn frozen_crop_excludes_annotations_and_clips_margin() {
    let mut s = session();
    s.command(Command::Select(Tool::Stamp));
    s.down(null_mut(), Point(110, 150), false);
    s.paint();
    let crops = planes(&s, s.region).unwrap();
    assert_eq!(crops.len(), 1);
    assert_eq!(
        crops[0].bounds,
        Rect {
            x: 0,
            y: 0,
            w: 732,
            h: 382
        }
    );
    assert!(crops[0].pixels.iter().all(|&p| p == 200));
}

#[test]
fn ocr_is_modal_and_actions_require_explicit_clicks() {
    let mut s = session();
    assert!(matches!(s.command(Command::ReadOcr), Action::ReadOcr));
    for (value, whole, expected) in [
        (
            "",
            false,
            vec![Button::Whole, Button::Reread, Button::Close],
        ),
        ("", true, vec![Button::Reread, Button::Close]),
        (
            "file:///c:/example",
            false,
            vec![Button::Copy(0), Button::Reread, Button::Close],
        ),
        (
            "a\r\nhttps://example.org",
            false,
            vec![Button::Copy(0), Button::Reread, Button::Close],
        ),
        (
            "https://example.org",
            false,
            vec![
                Button::Copy(0),
                Button::Open(0),
                Button::Reread,
                Button::Close,
            ],
        ),
    ] {
        let mut p = Panel::new(Kind::Ocr, whole);
        p.finish(Ok(Output::Text(value.into())));
        p.paint(&s.view, s.bounds, s.region.unwrap());
        assert!(p.buttons.iter().map(|(_, b)| *b).eq(expected));
        for key in [VK_C, VK_RETURN, VK_6, VK_ESCAPE] {
            let msg = MSG {
                message: WM_KEYDOWN,
                wParam: key as usize,
                ..Default::default()
            };
            assert!(p.input(&msg, Point(0, 0)) == (key == VK_ESCAPE).then_some(Button::Close));
        }
    }
    s.command(Command::Select(Tool::Stamp));
    s.down(null_mut(), Point(180, 160), false);
    let mut p = Panel::new(Kind::Ocr, false);
    p.finish(Ok(Output::Text("secret".into())));
    s.reader = Some(p);
    assert!(matches!(
        s.copy_step(false, |_| panic!(), || panic!()),
        Action::Wait
    ));
    assert!(matches!(s.pause(), Action::Refresh));
    assert!(s.reader.is_none() && s.has_history());
}
#[test]
fn ocr_uses_exact_crop_and_ignores_undone_masks() {
    let mut s = session();
    let before = text::plane(&s, false).unwrap();
    assert_eq!(Some(before.bounds), s.region);
    s.command(Command::Select(Tool::Mosaic));
    s.down(null_mut(), Point(180, 160), false);
    s.motion(Point(300, 240));
    s.up(Point(300, 240));
    assert_eq!(s.masks().count(), 1);
    s.command(Command::Undo);
    assert_eq!(s.masks().count(), 0);
    assert_eq!(text::plane(&s, false).unwrap().pixels, before.pixels);
}
#[test]
fn ocr_failure_never_publishes_partial_text() {
    for reason in [
        Status::Language,
        Status::Timeout,
        Status::Error,
        Status::Busy,
    ] {
        let mut p = Panel::new(Kind::Ocr, false);
        assert!(matches!(p.finish(Err(reason)),Event::OcrFinished{status,..} if status==reason));
        assert!(!p.message.is_empty() && p.text(0).is_none() && p.copy.is_none());
    }
    let mut p = Panel::new(Kind::Ocr, false);
    let (tx, rx) = mpsc::sync_channel(1);
    p.job = Some(Job {
        rx,
        slot: Arc::default(),
    });
    drop(tx);
    assert!(matches!(
        p.poll(),
        Some(Event::OcrFinished {
            status: Status::Error,
            ..
        })
    ));
}

// Requires a release build in the same target directory. No desktop pixels,
// clipboard writes, account settings, shell navigation or resident launches.
#[test]
#[ignore = "Windows OCR language installed and cargo build --release -p kakitashi"]
fn release_ocr_roundtrip_on_synthetic_surfaces() {
    exercise_sessions(true);
}

#[test]
#[ignore = "matched memory control for the release OCR test"]
fn release_baseline_without_recognition() {
    exercise_sessions(false);
}

fn exercise_sessions(recognize: bool) {
    use kakitashi_platform::gfx::Font;
    let mut worst = Duration::ZERO;
    let mut samples = 0;
    for i in 0..10 {
        let mut s = session();
        let r = s.region.unwrap();
        let (bg, fg) = if i % 2 == 0 {
            (0xffffff, 0)
        } else {
            (0, 0xffffff)
        };
        s.source.fill(r, bg);
        s.source.label(
            Point(60, 80),
            &Font::new(if i % 2 == 0 { 32 } else { 40 }),
            fg,
            "ABC 12345",
        );
        s.command(Command::Select(Tool::Mosaic));
        s.down(null_mut(), Point(40, 60), false);
        s.motion(Point(460, 145));
        s.up(Point(460, 145));
        assert_eq!(s.masks().count(), 1);
        if i % 4 < 2 {
            s.command(Command::Undo);
        }
        let masked = s.masks().count() > 0;
        if recognize {
            let mut p = Panel::new(Kind::Ocr, false);
            let start = Instant::now();
            p.job = Some(Job::launch(&s, &mut p, null_mut()).unwrap());
            s.reader = Some(p);
            s.paint();
            worst = worst.max(start.elapsed());
            loop {
                let start = Instant::now();
                let event = s.reader.as_mut().unwrap().poll();
                s.paint();
                worst = worst.max(start.elapsed());
                samples += 1;
                if let Some(event) = event {
                    let expected = if masked { Status::Empty } else { Status::Found };
                    assert!(
                        matches!(event,Event::OcrFinished{status,..} if status==expected),
                        "{event:?}"
                    );
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            s.reader = None;
        } else {
            s.paint();
            std::thread::sleep(Duration::from_millis(300));
        }
        if masked {
            s.command(Command::Undo);
        }
        s.command(Command::Select(Tool::Stamp));
        s.down(null_mut(), Point(180, 160), false);
        s.paint();
        // Compose the annotated crop and prepare the real clipboard formats.
        // Replace only publication so the test leaves the desktop untouched.
        assert!(s.has_history());
        assert!(matches!(
            s.copy_step(false, |_| Attempt::Done, || panic!()),
            Action::Copied
        ));
        drop(s);
        std::thread::sleep(Duration::from_millis(100));
        println!("idle {}", i + 1);
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_secs(5));
    println!("idle settled");
    std::thread::sleep(Duration::from_millis(200));
    println!("10 sessions, {samples} UI samples, worst {worst:?}");
    assert!(worst <= Duration::from_millis(50));
}

#[test]
fn pick_is_a_preview_with_pixel_nudging_and_no_mark() {
    let mut s = session();
    let p = Point(160, 180);
    s.source.fill(
        Rect {
            x: p.0,
            y: p.1,
            w: 1,
            h: 1,
        },
        0x30241b,
    );
    s.aiming = Some(p);
    assert!(matches!(s.down(null_mut(), p, false), Action::Refresh));
    s.paint();
    let panel = s.reader.as_mut().unwrap();
    assert_eq!(panel.text(0), Some("#1B2430"));
    assert_eq!(panel.text(1), Some("rgb(27, 36, 48)"));
    assert!(panel.copy.is_none());
    let msg = MSG {
        message: WM_KEYDOWN,
        wParam: VK_RIGHT as _,
        ..Default::default()
    };
    assert!(panel.adjust(&msg, p, &s.source));
    assert_ne!(panel.text(0), Some("#1B2430"));
    assert!(!s.has_history());
    s.reader = None;
    s.aiming = Some(p);
    assert!(matches!(s.escape(false, false), Action::Refresh));
    assert!(matches!(
        s.escape(false, false),
        Action::Cancel(End::Escape)
    ));
}

#[test]
fn standalone_picker_returns_to_selection_or_editor() {
    let mut s = session();
    assert!(matches!(s.command(Command::Pick), Action::Refresh));
    assert!(s.aiming.is_some());
    s.escape(false, false);
    assert!(matches!(s.command(Command::Reselect), Action::Reselect));
    s.command(Command::Pick);
    s.down(null_mut(), Point(120, 120), false);
    s.paint();
    assert!(s.reader.is_some() && s.region.is_none());
    s.reader = None;
    assert!(matches!(
        s.down(null_mut(), Point(30, 40), false),
        Action::Grab
    ));
}

#[test]
fn simulated_pixels_on_real_monitor_geometry() {
    use crate::loupe::{hover, intersection, monitor_at};
    use windows_sys::Win32::UI::HiDpi::*;
    // Only geometry and DPI come from the desktop. No screen DC is read.
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let bounds = Rect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        };
        let v = kakitashi_platform::gfx::Surface::new(bounds.w, bounds.h).unwrap();
        let source = kakitashi_platform::gfx::Surface::new(bounds.w, bounds.h).unwrap();
        for screen in monitors(bounds).unwrap() {
            let dpi = monitor_at(bounds, Point(screen.x, screen.y)).unwrap().1;
            println!("monitor {screen:?} dpi={dpi}");
            for x in [screen.x, screen.x + screen.w - 1] {
                for y in [screen.y, screen.y + screen.h - 1] {
                    let p = Point(x, y);
                    source.fill(Rect { x, y, w: 1, h: 1 }, 0x30241b);
                    let lens = hover(&v, &source, bounds, p).unwrap();
                    let mut panel = Panel::picked(&source, p).unwrap();
                    assert_eq!(panel.text(0), Some("#1B2430"));
                    let area = panel.inspect(&v, &source, bounds).unwrap()[0];
                    for r in [lens, area] {
                        assert!(!r.contains(p));
                        assert_eq!(intersection(r, screen), Some(r));
                    }
                }
            }
        }
        SetThreadDpiAwarenessContext(old);
    }
}

#[test]
fn ruler_does_not_bake_the_line_or_publish_on_release() {
    let mut s = session();
    let before = s.source.pixels();
    s.command(Command::Ruler);
    assert!(matches!(
        s.down(null_mut(), Point(80, 140), false),
        Action::Grab
    ));
    s.aim(Point(83, 144), false);
    s.paint();
    s.measured(Point(83, 144), false);
    s.paint();
    let panel = s.reader.as_mut().unwrap();
    assert_eq!(panel.text(0), Some("3 × 4 px、長さ 5.0 px、53.1°"));
    assert!(panel.copy.is_none() && panel.text(1).is_none());
    assert!(panel.adjust(
        &MSG {
            message: WM_KEYDOWN,
            wParam: VK_RIGHT as _,
            ..Default::default()
        },
        Point(0, 0),
        &s.source
    ));
    assert_eq!(panel.text(0), Some("4 × 4 px、長さ 5.7 px、45.0°"));
    assert!(!s.has_history() && s.source.pixels() == before);
}

#[test]
fn history_only_receives_a_finished_image_on_success() {
    let mut s = session();
    assert!(matches!(
        s.copy_step(false, |_| Attempt::Done, || false),
        Action::Copied
    ));
    assert!(s.baked.is_none());
    s.save_image = true;
    assert!(matches!(
        s.copy_step(false, Attempt::Busy, || false),
        Action::CopyFailed(_)
    ));
    assert!(s.baked.is_none());
    s.resume();
    assert!(matches!(
        s.copy_step(false, |_| Attempt::Done, || false),
        Action::Copied
    ));
    assert!(s.baked.unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn history_png_bakes_mosaic_and_never_includes_the_raw_crop() {
    use kakitashi_platform::image::Image;
    let mut s = session();
    s.save_image = true;
    let r = s.region.unwrap();
    s.source.fill(
        Rect {
            x: 160,
            y: 170,
            w: 2,
            h: 2,
        },
        0,
    );
    let (x, y) = (160 - r.x, 170 - r.y);
    let i = ((y * r.w + x) * 4) as usize;
    s.command(Command::Select(Tool::Mosaic));
    s.down(null_mut(), Point(140, 140), false);
    s.motion(Point(320, 310));
    s.up(Point(320, 310));
    assert!(matches!(
        s.copy_step(false, |_| Attempt::Done, || panic!()),
        Action::Copied
    ));
    let result = Image::decode(&s.baked.unwrap()).unwrap();
    assert_eq!((result.w, result.h), (r.w, r.h));
    assert_ne!(&result.pixels[i..i + 3], &[0, 0, 0]);
    assert_eq!(s.source.rgb(Point(160, 170)), Some([0, 0, 0]));
}

#[test]
fn pp_progress_paint_on_synthetic_capture() {
    let s = session();
    let mut p = Panel::new(Kind::Ocr, false);
    p.finish(Ok(Output::Text("日本語と英数字 ABC 01234\r\n".repeat(60))));
    p.paint(&s.view, s.bounds, s.region.unwrap()); // standard result is already visible
    p.pp.running = true;
    let mut worst = Duration::ZERO;
    for done in (0..=60).step_by(6) {
        p.pp.shown = pp::Stage::Reading(done, 60);
        let t = Instant::now();
        p.paint(&s.view, s.bounds, s.region.unwrap());
        worst = worst.max(t.elapsed());
        assert!(p.buttons.iter().any(|(_, b)| *b == Button::Stop));
        assert!(p.buttons.iter().any(|(_, b)| *b == Button::Copy(0)));
    }
    println!("worst progress redraw {worst:?}");
}
