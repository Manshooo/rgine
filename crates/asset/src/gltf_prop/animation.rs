use std::{collections::BTreeMap, fs, io, path::Path, time::Duration};

use glam::{Mat4, Quat, Vec3};
use gltf::{
    accessor::{DataType, Dimensions},
    animation::{Interpolation, Property, util::ReadOutputs},
    scene::Transform,
};

use super::{Prop, convert, invalid, read_source};

/// A default scene with rigid LINEAR and STEP channels. Clip indices follow glTF order.
pub struct AnimatedProp {
    prop: Prop,
    nodes: Vec<Node>,
    clips: Vec<Clip>,
}

struct Node {
    parent: Option<usize>,
    rest: Transform,
    mesh: bool,
}

struct Clip {
    duration: Duration,
    tracks: BTreeMap<usize, Tracks>,
}

#[derive(Default)]
struct Tracks {
    translation: Option<Keys<Vec3>>,
    rotation: Option<Keys<Quat>>,
    scale: Option<Keys<Vec3>>,
}

struct Keys<T> {
    times: Vec<f32>,
    values: Vec<T>,
    linear: bool,
}

impl<T: Copy> Keys<T> {
    fn sample(&self, t: f32, interpolate: impl Fn(T, T, f32) -> T) -> T {
        let next = self.times.partition_point(|&key| key <= t);
        let i = next.saturating_sub(1);
        if !self.linear || next == 0 || next == self.times.len() {
            return self.values[i];
        }
        let fraction = (t - self.times[i]) / (self.times[next] - self.times[i]);
        interpolate(self.values[i], self.values[next], fraction)
    }
}

impl AnimatedProp {
    /// Read the model and its buffers once, sharing geometry and curves across players.
    pub fn open(path: &Path) -> io::Result<Self> {
        let source = read_source(path, |p| fs::read(p))?;
        let mut nodes = Vec::new();
        let mut slots = BTreeMap::new();
        let prop = convert(&source.model, &source.buffers, |node, parent| {
            slots.insert(node.index(), nodes.len());
            nodes.push(Node {
                parent,
                rest: node.transform(),
                mesh: node.mesh().is_some(),
            });
        })?;
        let mut clips = Vec::new();
        for animation in source.model.animations() {
            let mut clip = Clip {
                duration: Duration::ZERO,
                tracks: BTreeMap::new(),
            };
            for channel in animation.channels() {
                let target = channel.target();
                let Some(&slot) = slots.get(&target.node().index()) else {
                    continue;
                };
                if matches!(nodes[slot].rest, Transform::Matrix { .. }) {
                    return Err(invalid("animated nodes require TRS"));
                }
                let sampler = channel.sampler();
                let linear = match sampler.interpolation() {
                    Interpolation::Linear => true,
                    Interpolation::Step => false,
                    Interpolation::CubicSpline => return Err(invalid("unsupported cubic channel")),
                };
                let input = sampler.input();
                let output = sampler.output();
                let dims = match target.property() {
                    Property::Translation | Property::Scale => Dimensions::Vec3,
                    Property::Rotation => Dimensions::Vec4,
                    Property::MorphTargetWeights => {
                        return Err(invalid("unsupported morph channel"));
                    }
                };
                if input.data_type() != DataType::F32
                    || input.dimensions() != Dimensions::Scalar
                    || output.data_type() != DataType::F32
                    || output.dimensions() != dims
                    || input.count() != output.count()
                {
                    return Err(invalid("invalid transform key format or count"));
                }
                let reader = channel.reader(|b| Some(&source.buffers[b.index()]));
                let times: Vec<_> = reader
                    .read_inputs()
                    .ok_or_else(|| invalid("missing key times"))?
                    .collect();
                if times.iter().any(|&t| !t.is_finite() || t < 0.)
                    || times.windows(2).any(|w| w[0] >= w[1])
                {
                    return Err(invalid("expected increasing nonnegative key times"));
                }
                let duration = Duration::try_from_secs_f32(
                    *times.last().ok_or_else(|| invalid("empty channel"))?,
                )
                .map_err(invalid)?;
                clip.duration = clip.duration.max(duration);
                let tracks = clip.tracks.entry(slot).or_default();
                let duplicate = match reader
                    .read_outputs()
                    .ok_or_else(|| invalid("missing key values"))?
                {
                    ReadOutputs::Translations(v) | ReadOutputs::Scales(v) => {
                        let values: Vec<_> = v.map(Vec3::from).collect();
                        if values.iter().any(|v| !v.is_finite()) {
                            return Err(invalid("non-finite vector key"));
                        }
                        let track = if target.property() == Property::Scale {
                            &mut tracks.scale
                        } else {
                            &mut tracks.translation
                        };
                        track
                            .replace(Keys {
                                times,
                                values,
                                linear,
                            })
                            .is_some()
                    }
                    ReadOutputs::Rotations(v) => {
                        let mut values: Vec<_> = v.into_f32().map(Quat::from_array).collect();
                        for q in &mut values {
                            if !q.is_finite() || (q.length_squared() - 1.).abs() > 0.002 {
                                return Err(invalid("expected unit quaternion key"));
                            }
                            *q = q.normalize();
                        }
                        tracks
                            .rotation
                            .replace(Keys {
                                times,
                                values,
                                linear,
                            })
                            .is_some()
                    }
                    _ => return Err(invalid("unsupported transform output")),
                };
                if duplicate {
                    return Err(invalid("duplicate animation channel"));
                }
            }
            clips.push(clip);
        }
        Ok(Self { prop, nodes, clips })
    }

    /// Static geometry in the same instance order as [Self::sample].
    pub fn prop(&self) -> &Prop {
        &self.prop
    }

    /// Last key time among channels targeting the selected scene.
    pub fn duration(&self, clip: usize) -> Option<Duration> {
        Some(self.clips.get(clip)?.duration)
    }

    /// Replace `out` with concatenated local matrices per mesh instance.
    /// Unkeyed axes use the bind pose, including after switching clips.
    pub fn sample(&self, clip: usize, elapsed: Duration, out: &mut Vec<Mat4>) -> Option<()> {
        let clip = self.clips.get(clip)?;
        let t = elapsed.min(clip.duration).as_secs_f32();
        out.clear();
        for (i, node) in self.nodes.iter().enumerate() {
            let local = if let Some(tracks) = clip.tracks.get(&i) {
                let (p, r, s) = node.rest.clone().decomposed();
                Mat4::from_scale_rotation_translation(
                    tracks
                        .scale
                        .as_ref()
                        .map_or_else(|| Vec3::from(s), |keys| keys.sample(t, Vec3::lerp)),
                    tracks
                        .rotation
                        .as_ref()
                        .map_or_else(|| Quat::from_array(r), |keys| keys.sample(t, Quat::slerp)),
                    tracks
                        .translation
                        .as_ref()
                        .map_or_else(|| Vec3::from(p), |keys| keys.sample(t, Vec3::lerp)),
                )
            } else {
                Mat4::from_cols_array_2d(&node.rest.clone().matrix())
            };
            out.push(node.parent.map_or(local, |parent| out[parent] * local));
        }
        // Compact only after the last child has consumed its parent's matrix.
        let mut instances = 0;
        for (i, node) in self.nodes.iter().enumerate() {
            if node.mesh {
                out[instances] = out[i];
                instances += 1;
            }
        }
        out.truncate(instances);
        Some(())
    }
}
