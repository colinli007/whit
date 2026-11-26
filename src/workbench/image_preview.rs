//! VS Code's image preview, the built-in `media-preview` extension: the files
//! its custom editor takes, shown fitted to the editor as its `scale-to-fit`
//! does, over its checkerboard. Laying the image out from the area it gets
//! follows Zed's `ImageContentElement` (`crates/image_viewer/src/
//! image_viewer.rs`); this is a rewrite, not a copy.
use std::sync::Arc;

use gpui_kit::component::h_flex;
use gpui_kit::{TestSupportExt as _, *};

use crate::theme;

/// What the image preview says when an image cannot be decoded, as
/// `media-preview` words it in Chinese.
pub(crate) const IMAGE_LOAD_ERROR: &str = "加载图片出错。";

/// The room VS Code's `scale-to-fit` leaves around the image: `max-width:
/// calc(100% - 20px)`, centered.
const FIT_MARGIN: Pixels = px(10.);
/// Each square of the checkerboard: its `background-size: 16px 16px` holds
/// two by two.
const CHECKER_SQUARE: f32 = 8.;

/// The format of a file VS Code opens in its image preview, by the custom
/// editor's `*.{jpg,jpe,jpeg,png,bmp,gif,ico,webp,avif,svg}`. AVIF is left
/// out: GPUI cannot decode it, so it stays a binary file.
pub(crate) fn image_format(path: &str) -> Option<ImageFormat> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let (_, extension) = name.rsplit_once('.')?;
    Some(match extension.to_ascii_lowercase().as_str() {
        "jpg" | "jpe" | "jpeg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png,
        "bmp" => ImageFormat::Bmp,
        "gif" => ImageFormat::Gif,
        "ico" => ImageFormat::Ico,
        "webp" => ImageFormat::Webp,
        "svg" => ImageFormat::Svg,
        _ => return None,
    })
}

/// An image decoded for the screen, with the size it shows at unfitted.
#[derive(Clone)]
pub(crate) struct PreviewImage {
    render: Arc<RenderImage>,
    /// One image pixel to one point, as a web page shows an `<img>`; an SVG
    /// at the size it declares.
    size: Size<Pixels>,
}

impl PreviewImage {
    /// Decodes `bytes`, off the main thread: large images take a while.
    pub(crate) fn decode(
        bytes: Vec<u8>,
        format: ImageFormat,
        svg_renderer: &SvgRenderer,
    ) -> Result<Self, SharedString> {
        let render = Image::from_bytes(format, bytes)
            .to_image_data(svg_renderer.clone())
            .map_err(|error| {
                log::warn!("could not decode an image: {error:#}");
                SharedString::from(IMAGE_LOAD_ERROR)
            })?;
        // GPUI rasterizes an SVG at twice its size, to stay sharp.
        let scale = match format {
            ImageFormat::Svg => SMOOTH_SVG_SCALE_FACTOR,
            _ => 1.,
        };
        let pixels = render.size(0);
        let size = size(
            px(u32::from(pixels.width) as f32 / scale),
            px(u32::from(pixels.height) as f32 / scale),
        );
        Ok(Self { render, size })
    }

    /// Frees its texture in every window, as Zed's image viewer does when an
    /// image is replaced or closed.
    pub(crate) fn release(self, cx: &mut App) {
        cx.drop_image(self.render, None);
    }

    /// Width by height, as VS Code's status bar shows an image's size.
    fn dimensions(&self) -> SharedString {
        format!(
            "{}x{}",
            f32::from(self.size.width),
            f32::from(self.size.height)
        )
        .into()
    }
}

/// An image, or why there is none, filling the area it is given.
pub(crate) fn render_preview(
    id: impl Into<ElementId>,
    image: Option<&Result<PreviewImage, SharedString>>,
    cx: &App,
) -> AnyElement {
    let container = h_flex()
        .id(id)
        .test_support()
        .size_full()
        .min_w_0()
        .overflow_hidden();
    match image {
        Some(Ok(image)) => container
            .aria_label(image.dimensions())
            .child(fitted(image.clone()))
            .into_any_element(),
        Some(Err(error)) => {
            use gpui_kit::component::ActiveTheme as _;
            container
                .aria_label(error.clone())
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .child(error.clone())
                .into_any_element()
        }
        // Still being read.
        None => container.into_any_element(),
    }
}

/// The image scaled down to fit, never up, centered, over the checkerboard.
/// Where it goes depends on the area, which is known only once laid out.
fn fitted(image: PreviewImage) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let area = Bounds {
                origin: bounds.origin + point(FIT_MARGIN, FIT_MARGIN),
                size: size(
                    (bounds.size.width - FIT_MARGIN * 2.).max(px(0.)),
                    (bounds.size.height - FIT_MARGIN * 2.).max(px(0.)),
                ),
            };
            let placed = fit(area, image.size);
            let square = CHECKER_SQUARE * window.scale_factor();
            let mut element = div()
                .absolute()
                .left(placed.origin.x - bounds.origin.x)
                .top(placed.origin.y - bounds.origin.y)
                .w(placed.size.width)
                .h(placed.size.height)
                .bg(checkerboard(theme::colors::image_checkerboard(), square))
                .child(img(image.render.clone()).size_full())
                .into_any_element();
            element.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            element
        },
        |_, mut element, window, cx| element.paint(window, cx),
    )
    .size_full()
}

/// Where an image of `image` size shows in `area`: as it is when it fits,
/// else scaled down keeping its proportions; centered either way.
fn fit(area: Bounds<Pixels>, image: Size<Pixels>) -> Bounds<Pixels> {
    let scale = if image.width <= px(0.) || image.height <= px(0.) {
        1.
    } else {
        (area.size.width / image.width)
            .min(area.size.height / image.height)
            .min(1.)
    };
    let shown = size(image.width * scale, image.height * scale);
    Bounds {
        origin: point(
            area.origin.x + (area.size.width - shown.width) / 2.,
            area.origin.y + (area.size.height - shown.height) / 2.,
        ),
        size: shown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's `test` macro; these are plain tests.
    use core::prelude::v1::test;

    #[test]
    fn the_image_preview_takes_vs_codes_extensions() {
        for (path, format) in [
            ("a/photo.JPG", Some(ImageFormat::Jpeg)),
            ("a.jpe", Some(ImageFormat::Jpeg)),
            ("logo.png", Some(ImageFormat::Png)),
            ("icon.svg", Some(ImageFormat::Svg)),
            ("anim.gif", Some(ImageFormat::Gif)),
            ("photo.avif", None),
            ("png", None),
            ("a.png.txt", None),
        ] {
            assert_eq!(image_format(path), format, "{path}");
        }
    }

    #[test]
    fn small_images_keep_their_size_and_large_ones_scale_down() {
        let area = Bounds::new(point(px(10.), px(10.)), size(px(200.), px(100.)));
        assert_eq!(
            fit(area, size(px(50.), px(20.))),
            Bounds::new(point(px(85.), px(50.)), size(px(50.), px(20.)))
        );
        assert_eq!(
            fit(area, size(px(400.), px(100.))),
            Bounds::new(point(px(10.), px(35.)), size(px(200.), px(50.)))
        );
    }
}
