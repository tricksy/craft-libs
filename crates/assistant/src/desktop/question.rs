//! Question-card choices in their original order and the corresponding keyboard controls.

use std::borrow::Cow;

use craft_theme::Variant;
use craft_ui::buttons::Button;
use craft_ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft_ui::runtime::focus::{self, FocusTarget};
use craft_ui::text::TextField;
use egui::{Response, Ui};

use super::Reply;
use super::Style;
use super::process::Redactions;
use super::protocol::{Answers, Question, QuestionRequest};
use super::ui::{dim, option_note, request_card, title};

pub struct QuestionCard {
    pub request: QuestionRequest,
    pub prompts: Vec<Question>,
    choices: Vec<Choice>,
}

impl QuestionCard {
    pub(super) fn new(request: QuestionRequest, redactions: &Redactions) -> Self {
        let mut prompts = request.questions.clone();
        for prompt in &mut prompts {
            prompt.map_text(&mut |text| redactions.redact(text));
        }
        let choices = prompts.iter().map(|prompt| Choice { selected: vec![false; prompt.options.len()], ..Choice::default() }).collect();
        Self { request, prompts, choices }
    }

    pub fn answers(&self) -> Option<Answers> {
        self.request
            .questions
            .iter()
            .zip(&self.choices)
            .map(|(question, choice)| Some((question.question.clone(), choice.answer(question)?)))
            .collect()
    }

    pub(super) fn show(&mut self, ui: &mut Ui, tokens: &Style, should_focus: bool) -> (Option<Reply>, bool) {
        let mut focused = false;
        let mut reply = None;
        request_card(ui, tokens, tokens.accent_border, |ui| {
            for (index, (prompt, choice)) in self.prompts.iter().zip(&mut self.choices).enumerate() {
                if index > 0 {
                    // A clear gap, so the next question's header does not read as part of the previous answer.
                    ui.add_space(ui.spacing().item_spacing.y * 3.0);
                }
                ui.push_id(index, |ui| {
                    focused |= question(ui, tokens, prompt, choice, should_focus && index == 0);
                });
            }
            let answers = self.answers();
            ui.horizontal_wrapped(|ui| {
                // Like Send: a dimmed primary fill reads as muddy, so an Answer that cannot be sent yet is outlined.
                let variant = if answers.is_some() { Variant::PRIMARY } else { Variant::SECONDARY };
                let answer = Button::new(tokens.translate("Answer")).variant(variant).enabled(answers.is_some()).show(ui);
                let leave = Button::new(tokens.translate("Leave It to You")).show(ui);
                for response in [&answer.response, &leave.response] {
                    if response.gained_focus() {
                        response.scroll_to_me(None);
                    }
                }
                if answer.clicked()
                    && let Some(answers) = answers
                {
                    reply = Some(Reply::Question(Some(answers)));
                }
                if leave.clicked() {
                    reply = Some(Reply::Question(None));
                }
            });
        });
        (reply, focused)
    }
}

#[derive(Default)]
struct Choice {
    selected: Vec<bool>,
    other: bool,
    text: String,
}

impl Choice {
    fn answer(&self, question: &Question) -> Option<String> {
        let other = self.text.trim();
        if self.other && other.is_empty() {
            return None;
        }
        let labels = question.options.iter().zip(&self.selected).filter(|(_, checked)| **checked).map(|(option, _)| option.label.as_str());
        let answer = labels.chain(self.other.then_some(other)).collect::<Vec<_>>().join(", ");
        (!answer.is_empty()).then_some(answer)
    }

    fn select_only(&mut self, option: Option<usize>) {
        for (index, checked) in self.selected.iter_mut().enumerate() {
            *checked = option == Some(index);
        }
        self.other = option.is_none();
    }
}

pub(super) fn option_caption<'a>(label: &'a str, recommendation: &str) -> Cow<'a, str> {
    const ENGLISH: &str = "(Recommended)";
    if recommendation != ENGLISH && let Some(choice) = label.strip_suffix(ENGLISH) {
        return Cow::Owned(format!("{}{recommendation}", choice.trim_end()));
    }
    Cow::Borrowed(label)
}

fn question(ui: &mut Ui, tokens: &Style, prompt: &Question, choice: &mut Choice, should_focus: bool) -> bool {
    dim(ui, tokens, &prompt.header);
    title(ui, tokens, &prompt.question);
    let mut focused = false;
    let recommendation = tokens.translate("(Recommended)");
    for (index, option) in prompt.options.iter().enumerate() {
        let caption = option_caption(&option.label, recommendation);
        let response = option_control(ui, prompt.multi_select, &mut choice.selected[index], &caption);
        if !prompt.multi_select && response.clicked() {
            choice.select_only(Some(index));
        }
        if should_focus && index == 0 && !ui.is_sizing_pass() {
            response.request_focus();
            focused = true;
        }
        if focused && index == 0 || response.gained_focus() {
            response.scroll_to_me(None);
        }
        if !option.description.is_empty() {
            ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(option.description.as_str()));
            option_note(ui, tokens, &option.description);
        }
    }
    let other = option_control(ui, prompt.multi_select, &mut choice.other, tokens.translate("Other"));
    if other.gained_focus() {
        other.scroll_to_me(None);
    }
    if !prompt.multi_select && other.clicked() {
        choice.select_only(None);
    }
    if choice.other {
        // Lined up with the option labels, as the options' notes are, and as wide as the card: a free answer is often
        // a sentence (a tagline, a description of the picture), so it wraps and grows instead of scrolling sideways.
        let spacing = ui.spacing();
        let indent = spacing.icon_width + spacing.icon_spacing;
        ui.horizontal_top(|ui| {
            ui.add_space(indent);
            let field = TextField::new(tokens.translate("Your answer"), Bind::bound(&mut choice.text))
                .lines(2)
                .max_lines(6)
                .sizing(Sizing::FillWidth)
                .placeholder(tokens.translate("Write an answer that is not in the list"))
                .keeps_on_escape()
                .show(ui);
            // Choosing Other with the mouse means the next thing to do is type, so the caret goes straight into the
            // field. From the keyboard, Tab already leads there and focus stays where the person put it.
            if other.clicked_by(egui::PointerButton::Primary) {
                focus::request(ui.ctx(), FocusTarget::Id(field.response.id));
            }
            if field.response.gained_focus() {
                field.response.scroll_to_me(None);
            }
        });
    }
    focused
}

fn option_control(ui: &mut Ui, multi_select: bool, checked: &mut bool, label: &str) -> Response {
    if multi_select { ui.checkbox(checked, label) } else { ui.radio(*checked, label) }
}

#[cfg(test)]
mod tests {
    use super::super::protocol::{Question, QuestionOption};
    use super::Choice;

    #[test]
    fn a_multi_select_answer_joins_the_chosen_labels_in_option_order() {
        let options = ["Blue", "Green", "Orange"].map(|label| QuestionOption { label: label.to_owned(), description: String::new() }).to_vec();
        let question = Question { question: "Which colors?".to_owned(), header: "Palette".to_owned(), options, multi_select: true };
        let choice = Choice { selected: vec![true, false, true], ..Choice::default() };
        assert_eq!(choice.answer(&question).as_deref(), Some("Blue, Orange"));
    }
}

#[cfg(test)]
mod localization_tests {
    use super::option_caption;

    #[test]
    fn recommendation_suffix_follows_the_interface_language() {
        assert_eq!(option_caption("冒険のフィールド (Recommended)", "（おすすめ）"), "冒険のフィールド（おすすめ）");
        assert_eq!(option_caption("Adventure (Recommended)", "(Recommended)"), "Adventure (Recommended)");
        assert_eq!(option_caption("冒険のフィールド（おすすめ）", "（おすすめ）"), "冒険のフィールド（おすすめ）");
        assert_eq!(option_caption("Read (Recommended) first", "（おすすめ）"), "Read (Recommended) first");
    }
}
