use std::hash::{
    Hash,
    Hasher,
};

use freya_engine::prelude::{
    Decoration,
    SkTextDecoration,
    SkTextDecorationMode,
    SkTextDecorationStyle,
    TextStyle,
};

use crate::style::color::Color;

/// The position of a line relative to the text.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Copy, Clone, Hash, PartialEq, Eq, Default)]
pub(crate) enum TextDecorationKind {
    #[default]
    None,
    Underline,
    Overline,
    LineThrough,
}

/// The pattern of a text decoration.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Copy, Clone, Hash, PartialEq, Eq, Default)]
pub enum TextDecorationStyle {
    #[default]
    Solid,
    Double,
    Dotted,
    Dashed,
    Wavy,
}

/// Whether an underline can cross descenders.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Copy, Clone, Hash, PartialEq, Eq, Default)]
pub enum TextDecorationMode {
    /// Allow the line to cross glyphs.
    #[default]
    Through,
    /// Let Skia leave gaps where the underline meets glyphs. Does not affect wavy lines.
    Gaps,
}

/// A line drawn through, under or over text.
///
/// By default the line uses the text color and Skia's font-based thickness.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct TextDecoration {
    kind: TextDecorationKind,
    style: TextDecorationStyle,
    mode: TextDecorationMode,
    color: Option<Color>,
    thickness_multiplier: Option<f32>,
}

#[allow(non_upper_case_globals)]
impl TextDecoration {
    pub const None: Self = Self::none();
    pub const Underline: Self = Self::underline();
    pub const Overline: Self = Self::overline();
    pub const LineThrough: Self = Self::line_through();
}

impl TextDecoration {
    /// Removes an inherited decoration.
    pub const fn none() -> Self {
        Self::new(TextDecorationKind::None)
    }

    pub const fn underline() -> Self {
        Self::new(TextDecorationKind::Underline)
    }

    pub const fn overline() -> Self {
        Self::new(TextDecorationKind::Overline)
    }

    pub const fn line_through() -> Self {
        Self::new(TextDecorationKind::LineThrough)
    }

    const fn new(kind: TextDecorationKind) -> Self {
        Self {
            kind,
            style: TextDecorationStyle::Solid,
            mode: TextDecorationMode::Through,
            color: None,
            thickness_multiplier: None,
        }
    }

    pub const fn style(mut self, style: TextDecorationStyle) -> Self {
        self.style = style;
        self
    }

    pub const fn mode(mut self, mode: TextDecorationMode) -> Self {
        self.mode = mode;
        self
    }

    /// Overrides the text color for the decoration. Transparent black uses the text color.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// Scales Skia's font-based thickness.
    /// `1.0` and nonpositive or nonfinite values use the default thickness.
    pub fn thickness_multiplier(mut self, multiplier: f32) -> Self {
        self.thickness_multiplier = Self::valid_multiplier(multiplier);
        self
    }

    pub(crate) fn kind(self) -> TextDecorationKind {
        self.kind
    }

    pub(crate) fn line_style(self) -> TextDecorationStyle {
        self.style
    }

    pub(crate) fn line_color(self) -> Option<Color> {
        self.color.filter(|color| *color != Color::TRANSPARENT)
    }

    pub fn pretty(&self) -> String {
        match self.kind {
            TextDecorationKind::None => "none",
            TextDecorationKind::Underline => "underline",
            TextDecorationKind::Overline => "overline",
            TextDecorationKind::LineThrough => "line-through",
        }
        .to_string()
    }

    pub(crate) fn apply_to_text_style(self, text_style: &mut TextStyle) {
        let font_size = text_style.font_size();
        if self.kind == TextDecorationKind::None || !font_size.is_finite() || font_size <= 0.0 {
            return;
        }

        text_style.set_decoration(&Decoration {
            ty: self.into(),
            mode: match self.mode {
                TextDecorationMode::Through => SkTextDecorationMode::Through,
                TextDecorationMode::Gaps => SkTextDecorationMode::Gaps,
            },
            color: self.line_color().unwrap_or(Color::TRANSPARENT).into(),
            style: match self.style {
                TextDecorationStyle::Solid => SkTextDecorationStyle::Solid,
                TextDecorationStyle::Double => SkTextDecorationStyle::Double,
                TextDecorationStyle::Dotted => SkTextDecorationStyle::Dotted,
                TextDecorationStyle::Dashed => SkTextDecorationStyle::Dashed,
                TextDecorationStyle::Wavy => SkTextDecorationStyle::Wavy,
            },
            ..Decoration::default()
        });
        if let Some(multiplier) = self.thickness_multiplier.and_then(Self::valid_multiplier) {
            text_style.set_decoration_thickness_multiplier(multiplier);
        }
    }

    fn valid_multiplier(multiplier: f32) -> Option<f32> {
        (multiplier.is_finite() && multiplier > 0.0).then_some(multiplier)
    }
}

impl Default for TextDecoration {
    fn default() -> Self {
        Self::none()
    }
}

impl Hash for TextDecoration {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.style.hash(state);
        self.mode.hash(state);
        self.color.hash(state);
        self.thickness_multiplier
            .and_then(Self::valid_multiplier)
            .map(f32::to_bits)
            .hash(state);
    }
}

impl From<TextDecoration> for SkTextDecoration {
    fn from(value: TextDecoration) -> Self {
        match value.kind {
            TextDecorationKind::None => Self::NO_DECORATION,
            TextDecorationKind::Underline => Self::UNDERLINE,
            TextDecorationKind::Overline => Self::OVERLINE,
            TextDecorationKind::LineThrough => Self::LINE_THROUGH,
        }
    }
}
