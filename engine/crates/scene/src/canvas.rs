//! What the painter draws with: vello_cpu's RenderContext here, vello_hybrid's Scene in super-gpu (gpu-paint.md 8.1).
//! Not generic: a virtual call per path costs nothing next to a fill, and the painter compiles once.

use std::sync::Arc;

use vello_cpu::kurbo::{Affine, BezPath, Rect};
use vello_cpu::peniko::{BlendMode, Fill};
use vello_cpu::{ImageSource, PaintType, Pixmap, RenderContext};

pub trait Canvas {
    /// The target's size in device pixels.
    fn width(&self) -> u16;
    fn height(&self) -> u16;
    fn set_transform(&mut self, t: Affine);
    fn set_paint(&mut self, p: PaintType);
    fn set_paint_transform(&mut self, t: Affine);
    fn reset_paint_transform(&mut self);
    fn set_stroke(&mut self, s: vello_cpu::kurbo::Stroke);
    fn set_fill_rule(&mut self, rule: Fill);
    fn fill_path(&mut self, p: &BezPath);
    fn stroke_path(&mut self, p: &BezPath);
    fn fill_rect(&mut self, r: &Rect);
    /// A layer with an optional clip, blend and opacity; the painter uses no mask or filter.
    fn push_layer(
        &mut self,
        clip: Option<&BezPath>,
        blend: Option<BlendMode>,
        opacity: Option<f32>,
    );
    fn push_clip_layer(&mut self, clip: &BezPath);
    /// A clip that makes no layer, so a blend drawn inside it mixes with what lies under it.
    fn push_clip_path(&mut self, clip: &BezPath);
    fn pop_clip_path(&mut self);
    fn push_opacity_layer(&mut self, opacity: f32);
    fn pop_layer(&mut self);
    /// The image source an image paint uses for `px`: the pixmap itself on the CPU, an uploaded texture's id on the GPU.
    fn image_source(&mut self, px: &Arc<Pixmap>) -> ImageSource;
}

impl Canvas for RenderContext {
    fn width(&self) -> u16 {
        RenderContext::width(self)
    }
    fn height(&self) -> u16 {
        RenderContext::height(self)
    }
    fn set_transform(&mut self, t: Affine) {
        RenderContext::set_transform(self, t);
    }
    fn set_paint(&mut self, p: PaintType) {
        RenderContext::set_paint(self, p);
    }
    fn set_paint_transform(&mut self, t: Affine) {
        RenderContext::set_paint_transform(self, t);
    }
    fn reset_paint_transform(&mut self) {
        RenderContext::reset_paint_transform(self);
    }
    fn set_stroke(&mut self, s: vello_cpu::kurbo::Stroke) {
        RenderContext::set_stroke(self, s);
    }
    fn set_fill_rule(&mut self, rule: Fill) {
        RenderContext::set_fill_rule(self, rule);
    }
    fn fill_path(&mut self, p: &BezPath) {
        RenderContext::fill_path(self, p);
    }
    fn stroke_path(&mut self, p: &BezPath) {
        RenderContext::stroke_path(self, p);
    }
    fn fill_rect(&mut self, r: &Rect) {
        RenderContext::fill_rect(self, r);
    }
    fn push_layer(
        &mut self,
        clip: Option<&BezPath>,
        blend: Option<BlendMode>,
        opacity: Option<f32>,
    ) {
        RenderContext::push_layer(self, clip, blend, opacity, None, None);
    }
    fn push_clip_layer(&mut self, clip: &BezPath) {
        RenderContext::push_clip_layer(self, clip);
    }
    fn push_clip_path(&mut self, clip: &BezPath) {
        RenderContext::push_clip_path(self, clip);
    }
    fn pop_clip_path(&mut self) {
        RenderContext::pop_clip_path(self);
    }
    fn push_opacity_layer(&mut self, opacity: f32) {
        RenderContext::push_opacity_layer(self, opacity);
    }
    fn pop_layer(&mut self) {
        RenderContext::pop_layer(self);
    }
    fn image_source(&mut self, px: &Arc<Pixmap>) -> ImageSource {
        ImageSource::Pixmap(px.clone())
    }
}

#[cfg(test)]
mod tests {
    use vello_cpu::kurbo::{self, Affine, BezPath, Rect, Shape};
    use vello_cpu::peniko::{BlendMode, Compose, Fill, Mix};
    use vello_cpu::{ImageSource, PaintType, Pixmap};

    use super::Canvas;
    use crate::{
        Blend, DisplayList, Draw, FillRule, Group, Layer, NoMedia, Paint, PaintOptions, VectorPath,
    };

    const RED: ew_doc::props::Rgb = ew_doc::props::Rgb(255, 0, 0);

    #[derive(Default)]
    struct Recorder {
        pushes: u32,
        pops: u32,
        fills: u32,
        /// Each `push_layer`'s clip box (in the frame the transform set) and blend.
        layers: Vec<(Option<Rect>, Option<BlendMode>)>,
    }

    impl Canvas for Recorder {
        fn width(&self) -> u16 {
            100
        }
        fn height(&self) -> u16 {
            100
        }
        fn set_transform(&mut self, _: Affine) {}
        fn set_paint(&mut self, _: PaintType) {}
        fn set_paint_transform(&mut self, _: Affine) {}
        fn reset_paint_transform(&mut self) {}
        fn set_stroke(&mut self, _: kurbo::Stroke) {}
        fn set_fill_rule(&mut self, _: Fill) {}
        fn fill_path(&mut self, _: &BezPath) {
            self.fills += 1;
        }
        fn stroke_path(&mut self, _: &BezPath) {}
        fn fill_rect(&mut self, _: &Rect) {
            self.fills += 1;
        }
        fn push_layer(&mut self, clip: Option<&BezPath>, blend: Option<BlendMode>, _: Option<f32>) {
            self.pushes += 1;
            self.layers.push((clip.map(BezPath::bounding_box), blend));
        }
        fn push_clip_layer(&mut self, _: &BezPath) {
            self.pushes += 1;
        }
        fn push_clip_path(&mut self, _: &BezPath) {}
        fn pop_clip_path(&mut self) {}
        fn push_opacity_layer(&mut self, _: f32) {
            self.pushes += 1;
        }
        fn pop_layer(&mut self) {
            self.pops += 1;
        }
        fn image_source(&mut self, px: &std::sync::Arc<Pixmap>) -> ImageSource {
            ImageSource::Pixmap(px.clone())
        }
    }

    #[test]
    fn a_recording_canvas_sees_balanced_layers() {
        let fill = Draw::Fill {
            rect: ew_geom::Rect::new(10.0, 10.0, 50.0, 50.0),
            color: RED,
            alpha: 1.0,
            text_bg: false,
        };
        let group = Draw::Group(
            Group {
                opacity: 0.5,
                ..Group::of(vec![fill])
            }
            .into(),
        );
        let list = DisplayList::new(
            100.0,
            100.0,
            None,
            vec![Layer {
                items: vec![group],
                opacity: 0.5,
                blend: Blend::Normal,
                backdrop: false,
            }],
        );
        let mut rec = Recorder::default();
        crate::paint_list(
            &mut rec,
            &list,
            &NoMedia,
            Affine::IDENTITY,
            &PaintOptions::default(),
            kurbo::Rect::new(0.0, 0.0, 100.0, 100.0),
        );
        assert_eq!(
            rec.pushes, 2,
            "one opacity layer for the faded layer, one for the faded group"
        );
        assert_eq!(rec.pops, 2);
        assert!(rec.fills >= 1);
    }

    fn rect_fill(x0: f64, y0: f64, x1: f64, y1: f64) -> Draw {
        Draw::Vector(Box::new(VectorPath {
            path: Rect::new(x0, y0, x1, y1).to_path(0.1),
            rule: FillRule::NonZero,
            fill: Some(Paint::solid(RED)),
            pen: None,
        }))
    }

    /// `items` painted on the 100 by 100 point raster at one pixel a point.
    fn record(items: Vec<Draw>) -> Recorder {
        let list = DisplayList::new(100.0, 100.0, None, vec![Layer::of(items)]);
        let mut rec = Recorder::default();
        crate::paint_list(
            &mut rec,
            &list,
            &NoMedia,
            Affine::IDENTITY,
            &PaintOptions::default(),
            Rect::new(0.0, 0.0, 100.0, 100.0),
        );
        rec
    }

    /// Content 2,000 pt wide under a mask 40 pt wide at x 20 to 60 and y 10 to 50: the outer layer is clipped to the meet
    /// of the content, the mask and the raster, grown by one pixel, (19, 9) to (61, 51), 42 wide; the destination-in layer
    /// inside it has no clip. A masked group outside the raster makes no push.
    #[test]
    fn a_masked_group_composes_its_cut_over_a_small_rectangle() {
        let masked = |dx: f64| {
            Draw::Group(
                Group {
                    mask: Some(Group::of(vec![rect_fill(20.0 + dx, 10.0, 60.0 + dx, 50.0)]).into()),
                    ..Group::of(vec![rect_fill(dx, 0.0, 2000.0 + dx, 100.0)])
                }
                .into(),
            )
        };
        let rec = record(vec![masked(0.0)]);
        let normal = BlendMode::new(Mix::Normal, Compose::SrcOver);
        let cut = BlendMode::new(Mix::Normal, Compose::DestIn);
        assert_eq!(
            rec.layers,
            [
                (Some(Rect::new(19.0, 9.0, 61.0, 51.0)), Some(normal)),
                (None, Some(cut)),
            ],
            "the outer layer clipped to the cut's rectangle, the inner one unclipped"
        );
        assert_eq!(rec.pushes, rec.pops, "balanced");
        let outside = record(vec![masked(3000.0)]);
        assert_eq!(
            (outside.pushes, outside.fills),
            (0, 0),
            "a masked group outside the raster opens no layer"
        );
    }
}
