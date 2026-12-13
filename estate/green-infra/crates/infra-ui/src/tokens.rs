use iced::widget::{button, container, markdown, rule, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme, padding, theme};

pub const FONT_UI: Font = Font::DEFAULT;
pub const FONT_MONO: Font = Font::MONOSPACE;
pub const SPACE_XS: u32 = 4;
pub const SPACE_SM: u32 = 8;
pub const SPACE_MD: u32 = 12;
pub const SPACE_LG: u32 = 16;
pub const RADIUS_SM: f32 = 4.0;
pub const TOPBAR_HEIGHT: f32 = 40.0;
pub const RAIL_WIDTH: f32 = 196.0;
pub const INSPECTOR_WIDTH: f32 = 224.0;
pub const PALETTE_WIDTH: f32 = 560.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    WarmPaper,
    ObsidianSlate,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::WarmPaper => "Paper",
            Self::ObsidianSlate => "Slate",
        }
    }
    pub fn toggle(self) -> Self {
        match self {
            Self::WarmPaper => Self::ObsidianSlate,
            Self::ObsidianSlate => Self::WarmPaper,
        }
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}
const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color::from_rgba(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a)
}
pub fn with_alpha(c: Color, alpha: f32) -> Color {
    Color::from_rgba(c.r, c.g, c.b, alpha.clamp(0.0, 1.0))
}
pub fn blend(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let u = 1.0 - t;
    Color::from_rgba(
        a.r * u + b.r * t,
        a.g * u + b.g * t,
        a.b * u + b.b * t,
        a.a * u + b.a * t,
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialTokens {
    pub canvas: Color,
    pub rail: Color,
    pub surface_hover: Color,
    pub surface_selected: Color,
    pub scrim: Color,
    pub border_subtle: Color,
    pub border_active: Color,
    pub ink_primary: Color,
    pub ink_secondary: Color,
    pub ink_muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub cta_ink: Color,
    pub instrument_cool: Color,
    pub status_ok: Color,
    pub status_warn: Color,
    pub status_err: Color,
    pub status_idle: Color,
}

static WARM_PAPER_STATIC: MaterialTokens = MaterialTokens::warm_paper();
static OBSIDIAN_SLATE_STATIC: MaterialTokens = MaterialTokens::obsidian_slate();

impl MaterialTokens {
    pub fn static_for_mode(mode: ThemeMode) -> &'static Self {
        match mode {
            ThemeMode::WarmPaper => &WARM_PAPER_STATIC,
            ThemeMode::ObsidianSlate => &OBSIDIAN_SLATE_STATIC,
        }
    }

    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::WarmPaper => Self::warm_paper(),
            ThemeMode::ObsidianSlate => Self::obsidian_slate(),
        }
    }

    pub const fn warm_paper() -> Self {
        Self {
            canvas: rgb(0xF6, 0xF2, 0xEA),
            rail: rgb(0xED, 0xE7, 0xDC),
            surface_hover: rgb(0xE5, 0xDD, 0xD0),
            surface_selected: rgb(0xDD, 0xD4, 0xC4),
            scrim: rgba(0x1F, 0x1D, 0x1A, 0.36),
            border_subtle: rgb(0xD4, 0xCB, 0xBF),
            border_active: rgb(0x8F, 0x84, 0x74),
            ink_primary: rgb(0x1F, 0x1D, 0x1A),
            ink_secondary: rgb(0x3A, 0x35, 0x2E),
            ink_muted: rgb(0x59, 0x52, 0x47),
            accent: rgb(0x14, 0x59, 0x2F),
            accent_hover: rgb(0x1B, 0x6E, 0x3B),
            cta_ink: rgb(0xFB, 0xF9, 0xF5),
            instrument_cool: rgb(0x1D, 0x5C, 0x8A),
            status_ok: rgb(0x14, 0x59, 0x2F),
            status_warn: rgb(0x9A, 0x4A, 0x06),
            status_err: rgb(0x99, 0x1B, 0x1B),
            status_idle: rgb(0x59, 0x52, 0x47),
        }
    }

    pub const fn obsidian_slate() -> Self {
        Self {
            canvas: rgb(0x11, 0x13, 0x16),
            rail: rgb(0x17, 0x1A, 0x1F),
            surface_hover: rgb(0x1E, 0x22, 0x29),
            surface_selected: rgb(0x24, 0x2A, 0x34),
            scrim: rgba(0x09, 0x0B, 0x0E, 0.72),
            border_subtle: rgb(0x27, 0x2C, 0x35),
            border_active: rgb(0x3D, 0x46, 0x56),
            ink_primary: rgb(0xEA, 0xEC, 0xEF),
            ink_secondary: rgb(0xC5, 0xCB, 0xD6),
            ink_muted: rgb(0x9A, 0xA3, 0xB0),
            accent: rgb(0x34, 0xD3, 0x99),
            accent_hover: rgb(0x4D, 0xDF, 0xA9),
            cta_ink: rgb(0x0A, 0x12, 0x0F),
            instrument_cool: rgb(0x60, 0xA5, 0xFA),
            status_ok: rgb(0x34, 0xD3, 0x99),
            status_warn: rgb(0xF5, 0x9E, 0x0B),
            status_err: rgb(0xF8, 0x71, 0x71),
            status_idle: rgb(0x9A, 0xA3, 0xB0),
        }
    }

    pub fn iced_theme(&self, mode: ThemeMode) -> Theme {
        let name = match mode {
            ThemeMode::WarmPaper => "green-infra Warm Paper",
            ThemeMode::ObsidianSlate => "green-infra Obsidian Slate",
        };
        Theme::custom(
            name,
            theme::Palette {
                background: self.canvas,
                text: self.ink_primary,
                primary: self.accent,
                success: self.status_ok,
                warning: self.status_warn,
                danger: self.status_err,
            },
        )
    }

    pub fn markdown_style(&self) -> markdown::Style {
        markdown::Style {
            font: FONT_UI,
            inline_code_padding: padding::left(4).right(4),
            inline_code_highlight: markdown::Highlight {
                background: Background::Color(self.surface_selected),
                border: Border {
                    color: self.border_subtle,
                    width: 1.0,
                    radius: RADIUS_SM.into(),
                },
            },
            inline_code_color: self.ink_primary,
            inline_code_font: FONT_MONO,
            code_block_font: FONT_MONO,
            link_color: self.instrument_cool,
        }
    }

    pub fn canvas_container(&self) -> impl Fn(&Theme) -> container::Style + Copy {
        let t = *self;
        move |_| flat_box(t.ink_primary, t.canvas, Border::default())
    }
    pub fn rail_container(&self) -> impl Fn(&Theme) -> container::Style + Copy {
        let t = *self;
        move |_| flat_box(t.ink_primary, t.rail, Border::default())
    }
    pub fn bordered_panel(&self, active: bool) -> impl Fn(&Theme) -> container::Style + Copy {
        let t = *self;
        move |_| {
            flat_box(
                t.ink_primary,
                t.rail,
                Border {
                    color: if active {
                        t.border_active
                    } else {
                        t.border_subtle
                    },
                    width: 1.0,
                    radius: RADIUS_SM.into(),
                },
            )
        }
    }
    pub fn scrim_container(&self) -> impl Fn(&Theme) -> container::Style + Copy {
        let t = *self;
        move |_| flat_box(t.ink_primary, t.scrim, Border::default())
    }
    pub fn hairline(&self) -> impl Fn(&Theme) -> rule::Style + Copy {
        let color = self.border_subtle;
        move |_| rule::Style {
            color,
            radius: 0.0.into(),
            fill_mode: rule::FillMode::Full,
            snap: true,
        }
    }
    pub fn primary_cta(&self) -> impl Fn(&Theme, button::Status) -> button::Style + Copy {
        let t = *self;
        move |_, status| {
            let bg = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                t.accent_hover
            } else {
                t.accent
            };
            flat_button(Some(bg), t.cta_ink, bg, 1.0)
        }
    }
    pub fn secondary_btn(&self) -> impl Fn(&Theme, button::Status) -> button::Style + Copy {
        let t = *self;
        move |_, status| {
            let bg = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                t.surface_hover
            } else {
                t.rail
            };
            flat_button(Some(bg), t.ink_primary, t.border_subtle, 1.0)
        }
    }
    pub fn row_btn(
        &self,
        selected: bool,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + Copy {
        let t = *self;
        move |_, status| {
            let bg = if selected {
                Some(t.surface_selected)
            } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                Some(t.surface_hover)
            } else {
                None
            };
            let fg = if selected {
                t.ink_primary
            } else {
                t.ink_secondary
            };
            let (bc, bw) = if selected {
                (t.border_active, 1.0)
            } else {
                (Color::TRANSPARENT, 0.0)
            };
            flat_button(bg, fg, bc, bw)
        }
    }
    pub fn tab_btn(&self, active: bool) -> impl Fn(&Theme, button::Status) -> button::Style + Copy {
        let t = *self;
        move |_, status| {
            let bg = if active {
                Some(t.surface_selected)
            } else if matches!(status, button::Status::Hovered) {
                Some(t.surface_hover)
            } else {
                None
            };
            let fg = if active { t.ink_primary } else { t.ink_muted };
            let (bc, bw) = if active {
                (t.border_active, 1.0)
            } else {
                (Color::TRANSPARENT, 0.0)
            };
            flat_button(bg, fg, bc, bw)
        }
    }
    pub fn palette_input(&self) -> impl Fn(&Theme, text_input::Status) -> text_input::Style + Copy {
        let t = *self;
        move |_, _| text_input::Style {
            background: Background::Color(t.canvas),
            border: Border {
                color: t.border_active,
                width: 1.0,
                radius: RADIUS_SM.into(),
            },
            icon: t.ink_muted,
            placeholder: t.ink_muted,
            value: t.ink_primary,
            selection: t.surface_selected,
        }
    }
    pub fn iso_top_face(&self, tint: Color, selected: bool) -> Color {
        blend(self.canvas, tint, if selected { 0.22 } else { 0.08 })
    }
    pub fn iso_left_face(&self, tint: Color, selected: bool) -> Color {
        blend(self.rail, tint, if selected { 0.30 } else { 0.14 })
    }
    pub fn iso_right_face(&self, tint: Color, selected: bool) -> Color {
        blend(
            self.surface_selected,
            tint,
            if selected { 0.38 } else { 0.20 },
        )
    }
    pub fn iso_slab_top(&self, tint: Color) -> Color {
        blend(self.canvas, tint, 0.055)
    }
    pub fn iso_slab_side(&self, tint: Color, right: bool) -> Color {
        blend(self.rail, tint, if right { 0.22 } else { 0.12 })
    }
    pub fn tint_color(&self, tint: iso_diagram::model::Tint) -> Color {
        use iso_diagram::model::Tint;
        match tint {
            Tint::Pine => self.status_ok,
            Tint::Amber => self.status_warn,
            Tint::Crimson => self.status_err,
            Tint::Cobalt => self.instrument_cool,
            Tint::Plum => self.accent,
            Tint::Sage => blend(self.status_ok, self.instrument_cool, 0.45),
            Tint::Slate => self.ink_secondary,
        }
    }
    pub fn resolve_tone(
        &self,
        tone: iso_diagram::assets::Tone,
        tint: Color,
        status_color: Color,
        selected: bool,
    ) -> Color {
        use iso_diagram::assets::Tone;
        match tone {
            Tone::ShadowSoft => with_alpha(self.scrim, 0.065),
            Tone::Shadow => with_alpha(self.scrim, 0.125),
            Tone::ShadowCore => with_alpha(self.scrim, 0.21),
            Tone::Top => blend(self.canvas, tint, if selected { 0.16 } else { 0.05 }),
            Tone::Left => blend(self.rail, tint, if selected { 0.24 } else { 0.10 }),
            Tone::Right => blend(
                self.surface_selected,
                tint,
                if selected { 0.34 } else { 0.18 },
            ),
            Tone::AccentTop => blend(self.canvas, tint, if selected { 0.85 } else { 0.68 }),
            Tone::AccentSide => blend(self.rail, tint, if selected { 0.90 } else { 0.78 }),
            Tone::MetalLight => blend(self.canvas, self.border_active, 0.34),
            Tone::MetalDark => blend(self.rail, self.ink_secondary, 0.56),
            Tone::Dark => blend(self.ink_primary, self.rail, 0.16),
            Tone::Outline => with_alpha(self.ink_primary, if selected { 0.92 } else { 0.62 }),
            Tone::Led => status_color,
        }
    }
    pub fn steam_card(&self) -> impl Fn(&Theme) -> container::Style + Copy {
        let t = *self;
        move |_| {
            flat_box(
                t.ink_primary,
                blend(t.canvas, t.rail, 0.48),
                Border {
                    color: t.border_subtle,
                    width: 1.0,
                    radius: RADIUS_SM.into(),
                },
            )
        }
    }
    pub fn steam_hero_band(&self) -> impl Fn(&Theme) -> container::Style + Copy {
        let t = *self;
        move |_| {
            flat_box(
                t.ink_primary,
                blend(t.canvas, t.rail, 0.58),
                Border {
                    color: t.border_subtle,
                    width: 1.0,
                    radius: RADIUS_SM.into(),
                },
            )
        }
    }
    pub fn accent_bar(&self, color: Color) -> impl Fn(&Theme) -> container::Style + Copy {
        let fg = self.ink_primary;
        move |_| flat_box(fg, color, Border::default())
    }
    pub fn steam_pill(
        &self,
        active: bool,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + Copy {
        let t = *self;
        move |_, status| {
            let bg = if active {
                t.surface_selected
            } else if matches!(status, button::Status::Hovered) {
                t.surface_hover
            } else {
                t.canvas
            };
            let fg = if active { t.ink_primary } else { t.ink_muted };
            let bc = if active { t.accent } else { t.border_subtle };
            flat_button(Some(bg), fg, bc, 1.0)
        }
    }
    pub fn steam_nav_btn(
        &self,
        active: bool,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + Copy {
        let t = *self;
        move |_, status| {
            let bg = if matches!(status, button::Status::Hovered) {
                Some(t.surface_hover)
            } else if active {
                Some(blend(t.rail, t.surface_selected, 0.45))
            } else {
                None
            };
            let fg = if active { t.ink_primary } else { t.ink_muted };
            flat_button(bg, fg, Color::TRANSPARENT, 0.0)
        }
    }
}

fn flat_box(fg: Color, bg: Color, border: Border) -> container::Style {
    container::Style {
        text_color: Some(fg),
        background: Some(Background::Color(bg)),
        border,
        shadow: Shadow::default(),
        snap: true,
    }
}
fn flat_button(bg: Option<Color>, fg: Color, border_color: Color, width: f32) -> button::Style {
    button::Style {
        background: bg.map(Background::Color),
        text_color: fg,
        border: Border {
            color: border_color,
            width,
            radius: RADIUS_SM.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn contrast_ratio(fg: Color, bg: Color) -> f32 {
    let (l1, l2) = (relative_luminance(fg), relative_luminance(bg));
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}
fn relative_luminance(c: Color) -> f32 {
    fn lin(ch: f32) -> f32 {
        if ch <= 0.03928 {
            ch / 12.92
        } else {
            ((ch + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

#[cfg(test)]
mod floor_gates {
    use super::*;

    fn assert_palette_floor(t: MaterialTokens, label: &str) {
        assert!(
            contrast_ratio(t.ink_primary, t.canvas) >= 7.0,
            "{label}: primary on canvas"
        );
        assert!(
            contrast_ratio(t.ink_primary, t.rail) >= 7.0,
            "{label}: primary on rail"
        );
        assert!(
            contrast_ratio(t.ink_primary, t.surface_selected) >= 7.0,
            "{label}: primary on selected"
        );
        assert!(
            contrast_ratio(t.ink_secondary, t.canvas) >= 7.0,
            "{label}: secondary on canvas"
        );
        assert!(
            contrast_ratio(t.ink_muted, t.canvas) >= 4.5,
            "{label}: muted on canvas"
        );
        assert!(
            contrast_ratio(t.ink_muted, t.rail) >= 4.5,
            "{label}: muted on rail"
        );
        assert!(
            contrast_ratio(t.ink_muted, t.surface_selected) >= 4.5,
            "{label}: muted on selected"
        );
        assert!(
            contrast_ratio(t.accent, t.canvas) >= 4.5,
            "{label}: accent on canvas"
        );
        assert!(
            contrast_ratio(t.cta_ink, t.accent) >= 7.0,
            "{label}: cta_ink on accent"
        );
        assert!(
            contrast_ratio(t.instrument_cool, t.canvas) >= 4.5,
            "{label}: cool on canvas"
        );
        assert!(
            contrast_ratio(t.instrument_cool, t.rail) >= 4.5,
            "{label}: cool on rail"
        );
        assert!(
            contrast_ratio(t.status_ok, t.rail) >= 4.5,
            "{label}: ok on rail"
        );
        assert!(
            contrast_ratio(t.status_warn, t.rail) >= 4.5,
            "{label}: warn on rail"
        );
        assert!(
            contrast_ratio(t.status_err, t.rail) >= 4.5,
            "{label}: err on rail"
        );
        assert!(
            contrast_ratio(t.status_idle, t.rail) >= 4.5,
            "{label}: idle on rail"
        );
    }

    #[test]
    fn wcag_contrast_floor_holds_across_warm_paper_and_obsidian_slate() {
        assert_palette_floor(MaterialTokens::warm_paper(), "WarmPaper");
        assert_palette_floor(MaterialTokens::obsidian_slate(), "ObsidianSlate");
    }
}
