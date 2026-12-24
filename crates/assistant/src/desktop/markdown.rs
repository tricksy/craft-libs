//! A display-only Markdown subset for assistant messages.

use egui::Stroke;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Ui};

use super::Style;

pub(super) struct Block<'a> {
    pub marker: Option<&'a str>,
    pub job: LayoutJob,
    pub fenced: bool,
}

pub(super) fn blocks<'a>(text: &'a str, body: &FontId, color: Color32, style: &Style) -> Vec<Block<'a>> {
    let mut blocks = Vec::new();
    let mut paragraph = LayoutJob::default();
    let mut lines = text.lines().peekable();
    let format = TextFormat::simple(body.clone(), color);
    let bold = TextFormat::simple((style.semibold)(body.size), color);
    let mut code = TextFormat::simple((style.mono)(body.size), color);
    code.background = style.card;

    while let Some(line) = lines.next() {
        let heading = ["# ", "## ", "### "].iter().enumerate().find_map(|(level, prefix)| line.strip_prefix(prefix).map(|text| (level, text)));
        let list = list_item(line);
        let fence = line.strip_prefix("```").is_some_and(|tail| !tail.contains('`'));
        if (line.trim().is_empty() || heading.is_some() || list.is_some() || fence) && !paragraph.text.is_empty() {
            blocks.push(Block { marker: None, job: std::mem::take(&mut paragraph), fenced: false });
        }
        if fence {
            let mut job = LayoutJob::default();
            for code_line in lines.by_ref() {
                if code_line.trim_end() == "```" {
                    break;
                }
                if !job.sections.is_empty() {
                    job.append("\n", 0.0, code.clone());
                }
                job.append(code_line, 0.0, code.clone());
            }
            blocks.push(Block { marker: None, job, fenced: true });
        } else if let Some((level, title)) = heading {
            let size = if level == 0 { body.size * 1.15 } else { body.size };
            let heading = TextFormat::simple((style.medium)(size), color);
            let mut job = LayoutJob::default();
            inline(&mut job, title, &heading, &heading, &code);
            blocks.push(Block { marker: None, job, fenced: false });
        } else if let Some((marker, item)) = list {
            let mut job = LayoutJob::default();
            inline(&mut job, item, &format, &bold, &code);
            blocks.push(Block { marker: Some(marker), job, fenced: false });
        } else if !line.trim().is_empty() {
            if !paragraph.text.is_empty() {
                paragraph.append("\n", 0.0, format.clone());
            }
            inline(&mut paragraph, line, &format, &bold, &code);
        }
    }
    if !paragraph.text.is_empty() {
        blocks.push(Block { marker: None, job: paragraph, fenced: false });
    }
    blocks
}

fn list_item(line: &str) -> Option<(&str, &str)> {
    if let Some(text) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        return Some(("•", text));
    }
    let (number, text) = line.split_once(". ")?;
    (!number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())).then(|| (&line[..number.len() + 1], text))
}

fn inline(job: &mut LayoutJob, mut text: &str, body: &TextFormat, bold: &TextFormat, code: &TextFormat) {
    while let Some(start) = text.find(['*', '`']) {
        job.append(&text[..start], 0.0, body.clone());
        text = &text[start..];
        let (marker, format) = if text.starts_with("**") {
            ("**", bold)
        } else if text.starts_with('`') {
            ("`", code)
        } else {
            ("*", body)
        };
        let tail = &text[marker.len()..];
        if marker != "*"
            && let Some((span, rest)) = tail.split_once(marker)
        {
            job.append(span, 0.0, format.clone());
            text = rest;
        } else {
            job.append(marker, 0.0, body.clone());
            text = tail;
        }
    }
    job.append(text, 0.0, body.clone());
}

/// Line height of message text, as a multiple of the font size.
pub(super) const LINE_HEIGHT: f32 = 1.6;

/// Paint wrapped text without adding a second accessibility node inside the message bubble.
pub(super) fn paint(ui: &mut Ui, mut job: LayoutJob) {
    job.wrap.max_width = ui.available_width();
    // Japanese runs dense at the font's own line height; give message text room to breathe.
    for section in &mut job.sections {
        section.format.line_height.get_or_insert(section.format.font_id.size * LINE_HEIGHT);
    }
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let color = ui.visuals().text_color();
    // Text can be selected by dragging, across messages, and copied; Tab still moves between controls only.
    let mut sense = if ui.input(|input| input.has_touch_screen()) { egui::Sense::click() } else { egui::Sense::click_and_drag() };
    sense -= egui::Sense::FOCUSABLE;
    let (rect, response) = ui.allocate_exact_size(galley.size(), sense);
    egui::text_selection::LabelSelectionState::label_text_selection(ui, &response, rect.min, galley, color, Stroke::NONE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unclosed_bold_stays_literal() {
        let blocks = blocks("An **unclosed span", &FontId::default(), Color32::WHITE, &super::super::fixtures::style());
        assert_eq!(blocks[0].job.text, "An **unclosed span");
    }

    #[test]
    fn fenced_code_keeps_inline_markers() {
        let blocks = blocks("```rust\n**literal**\n```", &FontId::default(), Color32::WHITE, &super::super::fixtures::style());
        assert!(blocks[0].fenced);
        assert_eq!(blocks[0].job.text, "**literal**");
    }
}
