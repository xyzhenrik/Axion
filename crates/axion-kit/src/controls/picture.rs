//! Pictures: a registered image (a thumbnail, a video frame) showing all or part of itself.
//!
//! ```ignore
//! // A thumbnail filled with the middle of its picture (like CSS `cover`).
//! ui.picture(("thumb", id), Some(image)).cover([w_px, h_px]).width(80.0).height(45.0);
//! // A video frame: only the video's part of the texture, fitted into the area by the caller.
//! let [w, h] = fit_size(area, aspect);
//! ui.picture("video", Some(frame)).crop(letterbox).width(w).height(h);
//! ```
//!
//! The picture takes the node's corner (`.corner(..)`) and opacity. Without an image it draws
//! nothing, so a placeholder can lie under it. Never glass.

use axion_glass::Rect;
use taffy::Dimension;

use crate::key::IntoKey;
use crate::node::{NodeId, PaintOp, Role};
use crate::response::{Builder, Response, Widget};
use crate::ui::Ui;

/// A registered image, whole or in part (see the module docs).
#[derive(Clone, Copy, Debug)]
pub struct Picture {
    id: Option<u64>,
    /// The part of the image to use (0–1).
    crop: Rect,
    /// The image's size (px) when it fills the node like CSS `cover`.
    cover: Option<[f32; 2]>,
}

impl<M> Ui<M> {
    /// A picture of the image registered as `id` (none: nothing is drawn).
    pub fn picture(&mut self, key: impl IntoKey, id: Option<u64>) -> Builder<'_, M, Picture> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.role = Role::Image;
        n.clip = true;
        self.style_mut(node).flex_shrink = 0.0;
        Builder::new(self, node, Picture { id, crop: Rect::new(0.0, 0.0, 1.0, 1.0), cover: None })
    }
}

impl<M> Builder<'_, M, Picture> {
    /// Uses only this part of the image (0–1 of its width and height).
    pub fn crop(mut self, part: Rect) -> Self {
        self.widget_mut().crop = part;
        self
    }

    /// Fills the node with the middle of the (cropped) image, cutting what sticks out:
    /// `image` is the image's size in px.
    pub fn cover(mut self, image: [f32; 2]) -> Self {
        self.widget_mut().cover = Some(image);
        self
    }
}

/// The length of a dimension set in pt, if it is one.
fn length(d: Dimension) -> Option<f32> {
    (d == Dimension::length(d.value())).then(|| d.value())
}

impl<M> Widget<M> for Picture {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let Some(id) = self.id else { return };
        let style = ui.style_mut(node);
        // The node's size: set in pt, else last frame's.
        let frame = [
            length(style.size.width).unwrap_or(response.rect.w),
            length(style.size.height).unwrap_or(response.rect.h),
        ];
        let uv = match self.cover {
            Some(image) => {
                let part = [image[0] * self.crop.w, image[1] * self.crop.h];
                let c = cover_uv(part, frame);
                Rect::new(
                    self.crop.x + c.x * self.crop.w,
                    self.crop.y + c.y * self.crop.h,
                    c.w * self.crop.w,
                    c.h * self.crop.h,
                )
            }
            None => self.crop,
        };
        ui.paint(node, PaintOp::ImagePart { id, opacity: 1.0, uv });
    }
}

/// The part of an image of `image` px that fills a frame of `frame` (centred, like CSS
/// `cover`), in 0–1 of the image.
pub fn cover_uv(image: [f32; 2], frame: [f32; 2]) -> Rect {
    let (w, h) = (image[0].max(1.0), image[1].max(1.0));
    if frame[0] <= 0.0 || frame[1] <= 0.0 {
        return Rect::new(0.0, 0.0, 1.0, 1.0);
    }
    let scale = (frame[0] / w).max(frame[1] / h);
    let vw = (frame[0] / scale / w).min(1.0);
    let vh = (frame[1] / scale / h).min(1.0);
    Rect::new((1.0 - vw) / 2.0, (1.0 - vh) / 2.0, vw, vh)
}

/// The largest size of `aspect` (width / height; a non-positive one counts as 16:9) that fits
/// in `bounds`.
pub fn fit_size(bounds: [f32; 2], aspect: f32) -> [f32; 2] {
    let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { 16.0 / 9.0 };
    if bounds[0] / bounds[1].max(1.0) > aspect {
        [bounds[1] * aspect, bounds[1]]
    } else {
        [bounds[0], bounds[0] / aspect]
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use super::*;
    use crate::draw::Prim;
    use crate::theme::KitTheme;
    use crate::ui::FrameInfo;

    #[test]
    fn pictures_fit_and_cover() {
        assert_eq!(fit_size([800.0, 600.0], 16.0 / 9.0), [800.0, 450.0]);
        assert_eq!(fit_size([800.0, 300.0], 16.0 / 9.0), [300.0 * 16.0 / 9.0, 300.0]);
        // A square image in a wide frame shows its middle band.
        let c = cover_uv([100.0, 100.0], [200.0, 100.0]);
        assert_eq!((c.x, c.y, c.w, c.h), (0.0, 0.25, 1.0, 0.5));
    }

    #[test]
    fn a_covered_picture_draws_the_middle_of_its_crop() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let build = |ui: &mut Ui<()>| {
            ui.row("r", |ui| {
                // The left half of a 200 x 100 image is square; a 2:1 frame shows its middle band.
                ui.picture("p", Some(7))
                    .crop(Rect::new(0.0, 0.0, 0.5, 1.0))
                    .cover([200.0, 100.0])
                    .width(80.0)
                    .height(40.0);
            });
        };
        ui.frame(FrameInfo { viewport: [200.0, 100.0], scale: 1.0, time: 0.0 }, build);
        let uv = ui
            .draw_list()
            .prims()
            .find_map(|p| match p {
                Prim::Image { id: 7, uv, .. } => Some(*uv),
                _ => None,
            })
            .expect("image");
        assert_eq!((uv.x, uv.y, uv.w, uv.h), (0.0, 0.25, 0.5, 0.5));
    }
}
