use std::{
    hash::{
        Hash,
        Hasher,
    },
    ops::Deref,
    rc::Rc,
};

/// Converts a nominal font size into a platform-adjusted logical size.
pub type FontSizeConverter = Rc<dyn Fn(f32) -> f32>;

#[derive(Clone, Copy)]
pub(crate) struct TextScale<'a> {
    pub scale_factor: f64,
    pub converter: Option<&'a FontSizeConverter>,
    /// Patch: the window's own text size on top of the platform's. See `crate::text_scale`.
    pub text_scale: f32,
}

impl TextScale<'_> {
    pub fn physical_font_size(self, size: FontSize) -> f32 {
        let nominal_size = f32::from(size);
        let logical_size = self
            .converter
            .map_or(nominal_size, |convert| convert(nominal_size));
        logical_size * self.text_scale * self.scale_factor as f32
    }
}

/// Font size in logical pixels.
///
/// Defaults to `16`.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(from = "f32"))]
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct FontSize(f32);

impl Default for FontSize {
    fn default() -> Self {
        FontSize(16.0)
    }
}

impl Hash for FontSize {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let bits = if self.0 == 0.0 { 0 } else { self.0.to_bits() };
        bits.hash(state);
    }
}

impl From<i32> for FontSize {
    fn from(value: i32) -> Self {
        FontSize(value as f32)
    }
}

impl From<f32> for FontSize {
    fn from(value: f32) -> Self {
        if value.is_finite() {
            FontSize(value)
        } else {
            Self::default()
        }
    }
}

impl From<FontSize> for f32 {
    fn from(value: FontSize) -> Self {
        value.0
    }
}

impl Deref for FontSize {
    type Target = f32;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
