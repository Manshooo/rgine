//! Local desktop smoke test. Close one native window, then render on a second.
use engine_core::glam::{Mat4, Vec3};
use engine_platform::{
    Commands, Event, PlatformApp, SurfaceEvent, SurfaceSource, WindowDesc, WindowId,
};
use engine_render::{
    DrawOutcome, Drawable,
    resources::{BufferDescriptor, BufferKind},
    scene::{Mesh, MeshRegistry, Scene, SceneCamera, SceneObject},
};

#[derive(Default)]
struct Cycle {
    windows: Vec<WindowId>,
    pending: Option<(SurfaceSource, [u32; 2])>,
    drawable: Option<Drawable>,
    meshes: MeshRegistry,
    scene: Scene,
    previous: Option<(engine_render::resources::BufferHandle, usize)>,
}

impl PlatformApp for Cycle {
    fn surface_event(&mut self, event: SurfaceEvent) {
        match event {
            SurfaceEvent::Available(_, source, size) => self.pending = Some((source, size)),
            SurfaceEvent::Invalidating(_) => {
                self.pending = None;
                if let Some(drawable) = &mut self.drawable {
                    drawable.detach_surface();
                    assert!(drawable.canvas_viewport().is_err());
                }
            }
            _ => {}
        }
    }

    fn update(&mut self, events: &[Event], commands: &mut Commands) {
        if events.iter().any(|e| matches!(e, Event::Resumed)) && self.windows.is_empty() {
            commands.create_windows(&[WindowDesc::default()], &mut self.windows);
        }
        if let Some((source, size)) = self.pending.take() {
            if let Some(drawable) = &mut self.drawable {
                assert!(drawable.attach_surface(source, size).unwrap());
            } else {
                self.drawable = Some(Drawable::new(source, size).unwrap());
                self.scene.camera = Some(SceneCamera {
                    view: Mat4::IDENTITY,
                    vertical_fov: 1.0,
                    near: 0.1,
                    far: 10.0,
                });
                self.scene.objects.push(SceneObject {
                    mesh: self.meshes.insert(Mesh::cube().with_checkerboard()),
                    transform: Mat4::from_translation(Vec3::new(0., 0., -3.)),
                    color: [1.; 4],
                });
            }
        }
        let Some(drawable) = &mut self.drawable else {
            return;
        };
        if drawable
            .draw_scene([0., 0., 0., 1.], &self.meshes, &self.scene)
            .unwrap()
            != DrawOutcome::Presented
        {
            return;
        }
        let descriptor = BufferDescriptor {
            kind: BufferKind::Vertex,
            size: 16,
        };
        if let Some((handle, pipelines)) = self.previous {
            assert_eq!(
                drawable.resources().buffer_descriptor(handle).unwrap(),
                descriptor
            );
            assert_eq!(drawable.scene_pipeline_creations(), pipelines);
            println!(
                "Presented on two windows with the same buffer handle and {pipelines} pipelines"
            );
            drawable.detach_surface();
            commands.exit();
        } else {
            let handle = drawable.resources().create_buffer(descriptor).unwrap();
            self.previous = Some((handle, drawable.scene_pipeline_creations()));
            commands.close_windows(&self.windows);
            self.windows.clear();
            commands.create_windows(&[WindowDesc::default()], &mut self.windows);
        }
    }
}

fn main() {
    engine_platform::run(Cycle::default()).unwrap();
}
