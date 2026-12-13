use crate::model::{AppState, Message};
use crate::snapshot::{TargetSnapshot, format_cents, format_opt_drift, format_opt_ms};
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, SPACE_MD, SPACE_SM, SPACE_XS};
use iced::widget::{column, container, markdown, rich_text, row, rule, scrollable, text};
use iced::{Alignment, Element, Length, Theme};

struct PaperMarkdownViewer<'a> {
    tokens: &'a MaterialTokens,
}

impl<'a> markdown::Viewer<'a, Message, Theme, iced::Renderer> for PaperMarkdownViewer<'a> {
    fn on_link_click(url: markdown::Uri) -> Message {
        Message::RunbookLinkClicked(url)
    }

    fn code_block(
        &self,
        settings: markdown::Settings,
        _language: Option<&'a str>,
        _code: &'a str,
        lines: &'a [markdown::Text],
    ) -> Element<'a, Message, Theme, iced::Renderer> {
        let block = column(lines.iter().map(|line| {
            rich_text(line.spans(settings.style))
                .on_link_click(Self::on_link_click)
                .font(settings.style.code_block_font)
                .size(settings.code_size)
                .into()
        }))
        .spacing(2);
        container(
            scrollable(container(block).padding(SPACE_SM as f32)).direction(
                scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::default().width(4).scroller_width(4),
                ),
            ),
        )
        .width(Length::Fill)
        .padding(SPACE_XS as f32)
        .style(self.tokens.bordered_panel(false))
        .into()
    }
}

pub fn overview_tab<'a>(
    state: &'a AppState,
    t: &'a TargetSnapshot,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    crate::view_dashboard::overview_dashboard(state, t, tokens)
}

pub(crate) fn selected_spec_card<'a>(
    t: &'a TargetSnapshot,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let roles = if t.iam_roles.is_empty() {
        "none".to_owned()
    } else {
        t.iam_roles.join(", ")
    };
    container(
        column![
            text(format!("SELECTED ASSET · {}", t.urn))
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted),
            kv_row("Last apply", format_opt_ms(t.last_apply_ms), tokens),
            kv_row("Drift", format_opt_drift(t.drift_count), tokens),
            kv_row(
                "Endpoint",
                t.endpoint.clone().unwrap_or_else(|| "—".into()),
                tokens
            ),
            kv_row("Latency", format_opt_ms(t.latency_ms), tokens),
            kv_row("Monthly cost", format_cents(t.monthly_cents), tokens),
            kv_row(
                "External IPv6",
                if t.external_ipv6 {
                    "yes (sole ingress)"
                } else {
                    "no (internal-only)"
                }
                .into(),
                tokens
            ),
            kv_row(
                "LLM secrets",
                if t.allow_llm_secrets {
                    "allowed (LoadCredential)"
                } else {
                    "forbidden"
                }
                .into(),
                tokens
            ),
            kv_row("IAM roles", roles, tokens),
            rule::horizontal(1).style(tokens.hairline()),
            text("DESCRIPTION")
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted),
            text(t.description.as_str())
                .font(FONT_UI)
                .size(12)
                .color(tokens.ink_secondary),
        ]
        .spacing(SPACE_XS),
    )
    .width(Length::Fill)
    .padding(SPACE_MD as f32)
    .style(tokens.steam_card())
    .into()
}

pub(crate) fn kv_row<'a>(
    label: &'static str,
    value: String,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    row![
        text(label)
            .font(FONT_UI)
            .size(11)
            .color(tokens.ink_muted)
            .width(Length::Fixed(128.0)),
        text(value)
            .font(FONT_MONO)
            .size(12)
            .color(tokens.ink_primary),
    ]
    .spacing(SPACE_SM)
    .align_y(Alignment::Center)
    .into()
}

pub fn manifest_tab<'a>(
    state: &'a AppState,
    t: &'a TargetSnapshot,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let runbook_el: Element<'a, Message> = match &state.loaded_runbook {
        Some(rb) => {
            let settings = markdown::Settings::with_text_size(14, tokens.markdown_style());
            let viewer = PaperMarkdownViewer { tokens };
            column![
                text(format!("LINKED RUNBOOK ({})", rb.key))
                    .font(FONT_UI)
                    .size(11)
                    .color(tokens.ink_muted),
                container(markdown::view_with(&rb.items, settings, &viewer))
                    .width(Length::Fill)
                    .padding(SPACE_MD as f32)
                    .style(tokens.bordered_panel(false)),
            ]
            .spacing(SPACE_XS)
            .into()
        }
        None => column![
            text("LINKED RUNBOOK")
                .font(FONT_UI)
                .size(11)
                .color(tokens.ink_muted),
            text("Loading local Markdown runbook...")
                .font(FONT_UI)
                .size(13)
                .color(tokens.ink_muted),
        ]
        .spacing(SPACE_XS)
        .into(),
    };

    column![
        runbook_el,
        text("DECLARATIVE SPEC")
            .font(FONT_UI)
            .size(11)
            .color(tokens.ink_muted),
        container(
            text(t.manifest_json.as_str())
                .font(FONT_MONO)
                .size(12)
                .color(tokens.ink_secondary),
        )
        .width(Length::Fill)
        .padding(SPACE_MD as f32)
        .style(tokens.bordered_panel(false)),
    ]
    .spacing(SPACE_MD)
    .into()
}

pub fn logs_tab<'a>(
    state: &'a AppState,
    t: &'a TargetSnapshot,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let mut col = column![
        crate::view_fabric::view_fabric_telemetry_panel(
            state.fabric.as_ref(),
            &state.active_blame_resource,
            state.active_blame.as_ref(),
            tokens,
        ),
        text(format!(
            "EVENTS FOR {} (ALL CLUSTER: {})",
            t.urn,
            state.snapshot.logs.len()
        ))
        .font(FONT_UI)
        .size(11)
        .color(tokens.ink_muted),
    ]
    .spacing(SPACE_SM);

    if state.snapshot.logs.is_empty() {
        col = col.push(
            text("No WAL or session events recorded yet. Press Diff, Reconcile, or Live Probe.")
                .font(FONT_UI)
                .size(12)
                .color(tokens.ink_muted),
        );
    } else {
        for entry in state.snapshot.logs.iter().take(64) {
            let color = if entry.urn == t.urn {
                tokens.ink_primary
            } else {
                tokens.ink_muted
            };
            col = col.push(
                text(format!(
                    "[{}] {:7} {}  {}",
                    entry.timestamp, entry.level, entry.urn, entry.message
                ))
                .font(FONT_MONO)
                .size(12)
                .color(color),
            );
        }
    }
    col.into()
}
