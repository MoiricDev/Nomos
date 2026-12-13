use crate::model::{AppState, Message};
use crate::tokens::{
    FONT_MONO, FONT_UI, MaterialTokens, PALETTE_WIDTH, SPACE_MD, SPACE_SM, SPACE_XS,
};
use iced::widget::{button, column, container, row, rule, scrollable, text, text_input};
use iced::{Alignment, Element, Length};

pub use crate::widget_ids::PALETTE_INPUT as PALETTE_INPUT_ID;

/// Modal `Ctrl+K` Command Palette rendered over a matte scrim (zero glow).
pub fn view_palette<'a>(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let entries = state.palette_entries();
    let active_cursor = if entries.is_empty() {
        0
    } else {
        state.palette_cursor.min(entries.len() - 1)
    };

    let input = text_input("Jump to target or run command...", &state.palette_query)
        .id(PALETTE_INPUT_ID)
        .font(FONT_MONO)
        .size(13)
        .padding([SPACE_SM as f32, SPACE_MD as f32])
        .style(tokens.palette_input())
        .on_input(Message::PaletteQueryChanged)
        .on_submit(Message::PaletteExecuteSelected);

    let mut list = column![].spacing(SPACE_XS);
    if entries.is_empty() {
        list = list.push(
            container(
                text("No matching targets or commands")
                    .font(FONT_UI)
                    .size(12)
                    .color(tokens.ink_muted),
            )
            .padding(SPACE_SM as f32),
        );
    } else {
        for (idx, entry) in entries.into_iter().take(12).enumerate() {
            let selected = idx == active_cursor;
            let row_content = row![
                text(entry.kind_tag)
                    .font(FONT_MONO)
                    .size(10)
                    .color(if selected {
                        tokens.accent
                    } else {
                        tokens.ink_muted
                    })
                    .width(Length::Fixed(56.0)),
                text(entry.label)
                    .font(FONT_MONO)
                    .size(12)
                    .color(tokens.ink_primary)
                    .width(Length::Fill),
                text(entry.detail)
                    .font(FONT_UI)
                    .size(11)
                    .color(tokens.ink_muted),
            ]
            .spacing(SPACE_SM)
            .align_y(Alignment::Center);

            list = list.push(
                button(row_content)
                    .width(Length::Fill)
                    .padding([SPACE_SM as f32, SPACE_MD as f32])
                    .style(tokens.row_btn(selected))
                    .on_press(Message::PaletteExecuteIndex(idx)),
            );
        }
    }

    let footer = row![
        text("Up/Down navigate  ·  Enter execute  ·  Esc close")
            .font(FONT_MONO)
            .size(11)
            .color(tokens.ink_muted),
    ];

    let panel = container(
        column![
            input,
            rule::horizontal(1).style(tokens.hairline()),
            scrollable(list).height(Length::Fixed(320.0)),
            rule::horizontal(1).style(tokens.hairline()),
            footer,
        ]
        .spacing(SPACE_SM),
    )
    .width(Length::Fixed(PALETTE_WIDTH))
    .padding(SPACE_MD as f32)
    .style(tokens.bordered_panel(true));

    container(panel)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding([72.0, 0.0])
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Top)
        .style(tokens.scrim_container())
        .into()
}
