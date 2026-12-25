//! The main window.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gtk::{gio, glib, prelude::*};

use crate::hover_card::HoverCard;
use crate::map::MapView;
use crate::store::{self, Atlas};

pub struct Window {
    pub window: adw::ApplicationWindow,
    pub map: MapView,
    card: HoverCard,
    atlas: RefCell<Option<Arc<Atlas>>>,
}

impl Window {
    pub fn new(app: &adw::Application) -> Rc<Self> {
        let map = MapView::default();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        let card = HoverCard::new();
        let overlay = gtk::Overlay::builder().child(&map).build();
        overlay.add_overlay(&card.root);
        view.set_content(Some(&overlay));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Ecumene")
            .default_width(1200)
            .default_height(720)
            .content(&view)
            .build();
        let this = Rc::new(Self { window, map, card, atlas: RefCell::default() });
        this.connect_map();
        glib::spawn_future_local(glib::clone!(
            #[weak]
            this,
            async move { this.load().await }
        ));
        this
    }

    fn connect_map(self: &Rc<Self>) {
        self.map.connect_local(
            "hovered",
            false,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                None,
                move |_| {
                    if let Some(atlas) = this.atlas.borrow().as_deref() {
                        this.card.follow(&this.map, &atlas.world);
                    }
                    None
                }
            ),
        );
        self.map.connect_local(
            "activated",
            false,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                None,
                move |_| {
                    this.map.select(this.map.activated());
                    None
                }
            ),
        );
        self.map.connect_local(
            "dismissed",
            false,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                None,
                move |_| {
                    this.map.select(None);
                    None
                }
            ),
        );
    }

    fn show(&self, atlas: Arc<Atlas>) {
        self.card.reset();
        // Stored first, because the map announces what is under the pointer straight away.
        self.atlas.replace(Some(atlas.clone()));
        self.map.set_atlas(atlas);
    }

    /// Reads the world on a worker thread, so that the window appears at once.
    async fn load(&self) {
        match gio::spawn_blocking(store::load_bundled).await {
            Ok(Ok(atlas)) => self.show(Arc::new(atlas)),
            Ok(Err(error)) => glib::g_critical!("ecumene", "cannot load the world: {error:#}"),
            Err(_) => glib::g_critical!("ecumene", "loading the world failed unexpectedly"),
        }
    }
}
