// SPDX-License-Identifier: Apache-2.0

use kakitashi_doc::{AnnotDoc, Mark, Point, Shape, Style};

pub trait TextRasterizer {
    fn text(&self, at: Point, style: Style, body: &str);
}
pub trait Canvas: TextRasterizer {
    fn stroke(&self, points: &[Point], style: Style);
}
pub fn draw(canvas: &impl Canvas, doc: &AnnotDoc, editing: Option<usize>, preview: Option<&Mark>) {
    for mark in doc
        .marks()
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != editing)
        .map(|(_, m)| m.as_ref())
        .chain(preview)
    {
        match &mark.shape {
            Shape::Text { origin, body, .. } => canvas.text(*origin, mark.style, body),
            Shape::Path(path) => canvas.stroke(path, mark.style),
        }
    }
}
