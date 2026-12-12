//! Left click to approach, then confirm a green footprint. Right click to
//! return to orbit, Tab to change body, top-left button to pause rotation.
//! Run with --replay for the repeatable two-body camera pass in ADR 0052.

#[cfg(test)]
mod tests;
mod view;

use engine_app::canvas::{Affine2, Rect, Vec2};
use engine_app::core::glam::{DQuat, DVec3, Vec3};
use engine_app::platform::{Input, KeyCode, MouseButton, PhysicalKey, WindowDesc};
use engine_app::reference::{FrameId, FrameSnapshot, Pose};
use engine_app::runtime::{RuntimeId, RuntimeObjects};
use engine_app::scene::{Camera, DirectionalLight, HemisphereLight, Mesh, MeshRegistry};
use engine_app::surface::{CellId, Landing, LandingAction, Surface};
use engine_app::{App, GameTime, RenderError};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

const ROOT: u64 = 7;
const APPROACH: u64 = 90;
const PASS: u64 = 120;

struct Planet {
    seed: u64,
    body: RuntimeId,
    marker: RuntimeId,
    grid: Surface,
    radius: f64,
    seam: CellId,
}

impl Planet {
    fn new(ids: &mut RuntimeObjects<()>, seed: u64, frequency: u16) -> Self {
        let body = ids.insert(());
        let radius = 0.8 * f64::from(frequency);
        let grid = Surface::generate(body, seed, frequency, radius).unwrap();
        let seam = grid
            .cells()
            .find(|&id| {
                grid.center(id).unwrap().y == 0.
                    && grid.neighbors(id).any(|n| grid.patch(n) != grid.patch(id))
            })
            .unwrap();
        Self {
            seed,
            body,
            marker: ids.insert(()),
            grid,
            radius,
            seam,
        }
    }

    fn preview(&self, id: CellId) -> [CellId; 3] {
        let mut ring = self.grid.neighbors(id);
        let first = ring.next().unwrap();
        let second = ring.next().unwrap();
        let across = std::iter::once(second)
            .chain(ring)
            .find(|&n| self.grid.patch(id) != self.grid.patch(n))
            .unwrap_or(second);
        [id, first, across]
    }

    fn snapshot(&self, time: GameTime) -> FrameSnapshot {
        let t = time.elapsed.as_secs_f64();
        let seam = self.grid.center(self.seam).unwrap().normalize();
        let rotation = DQuat::from_rotation_y(0.18 * t) * DQuat::from_rotation_arc(seam, DVec3::Z);
        let origin = DVec3::new(1e9 + 30. * t.sin(), 0., 40. * t.cos());
        FrameSnapshot::new(time, ROOT, [(self.body.frame(), origin, rotation)]).unwrap()
    }
}

struct Demo {
    planets: [Planet; 2],
    active: usize,
    landing: Landing,
    zoom: f64,
    start: DQuat,
}

impl Demo {
    fn new() -> Self {
        let mut ids = RuntimeObjects::new(ROOT);
        Self {
            planets: [
                Planet::new(&mut ids, 42, 200),
                Planet::new(&mut ids, 43, 100),
            ],
            active: 0,
            landing: Landing::default(),
            zoom: 0.,
            start: DQuat::IDENTITY,
        }
    }

    fn orbit(&mut self, active: usize) {
        self.active = active;
        self.landing = Landing::default();
        self.zoom = 0.;
    }

    fn eye(&self, snapshot: &FrameSnapshot) -> Pose {
        let p = &self.planets[self.active];
        let center = snapshot
            .convert(
                Pose {
                    frame: p.body.frame(),
                    position: DVec3::ZERO,
                    orientation: DQuat::IDENTITY,
                },
                FrameId::root(ROOT),
            )
            .unwrap();
        let z = self.zoom * self.zoom * (3. - 2. * self.zoom);
        let orientation = match self.landing.region() {
            None => DQuat::IDENTITY,
            Some(id) => {
                let target = p.grid.center(id).unwrap().normalize();
                let finish = DQuat::from_rotation_arc(self.start * DVec3::Z, target) * self.start;
                center.orientation * self.start.slerp(finish, z)
            }
        };
        let altitude = 10. * (p.radius * 0.14).powf(1. - z);
        Pose {
            frame: center.frame,
            orientation,
            position: center.position + orientation * DVec3::Z * (p.radius + altitude),
        }
    }

    fn point(&mut self, snapshot: &FrameSnapshot, ray: DVec3, action: LandingAction) {
        let eye = self.eye(snapshot);
        let p = &mut self.planets[self.active];
        let hit = p.grid.pick(snapshot, eye, ray);
        if action == LandingAction::Focus && hit.is_some() {
            self.start = snapshot.convert(eye, p.body.frame()).unwrap().orientation;
        }
        if let Some(id) = self.landing.update(&p.grid, action, hit, |id| {
            p.grid.footprint(p.marker).is_none() && p.grid.validate(&p.preview(id)).is_ok()
        }) {
            let cells = p.preview(id);
            p.grid.reserve(p.marker, &cells).unwrap();
            println!("Landing {:?} on {:?}", cells, p.body);
        }
    }

    fn replay(&mut self, tick: u64, snapshot: &FrameSnapshot) {
        if tick == 10 {
            let p = &self.planets[self.active];
            let eye = snapshot
                .convert(self.eye(snapshot), p.body.frame())
                .unwrap();
            let ray = eye.orientation.conjugate() * (p.grid.center(p.seam).unwrap() - eye.position);
            self.point(snapshot, ray, LandingAction::Focus);
            assert_eq!(self.landing.region(), Some(self.planets[self.active].seam));
        }
        if tick == 105 {
            self.point(snapshot, DVec3::NEG_Z, LandingAction::Hover);
            assert_eq!(self.landing.highlight(), self.landing.region());
        }
        if tick == 110 {
            self.point(snapshot, DVec3::NEG_Z, LandingAction::Confirm);
            let p = &self.planets[self.active];
            assert_eq!(p.grid.footprint(p.marker).unwrap(), p.preview(p.seam));
        }
    }
}

fn pointer_ray(pointer: Vec2, size: Vec2) -> DVec3 {
    let xy = (2. * pointer - size) * (Camera::default().vertical_fov * 0.5).tan() / size.y;
    DVec3::new(xy.x as f64, -xy.y as f64, -1.)
}

fn main() -> Result<(), RenderError> {
    let replay = std::env::args().any(|arg| arg == "--replay");
    let mut demo = Demo::new();
    let mut meshes = MeshRegistry::default();
    let size = Rc::new(Cell::new(Vec2::new(1280., 720.)));
    let viewport = size.clone();
    let paused = Rc::new(Cell::new(false));
    let hud = paused.clone();
    let mut app = App::new()
        .with_window(
            WindowDesc::new("rgine | Planet surface   •   Tab: switch   RMB: orbit")
                .with_size(1280, 720),
        )
        .with_directional_light(DirectionalLight::new(Vec3::new(-0.45, 0.65, 0.75), 3.2).unwrap())
        .with_hemisphere_light(HemisphereLight::new(Vec3::splat(0.52), Vec3::splat(0.28)).unwrap())
        .with_canvas(move |_, v, _, canvas| {
            let [w, h] = v.physical_size();
            viewport.set(Vec2::new(w as f32, h as f32));
            let scale = v.display_scale();
            let rect =
                |x, y, w, h| Rect::from_min_size(Vec2::new(x, y) / scale, Vec2::new(w, h) / scale);
            canvas.solid_quad(
                rect(0., 0., 52., 52.),
                Affine2::IDENTITY,
                [0.04, 0.08, 0.15, 1.],
            );
            for x in [18., 29.] {
                let color = if hud.get() {
                    [1., 0.52, 0.08, 1.]
                } else {
                    [0.6, 0.86, 1., 1.]
                };
                canvas.solid_quad(rect(x, 16., 5., 20.), Affine2::IDENTITY, color);
            }
            Ok(())
        });
    let view = view::View::new(&demo.planets, &mut meshes, app.world_mut());
    let mut pointer = Vec2::ZERO;
    let mut time = GameTime::default();
    app.add_system(move |_, commands, step, _| {
        let tick = (step.index() - 1) % PASS;
        if replay && step.index() == PASS + 1 {
            demo.orbit(1);
        }
        let mut clicked = None;
        if !replay {
            for event in step.input() {
                match event.input {
                    Input::PointerMoved { x, y } => pointer = Vec2::new(x as f32, y as f32),
                    Input::MouseButton {
                        button: MouseButton::Left,
                        pressed: true,
                    } => clicked = Some(pointer),
                    Input::MouseButton {
                        button: MouseButton::Right,
                        pressed: true,
                    } => {
                        clicked = None;
                        demo.orbit(demo.active);
                    }
                    Input::Key {
                        key: PhysicalKey::Code(KeyCode::Tab),
                        pressed: true,
                        repeat: false,
                    } => {
                        clicked = None;
                        demo.orbit(1 - demo.active);
                    }
                    _ => {}
                }
            }
        }
        if !paused.get() {
            time.elapsed += step.delta();
            time.tick += 1;
        }
        let snapshot = demo.planets[demo.active].snapshot(time);
        if demo.landing.region().is_some() {
            demo.zoom = (demo.zoom + 1. / APPROACH as f64).min(1.);
        }
        if replay {
            demo.replay(tick, &snapshot);
        } else {
            let click = clicked.is_some();
            let position = clicked.unwrap_or(pointer);
            let ray = pointer_ray(position, size.get());
            if position.max_element() < 52. {
                if click {
                    paused.set(!paused.get());
                    demo.point(&snapshot, ray, LandingAction::Consumed);
                }
            } else if demo.zoom == 1. {
                demo.point(
                    &snapshot,
                    ray,
                    if click {
                        LandingAction::Confirm
                    } else {
                        LandingAction::Hover
                    },
                );
            } else if click && demo.landing.region().is_none() {
                demo.point(&snapshot, ray, LandingAction::Focus);
            }
        }
        let counts = view.draw(commands, &demo, &snapshot, demo.eye(&snapshot));
        if replay && matches!(tick, 10 | 55 | 105) {
            println!(
                "body {} tick {tick}: {} cells, {} triangles",
                demo.active, counts.0, counts.1
            );
        }
    });
    let clear = [0.003, 0.007, 0.018, 1.];
    if replay {
        let mut clock = App::new().into_simulation();
        clock.start_recording();
        for _ in 0..2 * PASS {
            clock.advance(Duration::from_nanos(16_666_667));
        }
        let report =
            app.run_scene_replay(meshes, clear, clock.finish_recording().unwrap(), 0, None)?;
        println!("Presented {} frames", report.presented_frames);
        Ok(())
    } else {
        app.run_scene(meshes, clear)
    }
}
