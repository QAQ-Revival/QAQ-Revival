//! What lies behind the pages: the user's wallpaper, or light in the colours of the current game.

use std::time::Duration;

use gpui_kit::Entity;
use qaqr_core::{config, games::icons, task};
use qaqr_ui::{
    ambient::{Ambient, Scene},
    prelude::*,
    wallpaper::WallpaperChanged,
};

/// Keeps the background in step with the game and the settings.
pub struct Scenery {
    ambient: Entity<Ambient>,
    looking: Option<Task<()>>,
}

/// Seconds until the icon is asked for again.
const RETRY: [u64; 5] = [2, 5, 15, 60, 300];

/// From this level on there is nothing but the window colour.
const PLAIN_LEVEL: u8 = 3;

impl Scenery {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.subscribe(&cx.session(), |scenery, _, event: &SessionEvent, cx| {
            if matches!(event, SessionEvent::GameSwitched) {
                scenery.update(cx);
            }
        })
        .detach();
        cx.observe_global::<WallpaperChanged>(|scenery, cx| scenery.update(cx)).detach();
        let mut scenery = Self { ambient: cx.new(|_| Ambient::default()), looking: None };
        scenery.update(cx);
        scenery
    }

    pub fn ambient(&self) -> Entity<Ambient> {
        self.ambient.clone()
    }

    /// Call it as well when the compatibility level changed.
    pub fn update(&mut self, cx: &mut Context<Self>) {
        self.looking = None;
        if config::compatibility_level() >= PLAIN_LEVEL {
            return self.show(Scene::Plain, cx);
        }
        let game = cx.session().read(cx).game().cloned();
        let Wallpaper { path, blur, overlay, focus } = Wallpaper::load(game.as_ref().map(|game| game.id.as_str()));
        if let Some(path) = path {
            return self.show(Scene::Wallpaper { path, blur, overlay, focus }, cx);
        }
        let urls = game.map(|game| icons::addresses(&game)).unwrap_or_default();
        if urls.is_empty() {
            return;
        }
        self.looking = Some(cx.spawn(async move |this, cx| {
            // The network may come later than the program.
            for pause in RETRY {
                let urls = urls.clone();
                match task::attempt(move || icons::icon_file(&urls)).await {
                    Ok(icon) => {
                        let _ = this.update(cx, |this, cx| this.show(Scene::Glow(icon), cx));
                        return;
                    }
                    Err(error) => log::debug!("no light: {error:#}"),
                }
                // Not the light of the game before.
                let _ = this.update(cx, |this, cx| this.show(Scene::Plain, cx));
                cx.background_executor().timer(Duration::from_secs(pause)).await;
            }
        }));
    }

    fn show(&self, scene: Scene, cx: &mut Context<Self>) {
        self.ambient.update(cx, |ambient, cx| ambient.show(scene, cx));
    }
}
