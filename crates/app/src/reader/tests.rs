// SPDX-License-Identifier: Apache-2.0
use super::*;
use decode::Code;

fn panel(items: &[&str]) -> Panel {
    let mut panel = Panel::new(false);
    panel.finish(Ok(Results {
        codes: items
            .iter()
            .enumerate()
            .map(|(i, s)| Code {
                center: Point(80 + 90 * i as i32, 120),
                data: Payload::Text(s.to_string()),
            })
            .collect(),
        unreadable: false,
    }));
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
    let mut p = Panel::new(false);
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
    assert!(tx.send(panel(&["late"]).results).is_err());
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
