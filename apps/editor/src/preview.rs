use std::collections::HashMap;

use engine_asset::{AssetGuid, ImportCache, gltf_prop};
use engine_core::glam::{Mat4, Vec3};
use engine_ecs::Component;
use engine_render::{
    canvas::Vec2,
    scene::{Mesh, MeshKey, MeshRegistry, Scene, SceneCamera, SceneObject},
};
use engine_scene::{ObjectId, TruthError, TruthObject};
use serde::de::DeserializeOwned;

use crate::{
    assets::MeshAsset,
    document::Document,
    gizmo::{Pose, Scale},
};

const NODE_COLOR: [f32; 4] = [0.12, 0.42, 0.67, 1.0];
const SELECTED_COLOR: [f32; 4] = [1.0, 0.62, 0.12, 1.0];
const VERTICAL_FOV: f32 = std::f32::consts::FRAC_PI_3;

#[derive(Clone, Copy, Component)]
struct PreviewNode {
    id: ObjectId,
    pose: Pose,
    mesh: Option<AssetGuid>,
}

#[derive(Clone, Copy)]
struct Geometry {
    object: SceneObject,
    bounds: (Vec3, Vec3),
}

pub(crate) struct Preview {
    pub meshes: MeshRegistry,
    pub scene: Scene,
    mesh: MeshKey,
    object_ids: Vec<ObjectId>,
    geometry: Vec<Geometry>,
    poses: HashMap<ObjectId, Pose>,
    gesture: Option<(ObjectId, Pose)>,
    highlighted: Option<ObjectId>,
    revision: Option<u64>,
    assets_revision: Option<u64>,
    cache_dir: Option<tempfile::TempDir>,
    props: HashMap<AssetGuid, Result<Vec<Geometry>, String>>,
    pub diagnostics: Vec<(ObjectId, String)>,
    bounds: Option<(Vec3, Vec3)>,
    compile_error: Option<String>,
    camera_error: bool,
}

impl Preview {
    pub fn new() -> Self {
        let mut meshes = MeshRegistry::default();
        let mesh = meshes.insert(Mesh::cube());
        Self {
            meshes,
            scene: Scene::default(),
            mesh,
            object_ids: Vec::new(),
            geometry: Vec::new(),
            poses: HashMap::new(),
            gesture: None,
            highlighted: None,
            revision: None,
            assets_revision: None,
            cache_dir: None,
            props: HashMap::new(),
            diagnostics: Vec::new(),
            bounds: None,
            compile_error: None,
            camera_error: false,
        }
    }

    pub fn update(&mut self, document: &Document<'_>, region: Option<[u32; 4]>) -> Option<&str> {
        if self.revision != Some(document.revision()) {
            self.compile_error = self.rebuild(document).err();
            self.revision = Some(document.revision());
        }
        if let Some(error) = &self.compile_error {
            return Some(error);
        }
        if self.highlighted != document.selected {
            for ((&id, object), geometry) in self
                .object_ids
                .iter()
                .zip(&mut self.scene.objects)
                .zip(&self.geometry)
            {
                object.color = if Some(id) == document.selected {
                    SELECTED_COLOR
                } else {
                    geometry.object.color
                };
            }
            self.highlighted = document.selected;
        }
        self.scene.camera = None;
        self.camera_error = false;
        if let Some(((min, max), [_, _, width, height])) = self.bounds.zip(region) {
            let center = min * 0.5 + max * 0.5;
            let radius = ((max - center).length() + 0.87).max(1.0);
            self.scene.camera = frame_camera(center, radius, width as f32 / height as f32);
            self.camera_error = self.scene.camera.is_none();
        }
        self.error()
    }

    pub fn error(&self) -> Option<&str> {
        self.compile_error.as_deref().or_else(|| {
            self.camera_error
                .then_some("The scene positions exceed the preview camera range.")
        })
    }

    pub fn pose(&self, id: ObjectId) -> Option<Pose> {
        self.poses.get(&id).copied()
    }

    pub fn show_gesture(&mut self, next: Option<(ObjectId, Pose)>) {
        if self.gesture == next {
            return;
        }
        let previous = self.gesture.map(|(id, _)| id);
        for ((&id, object), geometry) in self
            .object_ids
            .iter()
            .zip(&mut self.scene.objects)
            .zip(&self.geometry)
        {
            if let Some((_, pose)) = next.filter(|(dragged, _)| *dragged == id) {
                object.transform = pose.matrix() * geometry.object.transform;
            } else if Some(id) == previous {
                object.transform = self.poses[&id].matrix() * geometry.object.transform;
            }
        }
        self.gesture = next;
    }

    pub fn pick(
        &mut self,
        document: &Document<'_>,
        region: [u32; 4],
        pointer: Vec2,
    ) -> Option<ObjectId> {
        let [x, y, width, height] = region;
        // Use the same pixel centre and physical viewport as the rasterizer.
        let pixel = pointer.floor() + Vec2::splat(0.5);
        let origin = Vec2::new(x as f32, y as f32);
        let size = Vec2::new(width as f32, height as f32);
        if !origin.cmple(pixel).all() || !pixel.cmplt(origin + size).all() {
            return None;
        }
        if self.update(document, Some(region)).is_some() {
            return None;
        }
        let inverse_clip = self
            .scene
            .camera?
            .clip_from_world([width, height])?
            .inverse();
        let uv = (pixel - origin) / size;
        let ndc = Vec2::new(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y);
        let near = inverse_clip.project_point3(ndc.extend(0.0));
        let far = inverse_clip.project_point3(ndc.extend(1.0));
        let ray = far - near;
        if !near.is_finite() || !ray.is_finite() || ray == Vec3::ZERO {
            return None;
        }

        let mut closest = None;
        let mut distance = f32::INFINITY;
        for ((&id, object), geometry) in self
            .object_ids
            .iter()
            .zip(&self.scene.objects)
            .zip(&self.geometry)
        {
            let inverse = object.transform.inverse();
            if !inverse.is_finite() {
                continue;
            }
            let local_origin = inverse.transform_point3(near);
            let local_ray = inverse.transform_vector3(ray);
            if let Some(hit) = box_hit(local_origin, local_ray, geometry.bounds)
                && hit < distance
            {
                closest = Some(id);
                distance = hit;
            }
        }
        closest
    }

    fn rebuild(&mut self, document: &Document<'_>) -> Result<(), String> {
        if self.assets_revision != Some(document.assets.revision) {
            if !self.props.is_empty() {
                self.props.clear();
                self.meshes = MeshRegistry::default();
                self.mesh = self.meshes.insert(Mesh::cube());
            }
            self.assets_revision = Some(document.assets.revision);
        }
        self.object_ids.clear();
        self.geometry.clear();
        self.poses.clear();
        self.gesture = None;
        self.diagnostics.clear();
        self.highlighted = None;
        self.scene.objects.clear();
        self.scene.camera = None;
        self.bounds = None;

        let mut fallback_index = 0;
        let compilation = document.truth().compile(|id, object, _| {
            let position = match optional_field::<[f32; 3]>(object, "position")? {
                Some(position) => Vec3::from_array(position),
                None => {
                    let index = fallback_index;
                    fallback_index += 1;
                    Vec3::new((index % 8) as f32 * 1.5, 0.0, (index / 8) as f32 * 1.5)
                }
            };
            let pose = Pose {
                position,
                rotation: optional_field::<[f32; 3]>(object, "rotation")?
                    .map_or(Vec3::ZERO, Vec3::from_array),
                scale: optional_field::<Scale>(object, "scale")?
                    .map_or(Vec3::ONE, |scale| Vec3::from_array(scale.0)),
            };
            if !pose.matrix().is_finite() || pose.scale.min_element() <= 0.0 {
                return Err("expected a finite transform with positive scale".to_owned());
            }
            let mesh = match optional_field::<MeshAsset>(object, "mesh") {
                Ok(mesh) => mesh.map(|asset| asset.0),
                Err(error) => {
                    self.diagnostics.push((id, error));
                    return Ok(None);
                }
            };
            Ok(Some(PreviewNode { id, pose, mesh }))
        });
        let world = compilation
            .map_err(|error| error.to_string())?
            .into_compiled()
            .instantiate(|world, entity, &node, _| {
                if let Some(node) = node {
                    world
                        .insert(entity, node)
                        .map_err(|_| "preview entity disappeared during loading")?;
                }
                Ok::<_, &str>(())
            })
            .map_err(|error| error.to_string())?;
        world.query::<&PreviewNode>().for_each(|_, node| {
            self.poses.insert(node.id, node.pose);
            let transform = node.pose.matrix();
            if let Some(guid) = node.mesh {
                let prop = self.props.entry(guid).or_insert_with(|| {
                    load_prop(document, guid, &mut self.cache_dir, &mut self.meshes)
                        .map_err(|error| format!("mesh {guid}: {error}"))
                });
                match prop {
                    Ok(geometry) => {
                        for &part in geometry.iter() {
                            push_geometry(
                                &mut self.geometry,
                                &mut self.scene.objects,
                                &mut self.object_ids,
                                &mut self.bounds,
                                node.id,
                                transform,
                                part,
                            );
                        }
                    }
                    Err(error) => self.diagnostics.push((node.id, error.clone())),
                }
            } else {
                let cube = Geometry {
                    object: SceneObject {
                        mesh: self.mesh,
                        transform: Mat4::IDENTITY,
                        color: NODE_COLOR,
                    },
                    bounds: (Vec3::splat(-0.5), Vec3::splat(0.5)),
                };
                push_geometry(
                    &mut self.geometry,
                    &mut self.scene.objects,
                    &mut self.object_ids,
                    &mut self.bounds,
                    node.id,
                    transform,
                    cube,
                );
            }
        });
        self.diagnostics.sort_unstable();
        Ok(())
    }
}

fn optional_field<T: DeserializeOwned + 'static>(
    object: &TruthObject,
    name: &str,
) -> Result<Option<T>, String> {
    match object
        .property(name)
        .map(|value| value.read::<T>())
        .transpose()
    {
        Err(TruthError::PropertyType { .. }) => Ok(None),
        result => result.map_err(|error| format!("{name}: {error}")),
    }
}

fn push_geometry(
    geometry: &mut Vec<Geometry>,
    objects: &mut Vec<SceneObject>,
    ids: &mut Vec<ObjectId>,
    scene_bounds: &mut Option<(Vec3, Vec3)>,
    id: ObjectId,
    transform: Mat4,
    part: Geometry,
) {
    let mut object = part.object;
    object.transform = transform * object.transform;
    let (min, max) = part.bounds;
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            for z in [min.z, max.z] {
                let point = object.transform.transform_point3(Vec3::new(x, y, z));
                *scene_bounds = Some(scene_bounds.map_or((point, point), |(min, max)| {
                    (min.min(point), max.max(point))
                }));
            }
        }
    }
    geometry.push(part);
    ids.push(id);
    objects.push(object);
}

fn load_prop(
    document: &Document<'_>,
    guid: AssetGuid,
    cache_dir: &mut Option<tempfile::TempDir>,
    meshes: &mut MeshRegistry,
) -> std::io::Result<Vec<Geometry>> {
    let (path, source) = document.assets.mesh(guid)?;
    if cache_dir.is_none() {
        *cache_dir = Some(tempfile::tempdir()?);
    }
    let cache = ImportCache::new(cache_dir.as_ref().unwrap().path());
    let artifact = gltf_prop::import(&path, &cache, &source.importer_settings)?;
    let prop = gltf_prop::Prop::load(&artifact)?;
    let instances = meshes.register_prop(&prop)?;
    if instances.is_empty() {
        return Err(std::io::Error::other("no renderable glTF geometry"));
    }
    let local_bounds = prop.instances.iter().flat_map(|instance| {
        prop.meshes[instance.mesh].iter().map(|primitive| {
            primitive
                .positions
                .iter()
                .copied()
                .map(Vec3::from_array)
                .fold(
                    (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
                    |(min, max), point| (min.min(point), max.max(point)),
                )
        })
    });
    Ok(instances
        .into_iter()
        .zip(local_bounds)
        .map(|(object, bounds)| Geometry { object, bounds })
        .collect())
}

fn box_hit(origin: Vec3, ray: Vec3, (min, max): (Vec3, Vec3)) -> Option<f32> {
    let mut enter = 0.0_f32;
    let mut exit = 1.0_f32;
    for axis in 0..3 {
        let (origin, direction) = (origin[axis], ray[axis]);
        if direction == 0.0 {
            if !(min[axis]..=max[axis]).contains(&origin) {
                return None;
            }
            continue;
        }
        let a = (min[axis] - origin) / direction;
        let b = (max[axis] - origin) / direction;
        enter = enter.max(a.min(b));
        exit = exit.min(a.max(b));
        if enter > exit {
            return None;
        }
    }
    Some(enter)
}

fn frame_camera(center: Vec3, radius: f32, aspect: f32) -> Option<SceneCamera> {
    let half_vertical_fov = VERTICAL_FOV * 0.5;
    let half_horizontal_fov = (half_vertical_fov.tan() * aspect).atan();
    let distance = radius * 1.2 / half_horizontal_fov.min(half_vertical_fov).sin();
    let direction = Vec3::new(0.8, 0.65, 1.0).normalize();
    // Build the view from a fixed orientation to preserve it for distant levels.
    let view = Mat4::look_at_rh(direction * distance, Vec3::ZERO, Vec3::Y)
        * Mat4::from_translation(-center);
    let far = distance + radius * 2.0;
    (view.is_finite() && far.is_finite()).then_some(SceneCamera {
        view,
        vertical_fov: VERTICAL_FOV,
        near: (distance - radius * 1.5).max(0.05),
        far,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::registry;

    #[test]
    fn rebuilds_preview_after_hierarchy_edits_and_opening_a_saved_level() {
        let registry = registry();
        let mut document = Document::new(&registry);
        let mut preview = Preview::new();
        let region = Some([200, 140, 600, 400]);
        assert_eq!(preview.update(&document, region), None);
        assert!(preview.scene.objects.is_empty());
        document.add().unwrap();
        let root = document.selected.unwrap();
        document.add().unwrap();
        document.selected = None;
        assert_eq!(preview.update(&document, region), None);
        let saved_objects = preview.scene.objects.clone();
        assert_eq!(saved_objects.len(), 2);
        assert_ne!(saved_objects[0].transform, saved_objects[1].transform);

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("preview.scene.ron");
        document.save(&path).unwrap();
        document.delete(root).unwrap();
        assert_eq!(preview.update(&document, region), None);
        assert!(preview.scene.objects.is_empty());
        document.open(&path).unwrap();
        assert_eq!(preview.update(&document, region), None);
        assert_eq!(preview.scene.objects, saved_objects);
        assert_eq!(preview.update(&document, None), None);
        assert!(preview.scene.camera.is_none());
        assert_eq!(preview.update(&document, region), None);
        assert!(preview.scene.camera.is_some());
    }

    #[test]
    fn frames_authored_positions_in_wide_and_narrow_regions() {
        let registry = registry();
        let mut document = Document::new(&registry);
        let mut preview = Preview::new();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("positioned.scene.ron");
        let positions = [Vec3::new(200.0, 4.0, -2.0), Vec3::new(210.0, 2.0, -5.0)];
        write_positions(&path, &positions);
        document.open(&path).unwrap();
        for region @ [x, y, width, height] in [[10, 20, 860, 360], [10, 20, 250, 510]] {
            assert_eq!(preview.update(&document, Some(region)), None);
            let camera = preview.scene.camera.unwrap();
            let clip = camera.clip_from_world([width, height]).unwrap();
            assert_eq!(preview.scene.objects.len(), positions.len());
            for (object, position) in preview.scene.objects.iter().zip(positions) {
                assert_eq!(object.transform, Mat4::from_translation(position));
                for x in [-0.5, 0.5] {
                    for y in [-0.5, 0.5] {
                        for z in [-0.5, 0.5] {
                            let ndc = clip.project_point3(position + Vec3::new(x, y, z));
                            assert!(ndc.x.abs() < 1.0 && ndc.y.abs() < 1.0);
                            assert!((0.0..1.0).contains(&ndc.z));
                        }
                    }
                }
            }
            for (&id, position) in preview.object_ids.clone().iter().zip(positions) {
                let ndc = clip.project_point3(position);
                let pixel = Vec2::new(
                    x as f32 + (ndc.x + 1.0) * 0.5 * width as f32,
                    y as f32 + (1.0 - ndc.y) * 0.5 * height as f32,
                );
                assert_eq!(preview.pick(&document, region, pixel), Some(id));
            }
        }
    }

    #[test]
    fn picks_the_front_cube_and_ignores_deleted_geometry() {
        let registry = registry();
        let mut document = Document::new(&registry);
        let mut preview = Preview::new();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("overlap.scene.ron");
        write_positions(&path, &[Vec3::ZERO, 2.0 * Vec3::new(0.8, 0.65, 1.0)]);
        document.open(&path).unwrap();
        let ids: Vec<_> = document.truth().objects().map(|(id, _)| id).collect();
        let region = [20, 30, 601, 401];
        let middle = Vec2::new(320.5, 230.5);

        assert_eq!(preview.pick(&document, region, middle), Some(ids[1]));
        document.selected = Some(ids[1]);
        document.delete(ids[1]).unwrap();
        assert_eq!(document.selected, None);
        assert_eq!(preview.pick(&document, region, middle), Some(ids[0]));
        assert_eq!(preview.pick(&document, region, Vec2::new(20.0, 30.0)), None);
        assert_eq!(
            preview.pick(&document, region, Vec2::new(19.9, 200.0)),
            None
        );
    }

    fn write_positions(path: &std::path::Path, positions: &[Vec3]) {
        let mut source = String::from("(schema_version: 2, objects: {");
        for (index, position) in positions.iter().enumerate() {
            let [x, y, z] = position.to_array();
            source.push_str(&format!(
                "\"00000000-0000-0000-0000-{:012}\": (
                    object_type: (name: \"rgine.level_node\", version: 1),
                    parent: None, properties: {{\"position\": ({x}, {y}, {z})}},
                ),",
                index + 1
            ));
        }
        source.push_str("})");
        std::fs::write(path, source).unwrap();
    }
}
