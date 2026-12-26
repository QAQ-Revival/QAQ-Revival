//! What is shown of a Mod in 3D: its models, the combination chosen, and the camera.
//!
//! The view in the details and the one over the whole window share it, so one goes on where the
//! other was.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use qaqr_core::{
    api::graphics::{self, Controls, ModelInfo, Preview, Scene, Values, View},
    error::is_canceled,
    task::{self, CancelToken},
};
use qaqr_ui::{
    gpu::mesh::{Camera, FittedPose, HiddenParts, MeshModel, MeshOptions, Projection},
    motion,
    prelude::*,
};

use super::PreviewTarget;

/// A part by the number of its mesh and its own.
pub(super) type PartId = (usize, usize);

/// The opening angle of the camera with perspective.
const ANGLE: f32 = 28.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Loading,
    Ready,
    Failed(SharedString),
}

/// What the user changed on a model. Comparing hides the changes without losing them.
#[derive(Clone, Debug, Default)]
struct Edits {
    choices: Values,
    weights: BTreeMap<String, f32>,
}

impl Edits {
    fn differ(&self, defaults: &Values) -> bool {
        self.choices.iter().any(|(id, value)| defaults.get(id) != Some(value)) || self.weights.values().any(|weight| *weight != 0.)
    }
}

/// How the model is drawn, kept while other models and Mods are looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Look {
    pub materials: bool,
    pub normals: bool,
    pub wire: bool,
    pub perspective: bool,
    pub grid: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self { materials: true, normals: true, wire: false, perspective: false, grid: false }
    }
}

/// The model on the graphics card and what follows from its scene.
pub(super) struct Shown {
    pub mesh: MeshModel,
    pub controls: Controls,
    pub has_normals: bool,
    pose: Option<FittedPose>,
    fitting: Option<Task<()>>,
}

/// Which parts are drawn now.
#[derive(Clone, Debug, Default)]
pub(super) struct Parts {
    pub hidden: HiddenParts,
    /// Those the chosen combination turns on, by mesh and part. `None` for a condition that is not
    /// understood.
    pub enabled: Vec<Vec<Option<bool>>>,
    pub visible: usize,
    pub total: usize,
    pub triangles: u64,
    pub unknown: usize,
}

pub(super) struct Model {
    target: PreviewTarget,
    preview: Option<Arc<Preview>>,
    pub models: Vec<ModelInfo>,
    /// The number of the model and its level of detail.
    pub selected: (usize, i32),
    pub status: Status,
    pub shown: Option<Shown>,
    pub look: Look,
    pub parts: Parts,
    edits: Edits,
    muted: HashSet<PartId>,
    pub solo: Option<PartId>,
    pub comparing: bool,
    camera: Camera,
    /// Where the camera comes from, and since when.
    flight: Option<(Camera, Instant)>,
    cancel: CancelToken,
    work: Option<Task<()>>,
}

impl Drop for Model {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

fn empty_view() -> View {
    View { center: [0.; 3], radius: 1., width: 1., height: 1., yaw: 0., pitch: 0. }
}

impl Model {
    pub fn new(target: PreviewTarget, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            target,
            preview: None,
            models: Vec::new(),
            selected: (0, 0),
            status: Status::Loading,
            shown: None,
            look: Look::default(),
            parts: Parts::default(),
            edits: Edits::default(),
            muted: HashSet::new(),
            solo: None,
            comparing: false,
            camera: Camera::new(empty_view()),
            flight: None,
            cancel: CancelToken::new(),
            work: None,
        };
        this.open(cx);
        this
    }

    pub fn target(&self) -> &PreviewTarget {
        &self.target
    }

    pub fn set_target(&mut self, target: PreviewTarget, cx: &mut Context<Self>) {
        if self.target != target {
            self.target = target;
            self.open(cx);
        }
    }

    /// Reads the Mod from the beginning.
    fn open(&mut self, cx: &mut Context<Self>) {
        self.preview = None;
        self.models.clear();
        self.shown = None;
        self.edits = Edits::default();
        let (character, name) = (self.target.character.to_string(), self.target.name.to_string());
        let cancel = self.begin(cx);
        self.work = Some(cx.spawn(async move |this, cx| {
            let result = task::attempt(move || graphics::open_preview_3d(&character, &name, &cancel)).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(preview) => {
                        this.models = preview.models();
                        this.preview = Some(Arc::new(preview));
                        let first = this.models.first().and_then(|model| model.lods.first().copied());
                        match first {
                            Some(lod) => this.load(0, lod, cx),
                            None => this.fail(t!("mods.efmr3d.noMesh"), cx),
                        }
                    }
                    Err(error) if is_canceled(&error) => {}
                    Err(error) => this.fail(format!("{error:#}"), cx),
                }
            });
        }));
    }

    /// Stops what is running and returns the token of what comes next.
    fn begin(&mut self, cx: &mut Context<Self>) -> CancelToken {
        self.cancel.cancel();
        self.cancel = CancelToken::new();
        self.status = Status::Loading;
        cx.notify();
        self.cancel.clone()
    }

    fn fail(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.status = Status::Failed(text.into());
        cx.notify();
    }

    pub fn retry(&mut self, cx: &mut Context<Self>) {
        match (&self.shown, self.preview.is_some() && !self.models.is_empty()) {
            (Some(shown), _) => {
                shown.mesh.retry();
                self.status = Status::Ready;
                cx.notify();
            }
            (None, true) => self.load(self.selected.0, self.selected.1, cx),
            (None, false) => self.open(cx),
        }
    }

    /// Shows a model at a level of detail. Changes stay when only the level is another one.
    pub fn choose(&mut self, model: usize, lod: Option<i32>, cx: &mut Context<Self>) {
        let Some(lod) = lod.or_else(|| self.models.get(model)?.lods.first().copied()) else { return };
        if (model, lod) == self.selected && self.shown.is_some() {
            return;
        }
        if model != self.selected.0 {
            self.edits = Edits::default();
        }
        self.load(model, lod, cx);
    }

    fn load(&mut self, model: usize, lod: i32, cx: &mut Context<Self>) {
        let Some(preview) = self.preview.clone() else { return };
        self.selected = (model, lod);
        let cancel = self.begin(cx);
        self.work = Some(cx.spawn(async move |this, cx| {
            let result = task::attempt(move || {
                let scene = preview.load(model, lod, &cancel)?;
                let controls = scene.controls();
                Ok((scene, controls))
            })
            .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok((scene, _)) if scene.parts().next().is_none() => this.fail(t!("mods.efmr3d.noMesh"), cx),
                Ok((scene, controls)) => this.show(scene, controls, cx),
                Err(error) if is_canceled(&error) => {}
                Err(error) => this.fail(format!("{error:#}"), cx),
            });
        }));
    }

    fn show(&mut self, scene: Scene, controls: Controls, cx: &mut Context<Self>) {
        let has_normals = scene.parts().any(|part| part.normal.is_some());
        self.shown = Some(Shown { mesh: MeshModel::new(Arc::new(scene)), controls, has_normals, pose: None, fitting: None });
        self.request_fit(cx);
        self.status = Status::Ready;
        self.muted.clear();
        self.solo = None;
        self.comparing = false;
        self.sort_out();
        self.camera = Camera::new(self.whole().unwrap_or_else(empty_view)).projection(self.projection());
        self.flight = None;
        cx.notify();
    }

    pub fn scene(&self) -> Option<&Arc<Scene>> {
        Some(self.shown.as_ref()?.mesh.scene())
    }

    /// The value every switch has on the picture.
    pub fn value(&self, id: &str) -> i32 {
        let chosen = self.edits.choices.get(id).filter(|_| !self.comparing);
        let default = || self.shown.as_ref()?.controls.defaults.get(id);
        chosen.or_else(default).copied().unwrap_or_default()
    }

    pub fn weight(&self, id: &str) -> f32 {
        if self.comparing { 0. } else { self.edits.weights.get(id).copied().unwrap_or_default() }
    }

    /// Finds out which parts are drawn after something changed.
    fn sort_out(&mut self) {
        let Some(shown) = &self.shown else {
            self.parts = Parts::default();
            return;
        };
        let mut values = shown.controls.defaults.clone();
        if !self.comparing {
            values.extend(self.edits.choices.iter().map(|(id, value)| (id.clone(), *value)));
        }
        let mut parts = Parts::default();
        let mut hidden = HashSet::new();
        for (index, mesh) in shown.mesh.scene().meshes.iter().enumerate() {
            let enabled: Vec<_> = mesh.parts.iter().map(|part| part.enabled(&values)).collect();
            for (number, part) in mesh.parts.iter().enumerate() {
                let id = (index, number);
                parts.total += 1;
                parts.unknown += usize::from(enabled[number].is_none());
                let drawn = match self.solo.filter(|_| !self.comparing) {
                    Some(solo) => solo == id,
                    None => enabled[number] == Some(true) && (self.comparing || !self.muted.contains(&id)),
                };
                if drawn {
                    parts.visible += 1;
                    parts.triangles += u64::from(part.triangles());
                } else {
                    hidden.insert(id);
                }
            }
            parts.enabled.push(enabled);
        }
        parts.hidden = Arc::new(hidden);
        self.parts = parts;
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.sort_out();
        cx.notify();
    }

    pub fn set_choice(&mut self, id: String, value: i32, cx: &mut Context<Self>) {
        self.solo = None;
        self.edits.choices.insert(id, value);
        self.changed(cx);
    }

    pub fn set_weight(&mut self, id: String, weight: f32, cx: &mut Context<Self>) {
        self.solo = None;
        self.edits.weights.insert(id, weight);
        self.request_fit(cx);
        self.changed(cx);
    }

    /// At most one solver per open scene. On completion pick up the latest slider values,
    /// skipping any intermediate ones. Dropping Shown cancels the update on a model change.
    fn request_fit(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.shown else { return };
        if !shown.mesh.scene().has_fitting() { return; }
        if self.edits.weights.values().all(|v| *v == 0.) {
            shown.pose = None;
            shown.fitting = None;
            return;
        }
        if shown.fitting.is_some() { return; }
        let scene = shown.mesh.scene().clone();
        let mut weights = self.edits.weights.clone();
        shown.fitting = Some(cx.spawn(async move |this, cx| {
            loop {
                let input = scene.clone();
                let pose = task::run(move || FittedPose::new(&input, weights)).await;
                let next = this.update(cx, |this, cx| {
                    let shown = this.shown.as_mut()?;
                    if !Arc::ptr_eq(shown.mesh.scene(), &scene) { return None; }
                    let changed = *pose.weights != this.edits.weights;
                    shown.pose = Some(pose);
                    if !changed { shown.fitting = None; }
                    cx.notify();
                    changed.then(|| this.edits.weights.clone())
                });
                let Ok(Some(latest)) = next else { break };
                weights = latest;
            }
        }));
    }

    pub fn is_hidden(&self, id: PartId) -> bool {
        self.parts.hidden.contains(&id)
    }

    /// Whether the combination shows a part at all; others can only be looked at alone.
    pub fn is_enabled(&self, (mesh, part): PartId) -> bool {
        self.parts.enabled.get(mesh).and_then(|parts| parts.get(part)) == Some(&Some(true))
    }

    pub fn toggle_part(&mut self, id: PartId, cx: &mut Context<Self>) {
        if self.solo.take().is_some() {
            self.muted = (*self.parts.hidden).clone();
        }
        if !self.muted.remove(&id) {
            self.muted.insert(id);
        }
        self.changed(cx);
    }

    /// Looks at one part alone, or at everything the combination shows again.
    pub fn look_at(&mut self, part: Option<PartId>, cx: &mut Context<Self>) {
        self.solo = part;
        if part.is_none() {
            self.muted.clear();
        }
        self.sort_out();
        self.reset_camera(cx);
    }

    pub fn set_comparing(&mut self, comparing: bool, cx: &mut Context<Self>) {
        self.comparing = comparing;
        self.changed(cx);
    }

    /// Something differs from how the model was found.
    pub fn is_changed(&self) -> bool {
        let edited = self.shown.as_ref().is_some_and(|shown| self.edits.differ(&shown.controls.defaults));
        self.comparing || edited || self.solo.is_some() || !self.muted.is_empty()
    }

    /// Takes every change back.
    pub fn restore(&mut self, cx: &mut Context<Self>) {
        self.comparing = false;
        self.edits = Edits::default();
        self.request_fit(cx);
        self.muted.clear();
        self.solo = None;
        self.sort_out();
        self.reset_camera(cx);
    }

    pub fn set_look(&mut self, change: impl FnOnce(&mut Look), cx: &mut Context<Self>) {
        change(&mut self.look);
        self.camera.projection = self.projection();
        cx.notify();
    }

    fn projection(&self) -> Projection {
        if self.look.perspective { Projection::Perspective(ANGLE) } else { Projection::Orthographic }
    }

    /// Frames what is drawn, or everything when nothing is.
    fn whole(&self) -> Option<View> {
        let scene = self.scene()?;
        let drawn = scene.meshes.iter().enumerate().flat_map(|(mesh, item)| {
            item.parts.iter().enumerate().filter(move |(part, _)| !self.is_hidden((mesh, *part))).map(|(_, part)| part)
        });
        View::of(drawn).or_else(|| View::of(scene.parts()))
    }

    pub fn reset_camera(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.whole() {
            self.fly(Camera::new(view).projection(self.projection()));
        }
        cx.notify();
    }

    fn fly(&mut self, to: Camera) {
        self.flight = Some((self.camera(), Instant::now()));
        self.camera = to;
    }

    /// Where the camera is now, on its way or there.
    pub fn camera(&self) -> Camera {
        match &self.flight {
            Some((from, since)) => {
                let progress = since.elapsed().as_secs_f32() / motion::SLOW.as_secs_f32();
                if progress < 1. { from.toward(&self.camera, motion::ease_out(progress)) } else { self.camera }
            }
            None => self.camera,
        }
    }

    pub fn is_flying(&self) -> bool {
        self.flight.is_some_and(|(_, since)| since.elapsed() < motion::SLOW)
    }

    /// Moves the camera at once, from where it is.
    pub fn move_camera(&mut self, change: impl FnOnce(&mut Camera), cx: &mut Context<Self>) {
        self.camera = self.camera();
        self.flight = None;
        change(&mut self.camera);
        cx.notify();
    }

    /// Enlarges in the middle with a short glide.
    pub fn zoom(&mut self, factor: f32, cx: &mut Context<Self>) {
        let mut to = self.camera;
        to.zoom_at(factor, [0.; 2]);
        self.fly(to);
        cx.notify();
    }

    pub fn options(&self, tokens: &Tokens) -> MeshOptions {
        let rgba = |color: Hsla| {
            let color = color.to_rgb();
            [color.r, color.g, color.b, color.a]
        };
        let line = rgba(if tokens.dark { tokens.accent_text } else { tokens.fg2 });
        let fitted = self.shown.as_ref().and_then(|s| s.pose.clone()).filter(|_| !self.comparing);
        let weights = if let Some(pose) = &fitted {
            pose.weights.clone()
        } else if self.comparing || self.scene().is_some_and(|scene| scene.has_fitting()) {
            Arc::default()
        } else {
            Arc::new(self.edits.weights.clone())
        };
        MeshOptions {
            hidden: self.parts.hidden.clone(),
            weights,
            fitted,
            wire: self.look.wire,
            materials: self.look.materials,
            normals: self.look.normals,
            line_color: line,
            grid: self.look.grid.then(|| rgba(tokens.fg3.opacity(0.5))),
        }
    }

    /// What could not be read or drawn.
    pub fn warnings(&self) -> Vec<SharedString> {
        let Some(shown) = &self.shown else { return Vec::new() };
        let scene = shown.mesh.scene();
        let refused = shown.mesh.failed_textures().into_iter().filter_map(|index| {
            let file = &scene.textures.get(index)?.name;
            Some(t!("mods.efmr3d.textureFailed", file = file).into())
        });
        scene.warnings.iter().map(|text| text.clone().into()).chain(refused).collect()
    }
}

/// A drag that is going on, and whether the wheel is ours. Shared with the handlers of a frame.
#[derive(Clone, Default)]
pub(super) struct Gesture(Rc<GestureState>);

#[derive(Default)]
struct GestureState {
    drag: RefCell<Option<Drag>>,
    active: Cell<bool>,
}

struct Drag {
    last: Point<Pixels>,
    pan: bool,
    moved: bool,
}

impl Gesture {
    pub fn is_dragging(&self) -> bool {
        self.0.drag.borrow().as_ref().is_some_and(|drag| drag.moved)
    }

    /// The wheel zooms instead of scrolling the page.
    pub fn is_active(&self) -> bool {
        self.0.active.get()
    }

    pub(super) fn release(&self) {
        self.0.active.set(false);
    }

    pub(super) fn begin(&self, at: Point<Pixels>, pan: bool) {
        *self.0.drag.borrow_mut() = Some(Drag { last: at, pan, moved: false });
    }

    /// How far the pointer went since the last call, and whether that moves the model sideways.
    pub(super) fn step(&self, at: Point<Pixels>) -> Option<(Point<Pixels>, bool)> {
        let mut drag = self.0.drag.borrow_mut();
        let drag = drag.as_mut()?;
        let delta = at - drag.last;
        if !drag.moved && f32::from(delta.x).hypot(delta.y.into()) < 3. {
            return None;
        }
        drag.moved = true;
        drag.last = at;
        Some((delta, drag.pan))
    }

    /// Ends the drag. A press without a drag turns the wheel on or off.
    pub(super) fn end(&self) -> bool {
        let Some(drag) = self.0.drag.borrow_mut().take() else { return false };
        if !drag.moved && !drag.pan {
            self.0.active.set(!self.0.active.get());
        }
        true
    }
}
