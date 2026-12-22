use std::{
    any::TypeId,
    ops::{Range, RangeInclusive},
    str::FromStr,
};

use eframe::egui::{self, Align, FontId, Margin, RichText, TextBuffer, TextEdit, Ui, Widget, vec2};

const INPUT_FONT_SIZE: f32 = 15.;

pub fn line(text: &mut dyn TextBuffer) -> TextEdit<'_> {
    TextEdit::singleline(text)
        .margin(Margin::symmetric(9, 5))
        .vertical_align(Align::Center)
        .font(FontId::proportional(INPUT_FONT_SIZE))
}

pub fn input(ui: &mut Ui, label: &str, widget: TextEdit<'_>) -> egui::Response {
    field(ui, label, widget, false)
}

fn field(ui: &mut Ui, label: &str, widget: TextEdit<'_>, select_on_click: bool) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        let label = ui.label(label);
        ui.add(edit(
            widget
                .desired_width(ui.available_width())
                .min_size(vec2(0., ui.spacing().interact_size.y))
                .font(FontId::proportional(INPUT_FONT_SIZE)),
            select_on_click,
        ))
        .labelled_by(label.id)
    })
    .inner
}

pub fn edit(widget: TextEdit<'_>, select_on_click: bool) -> impl Widget + '_ {
    move |ui: &mut Ui| {
        let mut output = widget.show(ui);
        let response = output.response;
        let pointer_active = ui.input(|i| i.pointer.any_pressed() || i.pointer.any_released());
        if (response.gained_focus() && !pointer_active || select_on_click && response.clicked())
            && !output.galley.is_empty()
        {
            use egui::text::{CCursor, CCursorRange};
            output.state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                output.galley.end(),
            )));
            output.state.store(ui.ctx(), response.id);
            ui.ctx().request_repaint();
        }
        response
    }
}

struct Digits<'a>(&'a mut String);

impl TextBuffer for Digits<'_> {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        self.0
    }

    fn insert_text(&mut self, text: &str, char_index: usize) -> usize {
        if text.bytes().all(|byte| byte.is_ascii_digit()) {
            return self.0.insert_text(text, char_index);
        }
        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
        self.0.insert_text(&digits, char_index)
    }

    fn delete_char_range(&mut self, range: Range<usize>) {
        self.0.delete_char_range(range);
    }

    fn type_id(&self) -> TypeId {
        TypeId::of::<Digits<'static>>()
    }
}

pub fn number(ui: &mut Ui, label: &str, text: &mut String) -> egui::Response {
    field(
        ui,
        label,
        line(&mut Digits(text)).horizontal_align(Align::Center),
        true,
    )
}

pub fn parse<T: FromStr + PartialOrd>(text: &str, bounds: RangeInclusive<T>) -> Option<T> {
    text.trim()
        .parse()
        .ok()
        .filter(|value| bounds.contains(value))
}

pub fn optional_number<T: Default + FromStr + PartialOrd>(
    text: &str,
    bounds: RangeInclusive<T>,
) -> Option<T> {
    if text.is_empty() {
        Some(T::default())
    } else {
        parse(text, bounds)
    }
}

pub fn choice(
    ui: &mut Ui,
    label: &str,
    value: &mut u8,
    options: &[(u8, &str)],
    unknown: impl FnOnce(u8) -> String,
) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        let label_response = ui.label(label);
        let selected = options
            .iter()
            .find(|option| option.0 == *value)
            .map(|option| option.1.to_owned())
            .unwrap_or_else(|| unknown(*value));
        egui::ComboBox::from_id_salt(label)
            .selected_text(RichText::new(selected).size(INPUT_FONT_SIZE))
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                for &(id, name) in options {
                    ui.selectable_value(value, id, name);
                }
            })
            .response
            .labelled_by(label_response.id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput, Rect, pos2};

    #[test]
    fn tab_and_shift_tab_select_existing_number_and_text() {
        let ctx = egui::Context::default();
        let mut name = "Mailbox".to_owned();
        let mut amount = "123".to_owned();
        let mut frame = |events| {
            let mut ids = None;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let first = input(ui, "Name", line(&mut name));
                        let second = number(ui, "Amount", &mut amount);
                        ids = Some((first.id, second.id));
                    });
                },
            );
            ids.unwrap()
        };
        let (name_id, amount_id) = frame(vec![]);
        ctx.memory_mut(|mem| mem.request_focus(name_id));
        frame(vec![]);
        let tab = |modifiers, pressed| Event::Key {
            key: egui::Key::Tab,
            physical_key: Some(egui::Key::Tab),
            pressed,
            repeat: false,
            modifiers,
        };
        frame(vec![tab(Modifiers::NONE, true)]);
        assert!(ctx.memory(|mem| mem.has_focus(amount_id)));
        frame(vec![tab(Modifiers::NONE, false), Event::Text("7".into())]);
        frame(vec![tab(Modifiers::SHIFT, true)]);
        frame(vec![tab(Modifiers::SHIFT, false)]);
        assert!(ctx.memory(|mem| mem.has_focus(name_id)));
        frame(vec![Event::Text("Sign!".into())]);
        assert_eq!(amount, "7");
        assert_eq!(name, "Sign!");
    }

    #[test]
    fn clicking_a_number_selects_it_for_replacement() {
        let ctx = egui::Context::default();
        let mut text = "123".to_owned();
        let mut frame = |events| {
            let mut field = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_max(pos2(0., 0.), pos2(300., 200.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        field = Some(number(ui, "Amount", &mut text));
                    });
                },
            );
            field.unwrap()
        };
        let field = frame(vec![]);
        let pos = field.rect.center();
        for pressed in [true, false] {
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        let state = egui::TextEdit::load_state(&ctx, field.id).unwrap();
        assert_eq!(
            state.cursor.char_range().unwrap().as_sorted_char_range(),
            0..3
        );
        frame(vec![Event::Paste("7a-2".into()), Event::Text("x4".into())]);
        assert_eq!(text, "724");
    }
}
