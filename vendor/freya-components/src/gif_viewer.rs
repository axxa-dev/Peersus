use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{
        Hash,
        Hasher,
    },
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use anyhow::Context;
use bytes::Bytes;
use freya_core::{
    elements::image::{
        ImageData,
        ImageHandle,
    },
    integration::*,
    prelude::*,
};
use freya_engine::prelude::{
    AlphaType,
    Color,
    ColorType,
    Data,
    ISize,
    ImageInfo,
    Rect,
    raster_from_data,
    raster_n32_premul,
};
use gif::DisposalMethod;
#[cfg(feature = "remote-asset")]
use url::Url;

use crate::{
    cache::*,
    loader::CircularLoader,
};

/// ### URI
///
/// Good to load remote GIFs.
///
/// > Needs the `remote-asset` feature enabled.
///
/// ```rust
/// # use freya::prelude::*;
/// let source: GifSource =
///     "https://media0.giphy.com/media/v1.Y2lkPTc5MGI3NjExeXh5YWhscmo0YmF3OG1oMmpnMzBnbXFjcDR5Y2xoODE2ZnRpc2FhZiZlcD12MV9pbnRlcm5hbF9naWZfYnlfaWQmY3Q9Zw/HTZVeK0esRjyw/giphy.gif"
///         .into();
/// ```
///
/// ### Path
///
/// Good for dynamic loading.
///
/// ```rust
/// # use freya::prelude::*;
/// # use std::path::PathBuf;
/// let source: GifSource = PathBuf::from("./examples/frog_typing.gif").into();
/// ```
/// ### Raw bytes
///
/// Good for embedded GIFs.
///
/// ```rust
/// # use freya::prelude::*;
/// let source: GifSource = (
///     "frog-typing",
///     include_bytes!("../../../examples/frog_typing.gif"),
/// )
///     .into();
/// ```
#[derive(PartialEq, Clone)]
pub enum GifSource {
    /// Remote GIF loaded from a URI.
    ///
    /// Requires the `remote-asset` feature.
    #[cfg(feature = "remote-asset")]
    Uri(Url),

    Path(PathBuf),

    Bytes(u64, Bytes),
}

impl From<(&'static str, Bytes)> for GifSource {
    fn from((id, bytes): (&'static str, Bytes)) -> Self {
        let mut hasher = DefaultHasher::default();
        id.hash(&mut hasher);
        Self::Bytes(hasher.finish(), bytes)
    }
}

impl From<(&'static str, &'static [u8])> for GifSource {
    fn from((id, bytes): (&'static str, &'static [u8])) -> Self {
        let mut hasher = DefaultHasher::default();
        id.hash(&mut hasher);
        Self::Bytes(hasher.finish(), Bytes::from_static(bytes))
    }
}

impl<const N: usize> From<(&'static str, &'static [u8; N])> for GifSource {
    fn from((id, bytes): (&'static str, &'static [u8; N])) -> Self {
        let mut hasher = DefaultHasher::default();
        id.hash(&mut hasher);
        Self::Bytes(hasher.finish(), Bytes::from_static(bytes))
    }
}

#[cfg(feature = "remote-asset")]
impl From<Url> for GifSource {
    fn from(uri: Url) -> Self {
        Self::Uri(uri)
    }
}

#[cfg(feature = "remote-asset")]
impl From<&'static str> for GifSource {
    fn from(src: &'static str) -> Self {
        Self::Uri(Url::parse(src).expect("Invalid URL"))
    }
}

impl From<PathBuf> for GifSource {
    fn from(path: PathBuf) -> Self {
        Self::Path(path)
    }
}

impl Hash for GifSource {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            #[cfg(feature = "remote-asset")]
            Self::Uri(uri) => uri.hash(state),
            Self::Path(path) => path.hash(state),
            Self::Bytes(id, _) => id.hash(state),
        }
    }
}

impl GifSource {
    async fn load(self) -> anyhow::Result<DecodedGifFrames> {
        match self {
            #[cfg(feature = "remote-asset")]
            Self::Uri(uri) => {
                let bytes = crate::http::fetch(uri).await?;
                thread(move || DecodedGifFrames::decode(bytes)).await
            }
            Self::Path(path) => {
                thread(move || DecodedGifFrames::decode(Bytes::from(fs::read(path)?))).await
            }
            Self::Bytes(_, bytes) => thread(move || DecodedGifFrames::decode(bytes)).await,
        }
    }
}

/// GIF viewer component.
///
/// # Example
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     let source: GifSource =
///         "https://media0.giphy.com/media/v1.Y2lkPTc5MGI3NjExeXh5YWhscmo0YmF3OG1oMmpnMzBnbXFjcDR5Y2xoODE2ZnRpc2FhZiZlcD12MV9pbnRlcm5hbF9naWZfYnlfaWQmY3Q9Zw/HTZVeK0esRjyw/giphy.gif"
///             .into();
///
///     GifViewer::new(source)
/// }
/// ```
///
/// See the [interactive components demo](https://freyaui.dev/demo).
#[derive(PartialEq)]
pub struct GifViewer {
    source: GifSource,
    asset_age: AssetAge,

    layout: LayoutData,
    image_data: ImageData,
    accessibility: AccessibilityData,

    key: DiffKey,
}

impl GifViewer {
    pub fn new(source: impl Into<GifSource>) -> Self {
        GifViewer {
            source: source.into(),
            asset_age: AssetAge::default(),
            layout: LayoutData::default(),
            image_data: ImageData::default(),
            accessibility: AccessibilityData::default(),
            key: DiffKey::None,
        }
    }

    /// Customize how long the decoded GIF frames remain cached after no longer being used.
    ///
    /// Defaults to [`AssetAge::default`] (1h).
    pub fn asset_age(mut self, asset_age: impl Into<AssetAge>) -> Self {
        self.asset_age = asset_age.into();
        self
    }

    fn asset_configuration(&self) -> AssetConfiguration {
        AssetConfiguration::new(("gif", &self.source), self.asset_age)
    }
}

impl KeyExt for GifViewer {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl LayoutExt for GifViewer {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerSizeExt for GifViewer {}
impl ContainerPositionExt for GifViewer {}

impl ImageExt for GifViewer {
    fn image_data_mut(&mut self) -> &mut ImageData {
        &mut self.image_data
    }
}

impl AccessibilityExt for GifViewer {
    fn accessibility_data_mut(&mut self) -> &mut AccessibilityData {
        &mut self.accessibility
    }
}

impl Component for GifViewer {
    fn render(&self) -> impl IntoElement {
        let asset_config = self.asset_configuration();
        use_asset(&asset_config);
        let mut asset_cacher = use_hook(AssetCacher::get);
        let mut frame_index = use_state(|| 0);

        use_side_effect({
            let source = self.source.clone();
            let asset_config = asset_config.clone();
            move || {
                if matches!(
                    asset_cacher.read_asset(&asset_config),
                    Some(Asset::Pending) | Some(Asset::Error(_))
                ) {
                    asset_cacher.update_asset(asset_config.clone(), Asset::Loading);

                    let source = source.clone();
                    let asset_config = asset_config.clone();
                    spawn_in_window(async move {
                        let asset = match source.load().await {
                            Ok(frames) => Asset::Cached(Rc::new(frames)),
                            Err(err) => Asset::Error(err.to_string()),
                        };
                        asset_cacher.update_asset(asset_config, asset);
                    });
                }
            }
        });

        use_future({
            let asset_config = asset_config.clone();
            move || {
                let asset = asset_cacher.subscribe_asset(&asset_config);
                async move {
                    frame_index.set_if_modified(0);
                    let Some(Asset::Cached(asset)) = asset else {
                        return;
                    };
                    let Ok(frames) = asset.downcast::<DecodedGifFrames>() else {
                        return;
                    };
                    if frames.frames.len() > 1 {
                        loop {
                            for (index, frame) in frames.frames.iter().enumerate() {
                                frame_index.set_if_modified(index);
                                timer(frame.delay).await;
                            }
                        }
                    }
                }
            }
        });

        match asset_cacher.read_asset(&asset_config) {
            Some(Asset::Cached(asset)) => match asset.downcast::<DecodedGifFrames>() {
                Ok(frames) => {
                    let frame = frames
                        .frames
                        .get(*frame_index.read())
                        .unwrap_or(&frames.frames[0]);
                    image(frame.image.clone())
                        .accessibility(self.accessibility.clone())
                        .a11y_role(AccessibilityRole::Image)
                        .layout(self.layout.clone())
                        .image_data(self.image_data.clone())
                        .into_element()
                }
                Err(_) => "Invalid cached GIF frames".into_element(),
            },
            Some(Asset::Error(err)) => err.into_element(),
            Some(Asset::Pending | Asset::Loading) | None => rect()
                .layout(self.layout.clone())
                .center()
                .child(CircularLoader::new())
                .into_element(),
        }
    }

    fn render_key(&self) -> DiffKey {
        let mut hasher = DefaultHasher::new();
        self.key.clone().or(self.default_key()).hash(&mut hasher);
        self.asset_configuration().hash(&mut hasher);
        if self.key == DiffKey::None {
            DiffKey::DefaultU64(hasher.finish())
        } else {
            DiffKey::U64(hasher.finish())
        }
    }
}

struct DecodedGifFrame {
    image: ImageHandle,
    delay: Duration,
}

struct DecodedGifFrames {
    frames: Vec<DecodedGifFrame>,
}

impl DecodedGifFrames {
    fn decode(bytes: Bytes) -> anyhow::Result<Self> {
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(std::io::Cursor::new(bytes))?;
        let width = i32::from(decoder.width());
        let height = i32::from(decoder.height());
        let mut surface =
            raster_n32_premul((width, height)).context("Failed to create GIF surface")?;
        let mut frames = Vec::new();
        let mut clear_rect = None;

        while let Some(frame) = decoder.read_next_frame()? {
            if let Some(clear_rect) = clear_rect {
                let canvas = surface.canvas();
                canvas.save();
                canvas.clip_rect(clear_rect, None, false);
                canvas.clear(Color::TRANSPARENT);
                canvas.restore();
            }

            let width = i32::from(frame.width);
            let height = i32::from(frame.height);
            let left = f32::from(frame.left);
            let top = f32::from(frame.top);
            // SAFETY: The raster canvas draws the image before the decoder reuses the buffer.
            let data = unsafe { Data::new_bytes(&frame.buffer) };
            let image = raster_from_data(
                &ImageInfo::new(
                    ISize::new(width, height),
                    ColorType::RGBA8888,
                    AlphaType::Unpremul,
                    None,
                ),
                data,
                usize::from(frame.width) * 4,
            )
            .context("Failed to create GIF frame")?;

            surface.canvas().draw_image(&image, (left, top), None);
            frames.push(DecodedGifFrame {
                image: ImageHandle::new(surface.image_snapshot(), Bytes::new()),
                delay: Duration::from_millis(u64::from(frame.delay) * 10),
            });
            clear_rect = (frame.dispose == DisposalMethod::Background)
                .then(|| Rect::from_xywh(left, top, width as f32, height as f32));
        }

        anyhow::ensure!(!frames.is_empty(), "GIF contains no frames");
        Ok(Self { frames })
    }
}
