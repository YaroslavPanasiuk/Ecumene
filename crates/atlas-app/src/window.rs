//! The main window.

use std::rc::Rc;

use gtk::{gio, glib, prelude::*};

use crate::map::MapView;
use crate::store;

pub struct Window {
    pub window: adw::ApplicationWindow,
    pub map: MapView,
}

impl Window {
    pub fn new(app: &adw::Application) -> Rc<Self> {
        let map = MapView::default();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&map));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Ecumene")
            .default_width(1200)
            .default_height(720)
            .content(&view)
            .build();
        let this = Rc::new(Self { window, map });
        glib::spawn_future_local(glib::clone!(
            #[weak]
            this,
            async move { this.load().await }
        ));
        this
    }

    /// Reads the world on a worker thread, so that the window appears at once.
    async fn load(&self) {
        match gio::spawn_blocking(store::load_bundled).await {
            Ok(Ok(atlas)) => self.map.set_atlas(std::sync::Arc::new(atlas)),
            Ok(Err(error)) => glib::g_critical!("ecumene", "cannot load the world: {error:#}"),
            Err(_) => glib::g_critical!("ecumene", "loading the world failed unexpectedly"),
        }
    }
}
