// SPDX-License-Identifier: Apache-2.0
use super::{Button, Panel, Payload, Point, Rect, decode, web_host};
use crate::{
    loupe::{intersection, monitor_for, px},
    selection::expand,
};
use kakitashi_platform::gfx::{Font, Surface};

const INK: u32 = 0xffffff;
const BASE: u32 = 0x30241b;
const BORDER: u32 = 0x907c6b;
const SEPARATOR: u32 = 0x57473a;
const ACCENT: u32 = 0xd66f2f;
const MAX_ITEMS: usize = 5;

fn wrap(text: &str, width: i32, limit: usize, measure: impl Fn(&str) -> i32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let visible = if decode::invisible(c) { '�' } else { c };
        if c != '\n' {
            line.push(visible);
            if measure(&line) <= width || line.len() == visible.len_utf8() {
                continue;
            }
            line.pop();
        }
        lines.push(std::mem::take(&mut line));
        if lines.len() == limit {
            let rest = chars.count() + usize::from(c != '\n');
            if rest > 0 {
                lines.push(format!("ほか {rest} 文字"));
            }
            return lines;
        }
        if c != '\n' {
            line.push(visible);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

struct Layout {
    width: i32,
    height: i32,
    dpi: i32,
    labels: Vec<(Point, String)>,
    notice_divider: Option<Rect>,
    buttons: Vec<(Rect, Button, &'static str)>,
}
impl Layout {
    fn new(dpi: i32) -> Self {
        Self {
            width: px(480, dpi),
            height: px(16, dpi),
            dpi,
            labels: vec![],
            notice_divider: None,
            buttons: vec![],
        }
    }
    fn lines(&mut self, lines: Vec<String>) {
        for line in lines {
            self.labels
                .push((Point(px(16, self.dpi), self.height), line));
            self.height += px(20, self.dpi);
        }
    }
    fn row(&mut self, items: &[(Button, &'static str)], measure: &impl Fn(&str) -> i32) {
        let d = |n| px(n, self.dpi);
        let mut x = d(16);
        self.height += d(8);
        for &(button, label) in items {
            let w = measure(label) + d(24);
            if x + w > self.width - d(16) && x > d(16) {
                x = d(16);
                self.height += d(40);
            }
            self.buttons.push((
                Rect {
                    x,
                    y: self.height,
                    w,
                    h: d(32),
                },
                button,
                label,
            ));
            x += w + d(8);
        }
        self.height += d(32);
    }
    fn actions(
        &mut self,
        panel: &Panel,
        i: usize,
        s: &str,
        width: i32,
        measure: &impl Fn(&str) -> i32,
    ) {
        let mut actions = vec![(Button::Copy(i), "文字をコピー")];
        if let Some(host) = web_host(s) {
            self.lines(wrap(&format!("開く先：{host}"), width, usize::MAX, measure));
            actions.push((Button::Open(i), "ブラウザーで開く"));
        }
        if panel.copy.is_none() {
            self.row(&actions, measure);
        }
    }
    fn build(panel: &Panel, dpi: i32, measure: impl Fn(&str) -> i32, single: bool) -> Self {
        let mut layout = Self::new(dpi);
        let width = layout.width - 2 * px(16, dpi);
        if panel.kind == super::Kind::Ocr {
            let waiting = panel.pp.running;
            let active = panel.pp.active;
            let mut footer = vec![];
            let standard_busy = panel.job.is_some() && !waiting;
            let title = if waiting {
                "文字の読み取り（標準）".into()
            } else if standard_busy {
                "文字の読み取り（標準）　読み取り中…".into()
            } else {
                let engine = if active {
                    "コード・文章向け"
                } else {
                    "標準"
                };
                let suffix = panel
                    .text(0)
                    .map(|t| format!("　{} 行", t.lines().count()))
                    .unwrap_or_default();
                format!("文字の読み取り（{engine}）{suffix}")
            };
            layout.lines(vec![title]);
            layout.lines(wrap(panel.message, width, usize::MAX, &measure));
            if waiting {
                let line = match panel.pp.shown {
                    super::pp::Stage::Preparing => "準備しています".into(),
                    super::pp::Stage::Detecting => "文字の場所を探しています".into(),
                    super::pp::Stage::Reading(done, total) => format!("{done} / {total} か所"),
                };
                layout.lines(vec![format!("コード・文章向けに読み直し中　{line}")]);
                layout.lines(vec!["別のアプリに移ると読み取りを中止します。".into()]);
            }
            if let Some(text) = panel.text(0) {
                if waiting {
                    // Bound the preview cost even for an 8 MiB standard result.
                    // Copy still refers to the complete unmodified string.
                    let mut lines = Vec::new();
                    let mut input = text.chars().take(256).collect::<String>();
                    if input.len() < text.len() {
                        input.push('…');
                    }
                    for raw in input.lines() {
                        let visible: String = raw
                            .chars()
                            .map(|c| if decode::invisible(c) { '�' } else { c })
                            .collect();
                        if measure(&visible) <= width {
                            lines.push(visible);
                        } else {
                            lines.extend(wrap(&visible, width, 4, &measure));
                        }
                        if lines.len() >= 4 {
                            lines.truncate(4);
                            lines.push("…".into());
                            break;
                        }
                    }
                    layout.lines(lines);
                } else {
                    layout.lines(wrap(
                        &text.replace("\r\n", "\n"),
                        width,
                        if single { 4 } else { 12 },
                        &measure,
                    ));
                }
                if waiting {
                    footer.push((Button::Copy(0), "標準の結果をコピー"));
                } else {
                    // T4: center a rule in the gap, separate from the recognized text.
                    let gap = px(12, dpi);
                    let thickness = px(1, dpi);
                    layout.notice_divider = Some(Rect {
                        x: px(16, dpi),
                        y: layout.height + (gap - thickness) / 2,
                        w: width,
                        h: thickness,
                    });
                    layout.height += gap;
                    layout.lines(wrap(
                        "読み違いがあります。使う前に確かめてください。",
                        width,
                        usize::MAX,
                        &measure,
                    ));
                    if active {
                        layout.lines(wrap(
                            "行頭の字下げは再現しません。「ー」が「-」になることがあります。",
                            width,
                            usize::MAX,
                            &measure,
                        ));
                    }
                    layout.actions(panel, 0, text, width, &measure);
                }
            } else if !waiting && !panel.whole && panel.recognized.as_deref() == Some("") {
                footer.push((Button::Whole, "この画面全体から読む"));
            }
            if waiting {
                footer.push((Button::Stop, "中止"));
            } else {
                if panel.copy.is_some() {
                    layout.lines(vec!["コピー待機中…".into()]);
                } else if panel.pp.result.is_some() {
                    footer.push((
                        Button::Switch,
                        if active {
                            "標準の結果を見る"
                        } else {
                            "コード・文章向けの結果を見る"
                        },
                    ));
                } else if !standard_busy && !panel.pp.disabled {
                    layout.lines(wrap("メニューやボタンは標準が得意。読み直しは数秒〜数十秒、4K では1分以上かかることがあります。",width,usize::MAX,&measure));
                    footer.push((Button::Reread, "コード・文章向けに読み直す"));
                }
                footer.push((Button::Close, "閉じる"));
            }
            layout.row(&footer, &measure);
            layout.height += px(16, dpi);
            return layout;
        }
        let codes = panel
            .results
            .as_ref()
            .map_or(&[][..], |r| r.codes.as_slice());
        let count = codes.len();
        let shown = count.min(MAX_ITEMS);
        let heading = match count {
            0 if panel.job.is_some() => "QR コード　読み取り中…".into(),
            0 => "QR コード".into(),
            1 => "QR コード　1 件".into(),
            _ if count > shown => format!("QR コード　{count} 件（ほか {} 件）", count - shown),
            _ => format!("QR コード　{count} 件"),
        };
        layout.lines(vec![heading]);
        if !panel.message.is_empty() {
            layout.lines(wrap(panel.message, width, usize::MAX, &measure));
        }
        let mut footer = Vec::new();
        if !panel.whole && panel.results.is_some() && count == 0 {
            footer.push((Button::Whole, "画面全体から探す"));
        }
        let first = if single { panel.first } else { 0 };
        for (i, code) in codes
            .iter()
            .enumerate()
            .take(shown)
            .skip(first)
            .take(if single { 1 } else { shown })
        {
            layout.height += px(8, dpi);
            let prefix = if count > 1 {
                format!("{}. ", i + 1)
            } else {
                String::new()
            };
            let value = match &code.data {
                Payload::Text(s) => format!("{prefix}{s}"),
                Payload::Binary(n) => format!("{prefix}文字として表示できないデータ（{n} バイト）"),
                Payload::Empty => format!("{prefix}空の QR コードです。"),
            };
            layout.lines(wrap(&value, width, 6, &measure));
            if let Payload::Text(s) = &code.data {
                layout.actions(panel, i, s, width, &measure);
            }
        }
        if panel.copy.is_some() {
            layout.lines(vec!["コピー待機中…".into()]);
        } else {
            if single && first > 0 {
                footer.push((Button::Prev, "前へ"));
            }
            if single && first + 1 < shown {
                footer.push((Button::Next, "次へ"));
            }
            if count > 1 && codes.iter().any(|c| matches!(c.data, Payload::Text(_))) {
                footer.push((Button::All, "すべてコピー"));
            }
        }
        footer.push((Button::Close, "閉じる"));
        layout.row(&footer, &measure);
        layout.height += px(16, dpi);
        layout
    }
}

pub(super) fn anchor(screen: Rect, r: Rect, w: i32, h: i32, gap: i32) -> Rect {
    let right = screen.x + screen.w;
    let bottom = screen.y + screen.h;
    let x = r.x + (r.w - w) / 2;
    let y = r.y + (r.h - h) / 2;
    let (x, y) = if r.y + r.h + gap + h <= bottom {
        (x, r.y + r.h + gap)
    } else if r.y - gap - h >= screen.y {
        (x, r.y - gap - h)
    } else if r.x + r.w + gap + w <= right {
        (r.x + r.w + gap, y)
    } else if r.x - gap - w >= screen.x {
        (r.x - gap - w, y)
    } else {
        (x, r.y + r.h - gap - h)
    };
    Rect {
        x: x.clamp(screen.x, (right - w).max(screen.x)),
        y: y.clamp(screen.y, (bottom - h).max(screen.y)),
        w,
        h,
    }
}

impl Panel {
    pub(crate) fn paint(&mut self, v: &Surface, bounds: Rect, region: Rect) -> Vec<Rect> {
        let full = Rect {
            x: 0,
            y: 0,
            ..bounds
        };
        let (monitor, mut dpi) = monitor_for(bounds, region).unwrap_or((full, 96));
        let screen = intersection(monitor, full).unwrap_or(full);
        let (layout, font) = loop {
            let font = Font::new(px(14, dpi));
            let measure = |s: &str| v.measure(&font, s).0;
            let mut layout = Layout::build(self, dpi, measure, false);
            if layout.height > screen.h || self.first > 0 {
                layout = Layout::build(self, dpi, measure, true);
            }
            if dpi <= 12 || (layout.width <= screen.w && layout.height <= screen.h) {
                break (layout, font);
            }
            dpi = dpi * 7 / 8;
        };
        let d = |n| px(n, dpi);
        let area = anchor(screen, region, layout.width, layout.height, d(8));
        let mut damage = vec![area];
        let centered = |r: Rect, text: &str| {
            let Point(w, h) = v.measure(&font, text);
            v.label(
                Point(r.x + (r.w - w) / 2, r.y + (r.h - h) / 2),
                &font,
                INK,
                text,
            );
        };
        if let Some(results) = &self.results
            && results.codes.len() > 1
        {
            for (i, code) in results.codes.iter().take(MAX_ITEMS).enumerate() {
                let size = d(24);
                let Point(x, y) = code.center;
                let badge = Rect {
                    x: (x - size / 2).clamp(0, (bounds.w - size).max(0)),
                    y: (y - size / 2).clamp(0, (bounds.h - size).max(0)),
                    w: size,
                    h: size,
                };
                v.fill(badge, INK);
                v.fill(expand(badge, -d(1)), ACCENT);
                centered(badge, &(i + 1).to_string());
                damage.push(badge);
            }
        }
        v.fill(area, BORDER);
        v.fill(expand(area, -d(1)), BASE);
        if let Some(mut rule) = layout.notice_divider {
            rule.x += area.x;
            rule.y += area.y;
            v.fill(rule, SEPARATOR);
        }
        for (p, line) in layout.labels {
            v.label(p.offset(area.x, area.y), &font, INK, &line);
        }
        self.buttons.clear();
        for (mut r, b, label) in layout.buttons {
            r.x += area.x;
            r.y += area.y;
            v.fill(r, BORDER);
            v.fill(
                expand(r, -d(1)),
                if matches!(b, Button::Copy(_)) {
                    ACCENT
                } else {
                    BASE
                },
            );
            centered(r, label);
            self.buttons.push((r, b));
        }
        damage
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_preview_counts_unicode_and_marks_direction_controls() {
        let text = format!("{}\u{202e}あい", "あ".repeat(17));
        let preview = wrap(&text, 3, 6, |s| s.chars().count() as i32);
        assert_eq!(preview.len(), 7);
        assert_eq!(preview[5], "ああ�");
        assert_eq!(preview[6], "ほか 2 文字");
    }

    #[test]
    fn ocr_preview_does_not_truncate_copy_or_hide_the_destination() {
        let mut panel = Panel::new(super::super::Kind::Ocr, false);
        let body = ["例"; 15].join("\r\n");
        panel.recognized = Some(body.clone());
        let layout = Layout::build(&panel, 96, |s| s.chars().count() as i32 * 14, false);
        assert_eq!(layout.labels.iter().filter(|(_, s)| s == "例").count(), 12);
        assert!(layout.labels.iter().any(|(_, s)| s.starts_with("ほか ")));
        assert_eq!(panel.text(0), Some(body.as_str()));
        panel.recognized = Some("https://example.org/".into());
        let layout = Layout::build(&panel, 96, |s| s.chars().count() as i32 * 14, false);
        assert!(
            layout
                .labels
                .iter()
                .any(|(_, s)| s == "開く先：example.org")
        );
    }
}

#[cfg(test)]
mod pp_tests {
    use super::super::{Kind, Output, Status, pp};
    use super::*;
    fn buttons(panel: &Panel, dpi: i32) -> Vec<Button> {
        let m = |s: &str| s.chars().count() as i32 * px(14, dpi);
        let layout = Layout::build(panel, dpi, m, false);
        for (r, _, label) in &layout.buttons {
            assert!(r.w >= m(label) && r.x + r.w <= layout.width && r.y + r.h <= layout.height);
        }
        for (p, line) in &layout.labels {
            assert!(p.0 + m(line) <= layout.width, "{line}");
        }
        layout.buttons.into_iter().map(|(_, b, _)| b).collect()
    }
    #[test]
    fn explicit_only_and_always_starts_standard() {
        for result in [
            Err(Status::Language),
            Err(Status::Timeout),
            Err(Status::Error),
            Ok(Output::Text(String::new())),
        ] {
            let mut p = Panel::new(Kind::Ocr, false);
            p.finish(result);
            assert!(buttons(&p, 96).contains(&Button::Reread));
            assert!(!p.pp.running && !p.pp.active && p.job.is_none());
        }
        let mut p = Panel::new(Kind::Ocr, false);
        p.finish(Err(Status::Busy));
        assert!(!buttons(&p, 96).contains(&Button::Reread));
    }
    #[test]
    fn failures_leave_the_standard_result_and_copy_target() {
        for dpi in [96, 120] {
            for reason in [
                Status::Empty,
                Status::Cancelled,
                Status::Error,
                Status::Timeout,
                Status::TooLarge,
                Status::Pack,
                Status::Busy,
            ] {
                let mut p = Panel::new(Kind::Ocr, false);
                p.finish(Ok(Output::Text("標準".into())));
                p.pp.running = true;
                p.pp.shown = pp::Stage::Reading(12, 60);
                assert_eq!(buttons(&p, dpi), vec![Button::Copy(0), Button::Stop]);
                let msg = super::super::MSG {
                    message: super::super::WM_KEYDOWN,
                    wParam: super::super::VK_ESCAPE as usize,
                    ..Default::default()
                };
                assert_eq!(p.input(&msg, Point(0, 0)), Some(Button::Stop));
                p.finish(Err(reason));
                assert_eq!(p.input(&msg, Point(0, 0)), Some(Button::Close));
                assert_eq!(p.text(0), Some("標準"));
                let b = buttons(&p, dpi);
                assert!(b.contains(&Button::Copy(0)));
                assert_eq!(
                    b.contains(&Button::Reread),
                    !matches!(reason, Status::Empty | Status::Pack | Status::TooLarge)
                );
            }
        }
    }
    #[test]
    fn notice_divider_follows_the_visible_ocr_result_without_changing_copy() {
        let standard = "標準\r\n----------------";
        let pp_text = "コード\n  a-b\n最終行";
        for dpi in [96, 120, 192] {
            let layout =
                |p: &Panel| Layout::build(p, dpi, |s| s.chars().count() as i32 * px(14, dpi), true);
            let mut p = Panel::new(Kind::Ocr, false);
            assert!(layout(&p).notice_divider.is_none());
            p.finish(Ok(Output::Text(standard.into())));
            let check = |p: &Panel, expected: &str| {
                let l = layout(p);
                let rule = l.notice_divider.unwrap();
                let warning = l
                    .labels
                    .iter()
                    .position(|(_, s)| s.starts_with("読み違い"))
                    .unwrap();
                let (last, line) = &l.labels[warning - 1];
                assert_eq!(line, expected.lines().last().unwrap());
                let bottom = last.1 + px(20, dpi);
                let top = l.labels[warning].0.1;
                assert_eq!(top - bottom, px(12, dpi));
                assert!(bottom < rule.y && rule.y + rule.h < top);
                assert_eq!(rule.h, px(1, dpi));
                assert_eq!((rule.x, rule.w), (last.0, l.width - 2 * last.0));
                assert_eq!(p.text(0), Some(expected));
            };
            check(&p, standard);
            p.pp.running = true;
            assert!(layout(&p).notice_divider.is_none());
            p.finish(Ok(Output::Text(pp_text.into())));
            for expected in [pp_text, standard, pp_text] {
                check(&p, expected);
                p.switch_result();
            }
        }
    }
    #[test]
    fn switch_changes_text_and_open_target_together() {
        let mut p = Panel::new(Kind::Ocr, false);
        p.finish(Ok(Output::Text("https://example.org/".into())));
        p.pp.running = true;
        p.finish(Ok(Output::Text("https://example.net/".into())));
        for (active, host) in [
            (true, "example.net"),
            (false, "example.org"),
            (true, "example.net"),
        ] {
            assert_eq!(p.pp.active, active);
            assert!(p.text(0).unwrap().contains(host));
            let layout = Layout::build(&p, 120, |s| s.chars().count() as i32 * 17, false);
            assert!(
                layout
                    .labels
                    .iter()
                    .any(|(_, s)| s == &format!("開く先：{host}"))
            );
            assert!(buttons(&p, 120).contains(&Button::Switch));
            assert!(p.job.is_none());
            p.switch_result();
        }
        assert!(!Panel::new(Kind::Ocr, false).pp.active);
    }
}
