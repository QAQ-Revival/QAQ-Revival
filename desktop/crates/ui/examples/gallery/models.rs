use std::{collections::HashSet, sync::Arc};

use qaqr_core::api::graphics::{Scene, View};
use qaqr_ui::{
    gpu::mesh::{Camera, MeshModel, MeshOptions, Projection, mesh_view},
    prelude::*,
};

use crate::{line, shelf};

struct Models {
    cube: MeshModel,
    camera: Camera,
    last: Option<Point<Pixels>>,
}

/// A cube with corners of its own on every side, so that each side is lit evenly.
fn cube() -> Scene {
    let (mut positions, mut indices) = (Vec::new(), Vec::new());
    for axis in 0..3 {
        for side in [-1f32, 1.] {
            let base = positions.len() as u32;
            for (u, v) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                let mut corner = [side; 3];
                (corner[(axis + 1) % 3], corner[(axis + 2) % 3]) = (u, v);
                positions.push(corner);
            }
            indices.extend([0, 1, 2, 0, 2, 3].map(|corner| base + corner));
        }
    }
    Scene::solid("cube", positions, None, indices)
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    let scene = cube();
    let view = View::of(scene.parts()).map(|view| View { yaw: 0.6, pitch: 0.4, ..view });
    let camera = Camera::new(view.unwrap_or(View { center: [0.; 3], radius: 1., width: 1., height: 1., yaw: 0., pitch: 0. }));
    // Turned on its corner, the cube is wider than its sides.
    let camera = Camera { zoom: 0.55, ..camera };
    cx.new(|_| Models { cube: MeshModel::new(Arc::new(scene)), camera, last: None }).into()
}

impl Render for Models {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let grid = cx.tokens().fg3.to_rgb();
        let plain = MeshOptions::default();
        let looks = [
            ("正交", Projection::Orthographic, plain.clone()),
            ("透视与地面", Projection::Perspective(28.), MeshOptions {
                grid: Some([grid.r, grid.g, grid.b, 0.6]),
                ..plain.clone()
            }),
            ("线框", Projection::Perspective(28.), MeshOptions { wire: true, ..plain.clone() }),
            ("全部隐藏", Projection::Orthographic, MeshOptions {
                hidden: Arc::new(HashSet::from([(0, 0)])),
                ..plain
            }),
        ];
        shelf("拖动旋转", cx).child(line().children(looks.into_iter().enumerate().map(|(index, (name, projection, options))| {
            let tokens = cx.tokens();
            let model = mesh_view(("cube", index), &self.cube, self.camera.projection(projection), options);
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().size(px(220.)).rounded(radius::CARD).bg(tokens.placeholder()).child(model.rounded(radius::CARD)))
                .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(name))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.last = Some(event.position);
                }))
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                    if let Some(last) = this.last.filter(|_| event.dragging()) {
                        this.camera.orbit(event.position - last);
                        this.last = Some(event.position);
                        cx.notify();
                    }
                }))
        })))
    }
}
