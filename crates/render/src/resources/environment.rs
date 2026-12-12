use super::{Handle, ResourceError, ResourceTable, Slots, checked_gpu};
use engine_core::glam::Vec3;

/// Linear HDR radiance prefiltered for perceptual roughness from 0 to 1.
/// CPU data is retained so the cube can be rebuilt after device loss.
pub struct SpecularEnvironment {
    side: u32,
    levels: Vec<Vec<u8>>,
}

impl SpecularEnvironment {
    /// Packs a complete square mip chain in +X, -X, +Y, -Y, +Z, -Z order.
    /// Each face is row-major RGB. The base side must be a power of two >= 2.
    pub fn from_faces(side: u32, levels: Vec<[Vec<[f32; 3]>; 6]>) -> Result<Self, ResourceError> {
        if !side.is_power_of_two() || side < 2 || levels.len() != side.ilog2() as usize + 1 {
            return Err(ResourceError::InvalidDescriptor(
                "expected a full HDR cubemap mip chain".into(),
            ));
        }
        let mut packed = Vec::new();
        for (mip, faces) in levels.into_iter().enumerate() {
            let count = u64::from(side >> mip).pow(2);
            if faces.iter().any(|face| face.len() as u64 != count) {
                return Err(ResourceError::InvalidDescriptor(
                    "expected six square environment faces per level".into(),
                ));
            }
            let mut bytes = Vec::new();
            for [r, g, b] in faces.into_iter().flatten() {
                for channel in [r, g, b, 1.0] {
                    if !(0.0..=65504.0).contains(&channel) {
                        return Err(ResourceError::InvalidDescriptor(
                            "invalid half-float radiance".into(),
                        ));
                    }
                    bytes.extend(half::f16::from_f32(channel).to_le_bytes());
                }
            }
            packed.push(bytes);
        }
        Ok(Self {
            side,
            levels: packed,
        })
    }

    /// Prefilters a procedural sky with GGX importance sampling. Run during asset preparation.
    /// The function receives a unit direction in world space and returns linear RGB.
    pub fn from_radiance(side: u32, sky: impl Fn(Vec3) -> Vec3) -> Result<Self, ResourceError> {
        if !side.is_power_of_two() || !(2..=1024).contains(&side) {
            return Err(ResourceError::InvalidDescriptor(
                "procedural environment side must be a power of two from 2 to 1024".into(),
            ));
        }
        let mut levels = Vec::new();
        for mip in 0..=side.ilog2() {
            let size = side >> mip;
            let roughness = mip as f32 / side.ilog2() as f32;
            let faces = std::array::from_fn(|face| {
                let mut pixels = Vec::new();
                for y in 0..size {
                    for x in 0..size {
                        let coord = |i| (2.0 * i as f32 + 1.0) / size as f32 - 1.0;
                        let (u, v) = (coord(x), coord(y));
                        let normal = Vec3::from_array(match face {
                            0 => [1., -v, -u],
                            1 => [-1., -v, u],
                            2 => [u, 1., v],
                            3 => [u, -1., -v],
                            4 => [u, -v, 1.],
                            _ => [-u, -v, -1.],
                        })
                        .normalize();
                        pixels.push(prefilter(&sky, normal, roughness).to_array());
                    }
                }
                pixels
            });
            levels.push(faces);
        }
        Self::from_faces(side, levels)
    }
}

fn prefilter(sky: &impl Fn(Vec3) -> Vec3, n: Vec3, roughness: f32) -> Vec3 {
    if roughness == 0.0 {
        return sky(n);
    }
    let (t, b) = n.any_orthonormal_pair();
    let mut sum = Vec3::ZERO;
    let mut weight = 0.0;
    // Hammersley points over the GGX half-vector distribution with V = N.
    for i in 0..128u32 {
        let (sin, cos) = (std::f32::consts::TAU * i as f32 / 128.0).sin_cos();
        let v = i.reverse_bits() as f32 / 4294967296.0;
        let nh = ((1.0 - v) / (1.0 + (roughness.powi(4) - 1.0) * v)).sqrt();
        let h = (t * cos + b * sin) * (1.0 - nh * nh).max(0.0).sqrt() + n * nh;
        let light = 2.0 * nh * h - n;
        let nl = n.dot(light);
        if nl > 0.0 {
            sum += sky(light) * nl;
            weight += nl;
        }
    }
    sum / weight
}

#[derive(Default)]
pub(super) struct Environments {
    layout: Option<wgpu::BindGroupLayout>,
    groups: Slots<wgpu::BindGroup>,
}

#[derive(Clone, Copy)]
pub(crate) struct EnvironmentHandle(Handle);

impl ResourceTable {
    pub(crate) fn environment_layout(&mut self) -> Result<&wgpu::BindGroupLayout, ResourceError> {
        if self.environments.layout.is_none() {
            let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty,
                count: None,
            };
            self.environments.layout = Some(checked_gpu(&self.device, || {
                self.device
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("specular environment"),
                        entries: &[
                            entry(
                                0,
                                wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Float {
                                        filterable: true,
                                    },
                                    view_dimension: wgpu::TextureViewDimension::Cube,
                                    multisampled: false,
                                },
                            ),
                            entry(
                                1,
                                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            ),
                        ],
                    })
            })?);
        }
        Ok(self.environments.layout.as_ref().unwrap())
    }

    pub(crate) fn create_environment(
        &mut self,
        map: Option<&SpecularEnvironment>,
    ) -> Result<EnvironmentHandle, ResourceError> {
        // The single-level black cube selects the original ambient lighting path.
        let side = map.map_or(1, |m| m.side);
        let mips = map.map_or(1, |m| m.levels.len() as u32);
        if side > self.limits.max_texture_dimension_2d || self.limits.max_texture_array_layers < 6 {
            return Err(ResourceError::InvalidDescriptor(
                "environment exceeds cube texture limits".into(),
            ));
        }
        let layout = self.environment_layout()?.clone();
        let group = checked_gpu(&self.device, || {
            let extent = |width| wgpu::Extent3d {
                width,
                height: width,
                depth_or_array_layers: 6,
            };
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("prefiltered HDR environment"),
                size: extent(side),
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            if let Some(map) = map {
                for (mip, bytes) in map.levels.iter().enumerate() {
                    let width = side >> mip;
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            mip_level: mip as u32,
                            ..texture.as_image_copy()
                        },
                        bytes,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(width * 8),
                            rows_per_image: Some(width),
                        },
                        extent(width),
                    );
                }
            }
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::Cube),
                ..Default::default()
            });
            let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
                min_filter: wgpu::FilterMode::Linear,
                mag_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            });
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("specular environment"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                ],
            })
        })?;
        let key = self.environments.groups.insert(group);
        Ok(EnvironmentHandle(self.handle(key)))
    }

    pub(crate) fn environment_group(
        &self,
        handle: EnvironmentHandle,
    ) -> Result<&wgpu::BindGroup, ResourceError> {
        self.environments
            .groups
            .get(self.check_table(handle.0)?)
            .ok_or(ResourceError::StaleHandle)
    }

    pub(crate) fn release_environment(
        &mut self,
        handle: EnvironmentHandle,
    ) -> Result<(), ResourceError> {
        let key = self.check_table(handle.0)?;
        self.environments
            .groups
            .remove(key)
            .ok_or(ResourceError::StaleHandle)?;
        Ok(())
    }
}
