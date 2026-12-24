//! Native panel controls and transcript rendering.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::time::Duration;

use craft_behavior::DocKey;
use craft_theme::{Rgba, Variant, contrast_ratio};
use craft_ui::buttons::Button;
use craft_ui::contract::{Bind, Entry, Lazy, Props as _, Show as _, Sizing, TooltipSpec};
use craft_ui::pickers::Select;
use craft_ui::primitives::SubmitKey;
use craft_ui::runtime::focus::{self, FocusTarget};
use craft_ui::text::TextField;
use egui::text::LayoutJob;
use egui::{Align, Color32, Frame, Id, IdSalt, Layout, RichText, ScrollArea, Stroke, TextStyle, Ui, UiBuilder};

use super::host::{App, Style, fmt};
use super::markdown;
use super::process::Redactions;
use super::protocol::{Answers, Decision, Item, Model, Permission, Question, QuestionStatus};
use super::question::option_caption;
use super::settings::{ConfirmationPolicy, ModelChoice};
use super::store::Conversation;
use super::{AssistantState, Bridge, Pending, PendingRequest, Reply, Restore, Turn, WorkArrival};

impl<A: App> AssistantState<A> {
    pub fn show(&mut self, ui: &mut Ui, tokens: &Style, bridge: Option<Bridge>) -> Option<ModelChoice> {
        // The dock measures the pane as one child while the live controls update inside it.
        Lazy::new("assistant-pane", ui.available_height()).show(ui, |ui| self.show_pane(ui, tokens, bridge)).flatten()
    }

    fn show_pane(&mut self, ui: &mut Ui, tokens: &Style, bridge: Option<Bridge>) -> Option<ModelChoice> {
        let bounds = ui.available_rect_before_wrap();
        if ui.is_sizing_pass() {
            // The pane fills its dock allocation. Measure that space without registering disabled controls
            // that could clear focus from the corresponding live widgets.
            ui.advance_cursor_after_rect(bounds);
            return None;
        }
        let room = bounds.shrink2(ui.spacing().item_spacing);
        ui.painter().rect_filled(bounds, 0.0, tokens.card);
        let mut pane = ui.new_child(UiBuilder::new().id_salt("assistant-body").max_rect(room));
        pane.shrink_clip_rect(room);
        self.header(&mut pane, tokens);

        let footer_id = "assistant-footer";
        let footer_key = pane.scope_id().with(footer_id);
        let reserved = egui::containers::panel::PanelState::load(ui.ctx(), footer_key).map_or(0.0, |panel| panel.size().y);
        let setup_height = pane.available_height() / 2.0;
        let mut transcript_rect = pane.available_rect_before_wrap();
        transcript_rect.max.y = (transcript_rect.max.y - reserved).max(transcript_rect.min.y);

        // Draw controls in visual order so Tab moves from the transcript to the composer.
        // The bottom panel's last measured height leaves room for it before it is drawn.
        let mut transcript = pane.new_child(UiBuilder::new().id_salt("assistant-history").max_rect(transcript_rect));
        transcript.shrink_clip_rect(transcript_rect);
        self.transcript(&mut transcript, tokens);

        let footer = egui::Panel::bottom(footer_id)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(tokens.card))
            .show(&mut pane, |ui| self.footer(ui, tokens, bridge, setup_height));
        if (footer.response.rect.height() - reserved).abs() > 0.5 {
            ui.ctx().request_repaint();
        }
        ui.advance_cursor_after_rect(bounds);
        self.announce(ui.ctx());
        footer.inner
    }

    fn footer(&mut self, ui: &mut Ui, tokens: &Style, bridge: Option<Bridge>, setup_height: f32) -> Option<ModelChoice> {
        if self.turn == Turn::Idle && (!self.setup.ready() || bridge.is_none()) {
            ScrollArea::vertical()
                .id_salt("assistant-setup")
                .max_height(setup_height)
                .auto_shrink([false, true])
                .show(ui, |ui| self.setup.show(ui, tokens.copy.translate));
            ui.add_space(ui.spacing().item_spacing.y);
        }
        self.composer(ui, tokens, bridge)
    }

    fn composer(&mut self, ui: &mut Ui, tokens: &Style, bridge: Option<Bridge>) -> Option<ModelChoice> {
        if self.new_canvas {
            ui.label(A::new_canvas_hint());
            if Button::new(tokens.translate("Cancel New Canvas")).enabled(self.turn != Turn::Classifying).show(ui).clicked() {
                self.new_canvas = false;
                self.focus_message = true;
            }
        }
        if let Some(status) = match self.turn {
            Turn::Classifying => Some(tokens.translate("Choosing a model…")),
            Turn::Stopping => Some(tokens.translate("Stopping…")),
            Turn::Running if !self.pending.is_empty() => Some(tokens.translate("Waiting for your answer")),
            _ => None,
        } {
            dim(ui, tokens, status);
        }
        Frame::new()
            .fill(tokens.field)
            .stroke(Stroke::new(1.0, tokens.card_border))
            .corner_radius(tokens.radius_lg)
            .inner_margin(ui.spacing().item_spacing)
            .show(ui, |ui| {
                let field = TextField::new(tokens.translate("Message"), Bind::bound(&mut self.draft))
                    .lines(3)
                    .sizing(Sizing::FillWidth)
                    .placeholder(tokens.translate("Ask the assistant…"))
                    .doc_key(DocKey::new(tokens.copy.message_key))
                    .submits()
                    .submit_key(SubmitKey::Enter)
                    .keeps_on_escape()
                    .show(ui);
                if self.focus_message && self.focus_request.is_none() && focus::request(ui.ctx(), FocusTarget::Doc(DocKey::new(tokens.copy.message_key))) {
                    self.focus_message = false;
                }
                let idle = self.turn == Turn::Idle;
                let current = self.settings.model;
                let routed = self.process.as_ref().filter(|_| matches!(self.turn, Turn::Running | Turn::Stopping)).map(|process| process.model);
                if self.settings.confirmation == ConfirmationPolicy::Never {
                    // Always in view while on, in words as well as colour, since the setting is saved.
                    ui.add(egui::Label::new(RichText::new(tokens.translate("Runs without asking")).color(tokens.warning)).wrap()).on_hover_text(
                        tokens.translate(
                            "Steps run without a card. sudo, recursive deletes, pushing with git, downloaded scripts, disk tools and writing outside the work folder are still refused. Change it in Preferences › AI Assistant.",
                        ),
                    );
                }
                // Sides draws the button first to give it room. Keep the picker first in Tab order.
                let ctx = ui.ctx().clone();
                let picker_slot = ui.scope_id().with("model-picker");
                focus::reserve_slot(&ctx, picker_slot);
                let (picked, ()) = egui::containers::Sides::new().shrink_left().show(
                    ui,
                    |ui| focus::fill_slot(&ctx, picker_slot, || model_picker(tokens, ui, current, routed, idle)),
                    |ui| {
                        if idle {
                            let ready = bridge.is_some() && self.setup.ready() && !self.draft.trim().is_empty();
                            let variant = if ready { Variant::PRIMARY } else { Variant::SECONDARY };
                            let send = Button::new(tokens.translate("Send")).variant(variant).enabled(ready).show(ui);
                            // Stopping while a model is chosen puts Send back in place of Stop: the same rule applies.
                            if ready
                                && (send.clicks == 1 || field.submitted)
                                && let Some(bridge) = bridge
                            {
                                self.send(ui.ctx(), bridge);
                            }
                        } else {
                            let stop = Button::new(tokens.translate("Stop")).enabled(matches!(self.turn, Turn::Classifying | Turn::Running)).show(ui);
                            // Stop takes the place of Send, so the rest of a double click on Send lands here.
                            if stop.clicks == 1 {
                                self.stop(ui.ctx());
                            }
                        }
                    },
                );
                picked
            })
            .inner
    }

    fn transcript(&mut self, ui: &mut Ui, tokens: &Style) {
        let running = self.turn == Turn::Running;
        let thinking = running && self.pending.is_empty();
        // Each request's undo button state, worked out before the transcript borrows the pending requests.
        let dropped = self.conversation.dropped;
        let restores: BTreeMap<usize, Restore> = (self.conversation.items.iter().enumerate())
            .filter(|(_, item)| matches!(item, Item::User { .. }))
            .filter_map(|(offset, _)| {
                let index = dropped.saturating_add(offset);
                Some((index, self.restore_state(index)?))
            })
            .collect();
        let mut active = self.pending.front_mut().filter(|_| running);
        let mut outcome = (None, false);
        let mut restore_to = None;
        // Following output should not pull the active request out of view.
        ScrollArea::vertical().id_salt(("assistant-transcript", self.generation)).auto_shrink([false, false]).stick_to_bottom(active.is_none()).show(
            ui,
            |ui| {
                // Floating scroll bars draw over the content; keep the right-aligned bubbles clear of them.
                let scroll = &ui.spacing().scroll;
                let inset = if scroll.floating { scroll.bar_width + scroll.bar_outer_margin } else { 0.0 };
                ui.set_max_width((ui.available_width() - inset).max(0.0));
                let bubble_colors = user_bubble_colors(tokens);
                let gap = ui.spacing().item_spacing.y;
                ui.spacing_mut().item_spacing.y = gap * 2.0;
                if self.conversation.dropped > 0 {
                    dim(ui, tokens, tokens.translate("Earlier messages are not shown."));
                    // A request still needs an answer if its transcript entry aged out while waiting.
                    if let Some(pending) = active.take_if(|pending| pending.index < self.conversation.dropped) {
                        outcome = pending_card(ui, tokens, pending, self.focus_request, &self.redactions);
                    }
                }
                let mut previous_user = false;
                let mut model = None;
                // The request whose work follows, until its first work row has taken the button to undo it.
                let mut request = None;
                let mut items = self
                    .conversation
                    .items
                    .iter()
                    .enumerate()
                    .map(|(offset, item)| (self.conversation.dropped.saturating_add(offset), item))
                    .peekable();
                while let Some((index, item)) = items.next() {
                    if matches!(item, Item::User { .. }) {
                        request = Some(index);
                    }
                    if let Item::Model { model: chosen } = item {
                        model = Some(*chosen);
                        continue;
                    }
                    if previous_user && !matches!(item, Item::User { .. } | Item::Assistant { .. }) {
                        ui.add_space(gap * 0.5);
                    }
                    previous_user = matches!(item, Item::User { .. });
                    if previous_user {
                        model = None;
                    }

                    if let Some(pending) = active.take_if(|pending| pending.index == index) {
                        outcome = pending_card(ui, tokens, pending, self.focus_request, &self.redactions);
                    } else if is_tool_item(item) {
                        let mut run = vec![(index, item)];
                        while let Some(next) = items.next_if(|(_, next)| is_tool_item(next)) {
                            run.push(next);
                        }
                        let live = thinking && items.peek().is_none();
                        let restore = request.take().and_then(|request| Some((request, *restores.get(&request)?)));
                        let undone = self.conversation.undone(index);
                        ui.push_id(index, |ui| {
                            let undo = match restore {
                                _ if undone => Undo::Undone,
                                Some((_, state)) => Undo::Offer(state),
                                None => Undo::None,
                            };
                            if tool_run(ui, tokens, &run, live, model, &self.work_arrivals, undo) {
                                restore_to = restore.map(|(request, _)| request);
                            }
                        });
                    } else {
                        ui.push_id(index, |ui| transcript_item(ui, tokens, item, bubble_colors, true));
                        undone_request_note(ui, tokens, &self.conversation, index, item);
                    }
                }
                let at_work = self.conversation.items.back().is_none_or(|item| {
                    is_tool_item(item) || matches!(item, Item::User { .. } | Item::Model { .. } | Item::Notice { warning: false, .. })
                });
                if thinking && at_work {
                    thinking_row(ui, tokens, self.turn_started.map_or(Duration::ZERO, |start| start.elapsed()));
                }
            },
        );
        if restore_to.is_some() {
            self.restore_due = restore_to;
        }
        let (answer, focused) = outcome;
        if focused {
            self.focus_request = None;
        }
        if let Some(answer) = answer {
            self.answer(ui.ctx(), answer);
        }
    }
}

fn pending_card(ui: &mut Ui, tokens: &Style, pending: &mut Pending, focus_request: Option<usize>, redactions: &Redactions) -> (Option<Reply>, bool) {
    let should_focus = focus_request == Some(pending.index);
    ui.push_id(pending.index, |ui| {
        // Card content keeps the normal control spacing within the wider transcript message gap.
        ui.spacing_mut().item_spacing.y *= 0.5;
        match &mut pending.request {
            PendingRequest::Permission(request) => {
                let (answer, focused) = permission(ui, tokens, request, redactions, should_focus);
                (answer.map(Reply::Permission), focused)
            }
            PendingRequest::Question(card) => card.show(ui, tokens, should_focus),
        }
    })
    .inner
}

/// Under a request whose work the person undid, a quiet note says so: a request that only got words has no work row
/// to carry the mark.
fn undone_request_note(ui: &mut Ui, tokens: &Style, conversation: &Conversation, index: usize, item: &Item) {
    if matches!(item, Item::User { .. }) && conversation.undone(index) {
        dim(ui, tokens, tokens.translate("Undone: what this request did on the canvas was put back."));
    }
}

/// A past conversation as the transcript shows it, without the controls of a running request.
pub(super) fn read_only_transcript(ui: &mut Ui, tokens: &Style, conversation: &Conversation, salt: usize) {
    let arrivals = BTreeMap::new();
    ScrollArea::vertical().id_salt(("assistant-past-transcript", salt)).auto_shrink([false, false]).show(ui, |ui| {
        let scroll = &ui.spacing().scroll;
        let inset = if scroll.floating { scroll.bar_width + scroll.bar_outer_margin } else { 0.0 };
        ui.set_max_width((ui.available_width() - inset).max(0.0));
        let bubble_colors = user_bubble_colors(tokens);
        ui.spacing_mut().item_spacing.y *= 2.0;
        if conversation.dropped > 0 {
            dim(ui, tokens, tokens.translate("Earlier messages are not shown."));
        }
        let mut model = None;
        let mut items = conversation.items.iter().enumerate().map(|(offset, item)| (conversation.dropped.saturating_add(offset), item)).peekable();
        while let Some((index, item)) = items.next() {
            match item {
                Item::Model { model: chosen } => model = Some(*chosen),
                _ if is_tool_item(item) => {
                    let mut run = vec![(index, item)];
                    while let Some(next) = items.next_if(|(_, next)| is_tool_item(next)) {
                        run.push(next);
                    }
                    ui.push_id(index, |ui| {
                        tool_run(ui, tokens, &run, false, model, &arrivals, if conversation.undone(index) { Undo::Undone } else { Undo::None })
                    });
                }
                _ => {
                    if matches!(item, Item::User { .. }) {
                        model = None;
                    }
                    ui.push_id(index, |ui| transcript_item(ui, tokens, item, bubble_colors, false));
                    undone_request_note(ui, tokens, conversation, index, item);
                }
            }
        }
    });
}

/// The work row of one request's work, with the button that undoes it when `restore` says so. True when it was pressed.
fn tool_run(
    ui: &mut Ui,
    tokens: &Style,
    run: &[(usize, &Item)],
    live: bool,
    model: Option<Model>,
    arrivals: &BTreeMap<usize, WorkArrival>,
    undo: Undo,
) -> bool {
    // Match results in arrival order within the run. History also includes results whose original call was trimmed.
    let mut steps = Vec::<WorkStep<'_>>::new();
    let mut next_result = 0;
    for &(index, item) in run {
        match item {
            Item::Tool { name, input } => {
                let label = arrivals.get(&index).and_then(|arrival| arrival.label.as_deref());
                steps.push(WorkStep { name, input, label, result: None });
            }
            Item::ToolResult { error, text } => {
                let result = Some((*error, text.as_str()));
                if let Some(step) = steps.get_mut(next_result) {
                    step.result = result;
                } else {
                    steps.push(WorkStep { result, ..WorkStep::default() });
                }
                next_result += 1;
            }
            _ => {}
        }
    }
    let id = ui.scope_id().with("work");
    if live {
        ui.scope(|ui| show_steps(ui, tokens, id, &steps, true));
        return false;
    }
    let mut label = (tokens.copy.plural)(steps.len() as u64, "Work: {n} step", "Work: {n} steps");
    let arrival = |(index, _): &(usize, &Item)| arrivals.get(index);
    if let Some((start, end)) = run.first().and_then(arrival).zip(run.last().and_then(arrival)) {
        label.push_str(&format!(" · {}", elapsed(end.at.saturating_duration_since(start.at))));
    }
    if let Some(model) = model {
        label.push_str(&format!(" · {}", model.name(tokens.copy.translate)));
    }
    // Undone work says so in words, not by fading: its text keeps the pane's contrast.
    if undo == Undo::Undone {
        label = fmt(tokens.translate("Undone: {work}"), &[("work", &label)]);
    }
    let mark = if undo == Undo::Undone {
        Mark::Glyph(symbol(ui, '–', '-'), tokens.text_dim)
    } else if steps.iter().any(|step| matches!(step.result, Some((true, _)))) {
        Mark::Glyph(symbol(ui, '⚠', '!'), tokens.danger)
    } else {
        Mark::Glyph(symbol(ui, '✓', '+'), tokens.success)
    };
    let (open, pressed) = match undo {
        Undo::None | Undo::Undone => (disclosure(ui, tokens, id, &label, Look::Row(mark)), false),
        Undo::Offer(restore) if ui.available_width() < 300.0 => {
            ui.vertical(|ui| {
                let open = disclosure(ui, tokens, id, &label, Look::Row(mark));
                let pressed = ui.with_layout(Layout::right_to_left(Align::Center), |ui| restore_button(tokens, ui, restore)).inner;
                (open, pressed)
            })
            .inner
        }
        Undo::Offer(restore) => {
            // One row tall: the button at the reading end, the work row's toggle in the rest of the line.
            let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
            ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                let pressed = restore_button(tokens, ui, restore);
                let open = ui.with_layout(Layout::left_to_right(Align::Center), |ui| disclosure(ui, tokens, id, &label, Look::Row(mark))).inner;
                (open, pressed)
            })
            .inner
        }
    };
    if open {
        ui.indent(id.with("steps"), |ui| show_steps(ui, tokens, id, &steps, false));
    }
    pressed
}

/// How a work row stands toward undoing its request's work.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Undo {
    None,
    /// The work was undone: the row says so.
    Undone,
    /// The row offers to undo it, in this state.
    Offer(Restore),
}

/// "Go back to before this": puts the canvas back to how it was before the request whose work row it sits on.
fn restore_button(tokens: &Style, ui: &mut Ui, restore: Restore) -> bool {
    let reason = match restore {
        Restore::Ready => None,
        Restore::Busy => Some(tokens.translate("Wait until the assistant finishes, or stop it.")),
        Restore::NoDocument => Some(tokens.translate("No document was open before this request.")),
        Restore::Hidden => Some(tokens.translate("Show the document this request worked on, then try again.")),
        Restore::Closed => Some(tokens.translate("This works only while the document this request changed stays open.")),
    };
    let undo = (tokens.copy.undo_shortcut)();
    let tip = fmt(tokens.translate("Put the canvas back to how it was before this request. {key} brings the work back."), &[("key", &undo)]);
    let mut tooltip = TooltipSpec::new(tip);
    if let Some(reason) = reason {
        tooltip = tooltip.disabled_text(reason);
    }
    Button::new(tokens.translate("Go Back to Before This")).enabled(reason.is_none()).tooltip(tooltip).show(ui).clicked()
}

/// One hairline in the card border colour, so the pane has a single quiet divider where it needs one.
pub fn rule(ui: &mut Ui, tokens: &Style) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ui.spacing().item_spacing.y), egui::Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, tokens.card_border));
}

fn model_picker(tokens: &Style, ui: &mut Ui, current: ModelChoice, routed: Option<Model>, enabled: bool) -> Option<ModelChoice> {
    let auto = Entry::new(ModelChoice::Auto, tokens.translate("Auto"));
    let entries = [
        if let Some(model) = routed {
            auto.closed_label(format!("{} · {}", tokens.translate("Auto"), model.name(tokens.copy.translate)))
        } else {
            auto
        },
        Entry::new(ModelChoice::Haiku, Model::Haiku.name(tokens.copy.translate)),
        Entry::new(ModelChoice::Sonnet, Model::Sonnet.name(tokens.copy.translate)),
        Entry::new(ModelChoice::Opus, Model::Opus.name(tokens.copy.translate)),
    ];
    Select::new(tokens.translate("Model"), Bind::given(current), &entries)
        .sizing(Sizing::Content)
        .enabled(enabled)
        .show(ui)
        .events
        .committed()
        .copied()
}

pub(super) fn request_card(ui: &mut Ui, tokens: &Style, border: Color32, body: impl FnOnce(&mut Ui)) {
    let frame =
        Frame::new().fill(tokens.card).stroke(Stroke::new(2.0, border)).corner_radius(tokens.radius_lg).inner_margin(ui.spacing().item_spacing);
    frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        body(ui);
    });
}

pub fn title(ui: &mut Ui, tokens: &Style, text: &str) {
    let size = TextStyle::Body.resolve(ui.style()).size;
    ui.add(egui::Label::new(RichText::new(text).font((tokens.medium)(size)).color(tokens.text)).wrap());
}

pub(super) fn details(ui: &mut Ui, tokens: &Style, text: &str, mono: bool) {
    if !text.is_empty() {
        let body = TextStyle::Body.resolve(ui.style());
        let (font, color) = if mono { ((tokens.mono)(body.size), tokens.text_dim) } else { (body, tokens.text) };
        ui.add(egui::Label::new(RichText::new(text).font(font).color(color)).wrap());
    }
}

/// An option's explanation: smaller and quieter than the option, lined up with the option's label
/// rather than its radio button, and kept close to the option it explains.
pub(super) fn option_note(ui: &mut Ui, tokens: &Style, text: &str) {
    if text.is_empty() {
        return;
    }
    let spacing = ui.spacing();
    let indent = spacing.icon_width + spacing.icon_spacing;
    let pull_up = spacing.item_spacing.y * 0.75;
    ui.add_space(-pull_up);
    ui.horizontal_top(|ui| {
        ui.add_space(indent);
        ui.add(egui::Label::new(RichText::new(text).text_style(TextStyle::Small).color(tokens.text_dim)).wrap());
    });
}

pub fn dim(ui: &mut Ui, tokens: &Style, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).text_style(TextStyle::Body).color(tokens.text_dim)).wrap());
}

// The minimal font stack used by headless builds may lack these symbols.
fn symbol(ui: &Ui, mark: char, fallback: char) -> char {
    let font = TextStyle::Body.resolve(ui.style());
    if ui.fonts_mut(|fonts| fonts.has_glyph(&font, mark)) { mark } else { fallback }
}

fn permission(ui: &mut Ui, tokens: &Style, request: &Permission, redactions: &Redactions, should_focus: bool) -> (Option<bool>, bool) {
    let mut answer = None;
    let mut focused = false;
    request_card(ui, tokens, tokens.warning, |ui| {
        title(ui, tokens, &format!("{} {}", symbol(ui, '⚠', '!'), tokens.translate("Permission requested")));
        let size = TextStyle::Body.resolve(ui.style()).size;
        ui.add(egui::Label::new(RichText::new((tokens.copy.request_label)(&request.name)).font((tokens.semibold)(size)).color(tokens.text)).wrap());
        // The description is the assistant's own summary; the decision must not rest on it alone, so the exact
        // command, file or input being allowed is always shown, not behind Details.
        if !request.description.is_empty() {
            details(ui, tokens, &fmt(tokens.translate("Assistant's summary: {text}"), &[("text", &request.description)]), false);
        }
        let mut action = requested_action(tokens, request);
        if !action.is_empty() {
            redactions.redact(&mut action);
            details_box(ui, tokens, |ui| details(ui, tokens, &action, true));
        }
        if details_toggle(ui, tokens) {
            details(ui, tokens, &request.name, true);
        }
        ui.horizontal_wrapped(|ui| {
            let allow = Button::new(tokens.translate("Allow")).variant(Variant::PRIMARY).show(ui);
            if should_focus && !ui.is_sizing_pass() {
                allow.response.request_focus();
                focused = true;
            }
            let deny = Button::new(tokens.translate("Deny")).show(ui);
            if focused || allow.response.gained_focus() {
                allow.response.scroll_to_me(None);
            }
            if deny.response.gained_focus() {
                deny.response.scroll_to_me(None);
            }
            if allow.clicked() {
                answer = Some(true);
            } else if deny.clicked() {
                answer = Some(false);
            }
        });
    });
    (answer, focused)
}

/// What the request will actually do, taken from its input: the shell command, the file, the address, or the
/// whole input for any other tool.
fn requested_action(tokens: &Style, request: &Permission) -> String {
    let field = |key: &str| request.input.get(key).and_then(serde_json::Value::as_str).filter(|value| !value.trim().is_empty()).map(str::to_owned);
    let specific = match (tokens.copy.tool_name)(&request.name) {
        "Bash" => field("command"),
        "Read" | "Write" | "Edit" | "NotebookEdit" => field("file_path").or_else(|| field("notebook_path")),
        "WebFetch" => field("url"),
        "WebSearch" => field("query"),
        _ => None,
    };
    specific.unwrap_or_else(|| match &request.input {
        serde_json::Value::Object(map) if map.is_empty() => String::new(),
        serde_json::Value::Null => String::new(),
        input => serde_json::to_string_pretty(input).unwrap_or_default(),
    })
}

/// The user bubble's fill and text colour. The fill is the card tinted toward the accent, as
/// strongly as the theme's text allows; a theme whose text is too faint even on the plain card
/// keeps the strongest tint and takes its most legible light-on-accent text instead.
pub(super) fn user_bubble_colors(tokens: &Style) -> (Color32, Color32) {
    let contrast = |a: Color32, b: Color32| contrast_ratio(Rgba(a.to_array()), Rgba(b.to_array()));
    let tint = |percent: u8| tokens.card.lerp_to_gamma(tokens.accent, f32::from(percent) / 100.0);
    for percent in [28_u8, 24, 20, 16, 12] {
        let fill = tint(percent);
        if contrast(tokens.text, fill) >= 4.5 {
            return (fill, tokens.text);
        }
    }
    let fill = tint(28);
    let text = [tokens.text, tokens.accent_text, tokens.primary_text]
        .into_iter()
        .max_by(|a, b| contrast(*a, fill).total_cmp(&contrast(*b, fill)))
        .unwrap_or(tokens.text);
    (fill, text)
}

/// Drops emoji the pane's fonts cannot draw, which would otherwise show as empty boxes.
fn drawable(ui: &Ui, text: &str) -> String {
    let font = TextStyle::Body.resolve(ui.style());
    let emoji = |c: char| c >= '\u{1F000}' || ('\u{2600}'..='\u{27BF}').contains(&c) || matches!(c, '\u{FE0F}' | '\u{200D}');
    let kept: String = ui.fonts_mut(|fonts| text.chars().filter(|&c| !emoji(c) || fonts.has_glyph(&font, c)).collect());
    if kept.len() == text.len() { kept } else { kept.trim_start().to_owned() }
}

fn user_bubble(ui: &mut Ui, tokens: &Style, text: &str, colors: (Color32, Color32)) {
    let text = drawable(ui, text);
    let (fill, color) = colors;
    // The taller line box already adds half its extra height above and below the text.
    let edge = ui.spacing().item_spacing.x * 1.5;
    let body = TextStyle::Body.resolve(ui.style());
    let extra = body.size * (markdown::LINE_HEIGHT - 1.0);
    let pad = egui::vec2(edge, (edge - extra * 0.5).max(0.0));
    let frame = Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, tokens.accent_border))
        .corner_radius(tokens.radius_lg)
        .inner_margin(egui::Margin::symmetric(pad.x as i8, pad.y as i8));
    let width = ui.available_width() * 0.85;
    let bubble = ui
        .with_layout(Layout::top_down(Align::Max), |ui| {
            frame.show(ui, |ui| {
                ui.set_max_width((width - frame.total_margin().sum().x).max(0.0));
                markdown::paint(ui, LayoutJob::simple(text.clone(), body, color, ui.available_width()));
            })
        })
        .inner;
    message_label(ui, bubble.response.rect, tokens.translate("You:"), &text);
}

pub fn markdown_reply(ui: &mut Ui, tokens: &Style, text: &str, label: &str) {
    let text = drawable(ui, text);
    let body = TextStyle::Body.resolve(ui.style());
    let color = reply_color(tokens);
    let reply = ui.scope(|ui| {
        ui.set_min_width(ui.available_width());
        // The transcript doubles the vertical gap to separate messages; inside one reply the paragraphs and list
        // items go back to the ordinary gap, so a list reads as one list rather than as separate messages.
        ui.spacing_mut().item_spacing.y *= 0.5;
        let mut spoken = String::new();
        for block in markdown::blocks(&text, &body, color, tokens) {
            if !spoken.is_empty() {
                spoken.push('\n');
            }
            if let Some(marker) = block.marker {
                spoken.push_str(marker);
                spoken.push(' ');
            }
            spoken.push_str(&block.job.text);

            if let Some(marker) = block.marker {
                ui.horizontal_top(|ui| {
                    markdown::paint(ui, LayoutJob::simple(marker.to_owned(), body.clone(), color, ui.available_width()));
                    ui.vertical(|ui| markdown::paint(ui, block.job));
                });
            } else if block.fenced {
                Frame::new()
                    .fill(tokens.card)
                    .corner_radius(tokens.radius)
                    .inner_margin(ui.spacing().item_spacing)
                    .show(ui, |ui| markdown::paint(ui, block.job));
            } else {
                markdown::paint(ui, block.job);
            }
        }
        spoken
    });
    message_label(ui, reply.response.rect, label, &reply.inner);
}

pub(super) fn reply_color(tokens: &Style) -> Color32 {
    [tokens.text, tokens.icon, tokens.accent_text, tokens.primary_text]
        .into_iter()
        .find(|color| contrast_ratio(Rgba(color.to_array()), Rgba(tokens.card.to_array())) >= 4.5)
        .unwrap_or(tokens.text)
}

fn message_label(ui: &mut Ui, rect: egui::Rect, speaker: &str, text: &str) {
    let id = ui.scope_id().with("message-label");
    ui.interact(rect, id, egui::Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), format!("{speaker} {text}")));
}

fn is_tool_item(item: &Item) -> bool {
    matches!(item, Item::Tool { .. } | Item::ToolResult { .. })
}

#[derive(Default)]
struct WorkStep<'a> {
    name: &'a str,
    input: &'a str,
    label: Option<&'a str>,
    result: Option<(bool, &'a str)>,
}

fn show_steps(ui: &mut Ui, tokens: &Style, id: Id, steps: &[WorkStep<'_>], live: bool) {
    ui.spacing_mut().item_spacing.y *= 0.5;
    for (index, step) in steps.iter().enumerate() {
        let running = step.result.is_none() && live && index + 1 == steps.len();
        let mut label = step
            .label
            .map(str::to_owned)
            .or_else(|| running.then(|| (tokens.copy.running_label)(step.name, step.input)).flatten())
            .unwrap_or_else(|| (tokens.copy.step_label)(step.name, step.input));
        let mark = match step.result {
            Some((true, text)) => {
                label.push_str(&format!(" · {}", first_line(tokens, text)));
                Mark::Glyph(symbol(ui, '⚠', '!'), tokens.danger)
            }
            Some((false, _)) => Mark::Glyph(symbol(ui, '✓', '+'), tokens.success),
            None if running => Mark::Spinner,
            None => Mark::Glyph(symbol(ui, '–', '-'), tokens.text_dim),
        };
        if disclosure(ui, tokens, id.with(index), &label, Look::Row(mark)) {
            details_box(ui, tokens, |ui| {
                details(ui, tokens, step.name, true);
                details(ui, tokens, step.input, true);
                if let Some((_, text)) = step.result {
                    details(ui, tokens, text, true);
                }
            });
        }
    }
}

fn details_box(ui: &mut Ui, tokens: &Style, body: impl FnOnce(&mut Ui)) {
    Frame::new().fill(tokens.field).corner_radius(tokens.radius).inner_margin(ui.spacing().item_spacing).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        body(ui);
    });
}

fn elapsed(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn thinking_row(ui: &mut Ui, tokens: &Style, duration: Duration) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(TextStyle::Body.resolve(ui.style()).size).color(tokens.text_dim));
        dim(ui, tokens, &fmt(tokens.translate("Thinking… {m:ss}"), &[("m:ss", &elapsed(duration))]));
    });
}

#[derive(Clone, Copy)]
enum Mark {
    Glyph(char, Color32),
    Spinner,
}

/// How a disclosure row is drawn.
enum Look {
    Bare(TextStyle),
    Row(Mark),
}

fn disclosure(ui: &mut Ui, tokens: &Style, id: Id, label: &str, look: Look) -> bool {
    let mut open = ui.data(|data| data.get_temp::<bool>(id).unwrap_or_default());
    let color = tokens.text_dim;
    let font = match &look {
        Look::Row(_) => TextStyle::Body,
        Look::Bare(style) => style.clone(),
    };
    let small = matches!(font, TextStyle::Small);
    let title = RichText::new(label).text_style(font).color(color);
    let size = TextStyle::Body.resolve(ui.style()).size;
    let spinner_id = IdSalt::new("working");
    let arrow_id = IdSalt::new("arrow");
    let arrow = egui::Atom::custom(arrow_id, egui::vec2(size * 0.6, size));
    let mut accessible_label = None;
    let button = match look {
        Look::Row(Mark::Spinner) => egui::Button::new((arrow, egui::Atom::custom(spinner_id, egui::vec2(size, size)), title)),
        Look::Row(Mark::Glyph(mark, color)) => {
            accessible_label = Some(format!("{mark} {label}"));
            egui::Button::new((arrow, RichText::new(mark.to_string()).color(color), title))
        }
        _ => egui::Button::new((arrow, title)),
    };
    let button = button.wrap().corner_radius(tokens.radius);
    let button = match look {
        Look::Bare(_) if small => button.small().frame(false),
        Look::Bare(_) | Look::Row(_) => button.frame(false),
    };
    let widget = button.atom_ui(ui);
    if let Some(rect) = widget.rect(spinner_id) {
        egui::Spinner::new().size(size).color(color).paint_at(ui, rect);
    }
    if let Some(rect) = widget.rect(arrow_id) {
        // Drawn rather than typed, so it is centred on the label and does not depend on the font.
        let half = size * 0.25;
        let c = rect.center();
        let points = if open {
            vec![egui::pos2(c.x - half, c.y - half * 0.5), egui::pos2(c.x + half, c.y - half * 0.5), egui::pos2(c.x, c.y + half * 0.75)]
        } else {
            vec![egui::pos2(c.x - half * 0.5, c.y - half), egui::pos2(c.x + half * 0.75, c.y), egui::pos2(c.x - half * 0.5, c.y + half)]
        };
        ui.painter().add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    }
    let response = widget.response;
    if response.clicked() {
        open = !open;
        ui.data_mut(|data| data.insert_temp(id, open));
    }
    if response.has_focus() {
        ui.painter().rect_stroke(response.rect, tokens.radius, Stroke::new(1.0, tokens.accent_text), egui::StrokeKind::Outside);
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
    }
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(accessible_label.as_deref().unwrap_or(label));
        node.set_expanded(open);
    });
    open
}

fn details_toggle(ui: &mut Ui, tokens: &Style) -> bool {
    disclosure(ui, tokens, ui.scope_id().with("details"), tokens.translate("Details"), Look::Bare(TextStyle::Small))
}

fn transcript_item(ui: &mut Ui, tokens: &Style, item: &Item, bubble_colors: (Color32, Color32), live: bool) {
    match item {
        Item::User { text } => user_bubble(ui, tokens, text, bubble_colors),
        Item::Assistant { text } => markdown_reply(ui, tokens, text, tokens.translate("Assistant:")),
        Item::Permission { name, description, decision } => {
            let (mark, status, color) = match decision {
                Some(Decision::Allow) => (symbol(ui, '✓', '+'), tokens.translate("Allowed"), tokens.success),
                Some(Decision::Deny) => (symbol(ui, '✕', '×'), tokens.translate("Denied"), tokens.danger),
                Some(Decision::Dismissed) => (symbol(ui, '–', '-'), tokens.translate("Request ended"), tokens.text_faint),
                None => (symbol(ui, '⚠', '!'), tokens.translate("Permission requested"), tokens.warning),
            };
            let label = format!("{status}: {}", (tokens.copy.request_label)(name));
            if disclosure(ui, tokens, ui.scope_id().with("permission"), &label, Look::Row(Mark::Glyph(mark, color))) {
                details_box(ui, tokens, |ui| {
                    details(ui, tokens, description, false);
                    details(ui, tokens, name, true);
                });
            }
        }
        Item::Question { questions, answers, status } => answered_question(ui, tokens, questions, answers.as_ref(), *status),
        Item::DesignSkillsMissing => notice_chip(ui, tokens, tokens.warning, tokens.translate("Design skills not found")),
        Item::Notice { text, warning: true, .. } => notice_chip(ui, tokens, tokens.warning, text),
        Item::Notice { text, .. } => dim(ui, tokens, text),
        Item::Error { text } => error_chip(ui, tokens, text),
        Item::Reapplied { request, .. } => {
            let text = fmt(tokens.translate("Back: the work from “{request}” is on the canvas again."), &[("request", request)]);
            Frame::new().stroke(Stroke::new(1.0, tokens.card_border)).corner_radius(tokens.radius).inner_margin(ui.spacing().button_padding).show(
                ui,
                |ui| {
                    ui.add(egui::Label::new(RichText::new(text).color(tokens.text)).wrap());
                },
            );
        }
        Item::Restored { request, .. } => {
            let mut text = fmt(tokens.translate("Undone: the canvas went back to before “{request}”."), &[("request", request)]);
            if live {
                text.push(' ');
                text.push_str(&fmt(tokens.translate("{key} brings the work back."), &[("key", &(tokens.copy.undo_shortcut)())]));
            }
            Frame::new().stroke(Stroke::new(1.0, tokens.warning)).corner_radius(tokens.radius).inner_margin(ui.spacing().button_padding).show(
                ui,
                |ui| {
                    ui.add(egui::Label::new(RichText::new(text).color(tokens.text)).wrap());
                },
            );
        }
        Item::Tool { .. } | Item::ToolResult { .. } | Item::Model { .. } => {}
    }
}

fn notice_chip(ui: &mut Ui, tokens: &Style, stroke: Color32, label: &str) {
    Frame::new().stroke(Stroke::new(1.0, stroke)).corner_radius(tokens.radius).inner_margin(ui.spacing().button_padding).show(ui, |ui| {
        dim(ui, tokens, &format!("{} {label}", symbol(ui, '⚠', '!')));
    });
}

/// The red chip is itself the disclosure: closed it shows the reason, open it shows the whole message inside the same frame.
fn error_chip(ui: &mut Ui, tokens: &Style, text: &str) {
    let frame = Frame::new().stroke(Stroke::new(1.0, tokens.danger)).corner_radius(tokens.radius).inner_margin(ui.spacing().button_padding);
    frame.show(ui, |ui| {
        // The transcript widens the gap between messages; inside one chip the lines stay close.
        ui.spacing_mut().item_spacing.y *= 0.5;
        let label = format!("{} {}", symbol(ui, '⚠', '!'), first_line(tokens, text));
        if disclosure(ui, tokens, ui.scope_id().with("error"), &label, Look::Bare(TextStyle::Body)) {
            details(ui, tokens, text, false);
        }
    });
}

fn first_line(tokens: &Style, text: &str) -> String {
    let line = text.lines().next().filter(|line| !line.is_empty()).unwrap_or_else(|| tokens.translate("Error"));
    if line.chars().nth(80).is_some() { line.chars().take(79).chain(std::iter::once('…')).collect() } else { line.to_owned() }
}

fn answer_caption<'a>(answer: &'a str, question: &Question, recommendation: &str) -> Cow<'a, str> {
    let caption = |part| {
        if question.options.iter().any(|option| option.label == part) {
            option_caption(part, recommendation)
        } else {
            Cow::Borrowed(part)
        }
    };
    if question.options.iter().any(|option| option.label == answer) || !question.multi_select {
        return caption(answer);
    }
    Cow::Owned(answer.split(", ").map(caption).collect::<Vec<_>>().join(", "))
}

fn answered_question(ui: &mut Ui, tokens: &Style, questions: &[Question], answers: Option<&Answers>, status: QuestionStatus) {
    let ok = symbol(ui, '✓', '+');
    let no_answer = symbol(ui, '–', '-');
    let recommendation = tokens.translate("(Recommended)");
    let (mark, color, fallback) = match status {
        QuestionStatus::Responded => (ok, tokens.success, tokens.translate("Left to the assistant")),
        QuestionStatus::NotAnswered => (no_answer, tokens.text_faint, tokens.translate("Not answered")),
        QuestionStatus::Pending => (no_answer, tokens.text_faint, tokens.translate("Waiting for your answer")),
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y *= 0.5;
        for (index, question) in questions.iter().enumerate() {
            let answer = answers.and_then(|answers| answers.get(&question.question)).map(String::as_str);
            let caption = answer.map_or(Cow::Borrowed(fallback), |answer| answer_caption(answer, question, recommendation));
            let label = format!("{}: {}", question.header, caption);
            if disclosure(ui, tokens, ui.scope_id().with(("question", index)), &label, Look::Row(Mark::Glyph(mark, color))) {
                details_box(ui, tokens, |ui| {
                    title(ui, tokens, &question.question);
                    for option in &question.options {
                        let chosen = answer.is_some_and(|answer| {
                            answer == option.label || (question.multi_select && answer.split(", ").any(|choice| choice == option.label))
                        });
                        let caption = option_caption(&option.label, recommendation);
                        if chosen {
                            details(ui, tokens, &format!("{ok} {caption}"), false);
                        } else {
                            details(ui, tokens, &caption, false);
                        }
                        option_note(ui, tokens, &option.description);
                    }
                });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable};

    use super::super::Checkpoint;
    use super::super::fixtures::{State, style};
    #[cfg(unix)]
    use super::super::process::Process;
    use super::super::setup::Auth;
    use super::{Bridge, ConfirmationPolicy, Item, Model, ModelChoice, Turn};

    const NARROW_PANE: egui::Vec2 = egui::vec2(220.0, 600.0);

    #[test]
    fn the_restore_button_stands_below_the_work_row_in_a_narrow_pane() {
        let ctx = egui::Context::default();
        let mut state = State::default();
        let index = state.add(&ctx, Item::User { text: "Draw waves".into() });
        state.add(&ctx, Item::Model { model: Model::Sonnet });
        state.add(&ctx, Item::Tool { name: "draw".into(), input: "{}".into() });
        state.add(&ctx, Item::ToolResult { error: false, text: "ok".into() });
        state.checkpoints.insert(index, Checkpoint::NoDocument);

        let tokens = style();
        let mut harness = Harness::builder().with_size(NARROW_PANE).build_ui_state(|ui, state| state.transcript(ui, &tokens), state);
        harness.run_steps(2);
        let work = harness
            .get_by(|node| {
                node.role() == Role::Button && node.label().is_some_and(|label| label.contains("Work: 1 step") && label.ends_with("Sonnet"))
            })
            .rect();
        let restore =
            harness.get_by(|node| node.role() == Role::Button && node.label().is_some_and(|label| label.ends_with("Go Back to Before This"))).rect();

        assert!(work.bottom() <= restore.top(), "the restore button is below the disclosure: {work:?}, {restore:?}");
        assert!(restore.is_positive() && restore.left() >= 0.0 && restore.right() <= NARROW_PANE.x, "{restore:?}");
    }

    #[test]
    fn the_confirmation_warning_leaves_room_for_send_and_stop_in_a_narrow_pane() {
        let mut state = State::default();
        state.settings.model = ModelChoice::Sonnet;
        state.settings.confirmation = ConfirmationPolicy::Never;
        state.setup.auth = Auth::SignedIn;
        state.draft = "Draw waves".into();
        let tokens = style();
        let mut harness = Harness::builder().with_size(NARROW_PANE).build_ui_state(
            |ui, state| {
                state.composer(ui, &tokens, Some(Bridge { port: 0, launch_flags: false }));
            },
            state,
        );
        harness.run_steps(2);
        let picker = harness.get_by_role_and_label(Role::ComboBox, "Model");
        assert_eq!(picker.accesskit_node().value().as_deref(), Some("Sonnet"));
        let picker = picker.rect();
        let warning = harness.get_by_label("Runs without asking").rect();
        let send = harness.get_by_role_and_label(Role::Button, "Send");
        assert!(!send.accesskit_node().is_disabled());
        let send = send.rect();

        assert!(warning.bottom() <= picker.top().min(send.top()), "the warning is above the controls: {warning:?}, {picker:?}, {send:?}");
        assert!(picker.right() <= send.left(), "the model and Send do not overlap: {picker:?}, {send:?}");
        assert!(send.is_positive() && send.right() <= NARROW_PANE.x, "{send:?}");

        harness.state_mut().turn = Turn::Running;
        harness.run_steps(2);
        let stop = harness.get_by_role_and_label(Role::Button, "Stop").rect();
        assert!(stop.is_positive() && stop.left() >= picker.right() && stop.right() <= NARROW_PANE.x, "{stop:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_double_click_on_send_or_stop_does_not_press_the_button_that_replaces_it() {
        let mut state = State::default();
        state.settings.model = ModelChoice::Sonnet;
        state.setup.auth = Auth::SignedIn;
        state.draft = "Draw waves".into();
        state.process = Some(Process::echo(&egui::Context::default()).unwrap());
        let tokens = style();
        let mut harness = Harness::builder().with_size(NARROW_PANE).with_step_dt(0.02).build_ui_state(
            |ui, state| {
                // As in the pane, the buttons stay in place when the status line above them comes and goes.
                egui::Panel::bottom("composer").show(ui, |ui| state.composer(ui, &tokens, Some(Bridge { port: 0, launch_flags: false })));
            },
            state,
        );
        craft_ui::install(&harness.ctx, craft_ui::testing::install_spec()).unwrap();
        harness.run_steps(2);
        let at = harness.get_by_role_and_label(Role::Button, "Send").rect().center();
        let click = |harness: &mut Harness<'_, State>| {
            harness.hover_at(at);
            harness.step();
            for pressed in [true, false] {
                harness.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
                harness.step();
            }
        };
        click(&mut harness);
        assert!(harness.state().turn == Turn::Running, "the first click sends");
        click(&mut harness);
        assert!(harness.state().turn == Turn::Running, "the second click of a double click does not reach Stop");

        // A separate click still stops the work.
        harness.run_steps(40);
        click(&mut harness);
        assert!(harness.state().turn == Turn::Stopping);

        // The rest of a double click on Stop does not send the draft again.
        let state = harness.state_mut();
        state.turn = Turn::Classifying;
        state.draft = "Draw waves".into();
        harness.run_steps(40);
        click(&mut harness);
        assert!(harness.state().turn == Turn::Idle, "the first click stops choosing a model");
        harness.run_steps(2);
        click(&mut harness);
        assert!(harness.state().turn == Turn::Idle, "the second click does not reach Send");
    }
}
