//! Right-click floating scene context menu overlay (`MaterialTokens` styled, zero raw colors).

use crate::keymap::Message;
use crate::model::AppState;
use crate::model_demo::{ContextMenuState, context_target_name};
use crate::scene_adapter::GraphProjection;
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, SPACE_XS};
use iced::widget::{button, column, container, mouse_area, rule, space, stack, text};
use iced::{Element, Length, padding};

pub fn view_context_menu<'a>(
    state: &'a AppState,
    menu: &'a ContextMenuState,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let items = build_menu_column(state, menu, tokens);
    let card = container(items)
        .width(Length::Fixed(242.0))
        .padding([6.0, 6.0])
        .style(tokens.bordered_panel(true));

    let pad_left = menu.x.clamp(8.0, 980.0);
    let pad_top = menu.y.clamp(8.0, 460.0);
    let positioned = container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(padding::left(pad_left).top(pad_top));

    let backdrop = mouse_area(
        container(space::horizontal())
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .on_press(Message::CloseContextMenu);

    stack![backdrop, positioned].into()
}

fn build_menu_column<'a>(
    state: &'a AppState,
    menu: &'a ContextMenuState,
    t: &'a MaterialTokens,
) -> Element<'a, Message> {
    let mut col = column![].spacing(2);
    if !state.demo_mode {
        col = col.push(menu_btn(
            "Launch Full-Feature Demo",
            "SIM",
            true,
            Message::StartFeatureDemo,
            t,
        ));
    } else {
        col = col
            .push(menu_btn(
                "Return to My Environment",
                "ENV",
                true,
                Message::ExitDemo,
                t,
            ))
            .push(menu_btn(
                "Inject Drift Wave",
                "DRIFT",
                false,
                Message::SimInjectDrift,
                t,
            ))
            .push(menu_btn(
                "Inject Zombie Fault",
                "ZOMBIE",
                false,
                Message::SimInjectFault,
                t,
            ))
            .push(menu_btn(
                "Reset Demo Cycle",
                "RESET",
                false,
                Message::SimReset,
                t,
            ));
    }

    col = col
        .push(rule::horizontal(1).style(t.hairline()))
        .push(section_lbl("CAMERA & VIEW", t))
        .push(menu_btn(
            "Reset Orbit & Zoom (45°)",
            "R",
            false,
            Message::CameraReset,
            t,
        ))
        .push(menu_btn(
            "Pivot +90° CW",
            "E",
            false,
            Message::CameraNudgeYaw(90),
            t,
        ))
        .push(menu_btn(
            "Pivot -90° CCW",
            "Q",
            false,
            Message::CameraNudgeYaw(-90),
            t,
        ))
        .push(menu_btn(
            if state.projection == GraphProjection::Isometric {
                "Switch to 2D Schematic"
            } else {
                "Switch to 2.5D Isometric"
            },
            "V",
            false,
            Message::ToggleProjection,
            t,
        ))
        .push(menu_btn(
            if state.animations_enabled {
                "Pause Motion"
            } else {
                "Resume Motion"
            },
            "SPACE",
            false,
            Message::ToggleAnimations,
            t,
        ));

    let target_name = clip_short(&context_target_name(state, menu.target_urn.as_deref()), 17);
    col = col
        .push(rule::horizontal(1).style(t.hairline()))
        .push(section_lbl("TARGET", t))
        .push(menu_btn(
            format!("Diff {target_name}"),
            "READ",
            false,
            Message::TriggerDiff,
            t,
        ))
        .push(menu_btn(
            format!("Reconcile {target_name}"),
            "APPLY",
            false,
            Message::RequestReconcile,
            t,
        ))
        .push(rule::horizontal(1).style(t.hairline()))
        .push(menu_btn(
            "Inspect Live Host (Fabric)",
            "HOST",
            false,
            Message::SwitchScene(Some("live-host".into())),
            t,
        ));

    if state.demo_mode {
        col = col
            .push(menu_btn(
                "Showcase: Homelab HA",
                "SCENE",
                false,
                Message::SwitchScene(Some("campus-ha".into())),
                t,
            ))
            .push(menu_btn(
                "Showcase: 12 Asset Kit",
                "KIT",
                false,
                Message::SwitchScene(Some("asset-gallery".into())),
                t,
            ));
    }
    col.into()
}

fn section_lbl<'a>(title: &'static str, t: &'a MaterialTokens) -> Element<'a, Message> {
    container(text(title).font(FONT_MONO).size(9).color(t.ink_muted))
        .padding([SPACE_XS as f32, 6.0])
        .into()
}

fn menu_btn<'a>(
    label: impl Into<String>,
    hint: &'static str,
    highlight: bool,
    msg: Message,
    t: &'a MaterialTokens,
) -> Element<'a, Message> {
    let fg = if highlight { t.accent } else { t.ink_primary };
    let content = iced::widget::row![
        text(label.into())
            .font(FONT_UI)
            .size(11)
            .color(fg)
            .width(Length::Fill),
        text(hint).font(FONT_MONO).size(9).color(t.ink_muted),
    ]
    .align_y(iced::Alignment::Center);
    button(content)
        .width(Length::Fill)
        .padding([4.5, 7.0])
        .style(t.row_btn(false))
        .on_press(msg)
        .into()
}

fn clip_short(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
