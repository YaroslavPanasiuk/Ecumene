//! `--bench-pan`: moves the map for ten seconds and reports how smoothly it went. `--bench-game=lakes` does so
//! while a game about everything asks about lakes, or about another group.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use atlas_core::game::Mark;
use atlas_core::geography::{FeatureId, Group};
use gtk::{glib, prelude::*};

use crate::map::{Look, MapView};

const SECONDS: f32 = 10.0;

/// How long a game has for preparing its outlines, in seconds.
const PREPARING: f32 = 3.0;

pub fn run(map: &MapView, started: Instant, game: Option<Group>) {
    let frames: Rc<RefCell<Vec<(f32, f32)>>> = Rc::default();
    let begin: RefCell<Option<Instant>> = RefCell::new(None);
    let last = RefCell::new(Instant::now());
    let game_since: Cell<Option<Instant>> = Cell::new(None);
    map.add_tick_callback(move |map, _| {
        if !map.is_ready() {
            return glib::ControlFlow::Continue;
        }
        if let Some(group) = game {
            let since = game_since.get().unwrap_or_else(|| {
                map.set_look(Some(everything(group)));
                Instant::now()
            });
            game_since.set(Some(since));
            if since.elapsed().as_secs_f32() < PREPARING {
                return glib::ControlFlow::Continue;
            }
        }
        let begin = *begin.borrow_mut().get_or_insert_with(|| {
            println!("first map frame after {:?}", started.elapsed());
            Instant::now()
        });
        let t = begin.elapsed().as_secs_f32();
        let took = last.replace(Instant::now()).elapsed().as_secs_f32() * 1000.0;
        let size = (map.width() as f32, map.height() as f32);
        let projection = map.camera().projection;
        let zoom = map.camera().zoom(size);
        frames.borrow_mut().push((zoom, took));
        if t > SECONDS {
            report(&frames.borrow());
            std::process::exit(0);
        }
        // Zooms in to 60x over central Europe and out again, panning throughout.
        let mut camera = crate::map::camera::Camera::fit(size, projection);
        let center = projection.project(19.6 + 7.0 * f64::from((t * 1.3).sin()), 52.5);
        let phase = (t / SECONDS * std::f32::consts::PI).sin();
        camera.center = center;
        camera.zoom_at((size.0 / 2.0, size.1 / 2.0), 60f32.powf(phase), size);
        camera.center = center;
        map.set_camera(camera);
        glib::ControlFlow::Continue
    });
}

/// More marks and targets than there are things of either kind.
fn everything(group: Group) -> Look {
    let all = vec![Mark::Open; 5000];
    Look {
        marks: all.clone(),
        features: all,
        group: Some(group),
        targets: (0..5000).map(FeatureId).collect(),
        finished: None,
        playing: true,
    }
}

fn report(frames: &[(f32, f32)]) {
    let line = |name: &str, low: f32, high: f32| {
        let mut ms: Vec<f32> =
            frames.iter().skip(5).filter(|f| f.0 >= low && f.0 < high).map(|f| f.1).collect();
        ms.sort_by(f32::total_cmp);
        if let Some(last) = ms.len().checked_sub(1) {
            let at = |q: f32| ms[(last as f32 * q) as usize];
            println!(
                "{name}: {} frames, p50 {:.1} ms, p95 {:.1} ms, worst {:.1} ms",
                ms.len(),
                at(0.5),
                at(0.95),
                ms[last]
            );
        }
    };
    line("all", 0.0, f32::MAX);
    line("zoom 1-2", 0.0, 2.0);
    line("zoom 2-15", 2.0, 15.0);
    line("zoom 15-60", 15.0, f32::MAX);
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for l in status.lines().filter(|l| l.starts_with("VmRSS") || l.starts_with("Rss")) {
        println!("{l}");
    }
}
