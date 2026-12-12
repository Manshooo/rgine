//! Compute passes with independently selected arrays of writable resources.
use super::{BufferHandle, BufferKind, ResourceError, ResourceTable, TextureHandle, checked_gpu};
use wgpu::util::DeviceExt;

/// Four writable resources indexed independently by the lanes of a workgroup.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum StorageArrayKind {
    /// Read/write arrays of aligned 32-bit words, backed by vertex or index buffers.
    Buffers,
    /// Write-only 2D RGBA8Unorm textures.
    Textures,
}

impl StorageArrayKind {
    pub(crate) const ALL: [Self; 2] = [Self::Buffers, Self::Textures];

    fn features(self) -> wgpu::Features {
        use wgpu::Features as F;
        F::STORAGE_RESOURCE_BINDING_ARRAY
            | match self {
                Self::Buffers => {
                    F::BUFFER_BINDING_ARRAY
                        | F::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
                }
                Self::Textures => {
                    F::TEXTURE_BINDING_ARRAY | F::STORAGE_TEXTURE_ARRAY_NON_UNIFORM_INDEXING
                }
            }
    }

    fn shader(self) -> &'static str {
        match self {
            Self::Buffers => include_str!("fill_buffers.wgsl"),
            Self::Textures => include_str!("fill_textures.wgsl"),
        }
    }
}

pub(super) fn select(
    requested: &[StorageArrayKind],
    features: wgpu::Features,
    limits: &wgpu::Limits,
    descriptor: &mut wgpu::DeviceDescriptor<'_>,
) -> Vec<StorageArrayKind> {
    // These are compute-only arrays. Their slots do not add to fragment-stage totals.
    let mut needed = descriptor.required_limits.clone();
    needed.max_binding_array_elements_per_shader_stage =
        needed.max_binding_array_elements_per_shader_stage.max(4);
    if !needed.check_limits(limits) {
        return Vec::new();
    }
    let mut selected = Vec::new();
    for kind in StorageArrayKind::ALL {
        if requested.contains(&kind) && features.contains(kind.features()) {
            descriptor.required_features |= kind.features();
            descriptor.required_limits = needed.clone();
            selected.push(kind);
        }
    }
    selected
}

impl ResourceTable {
    pub(super) fn prepare_storage(
        &mut self,
        kinds: &[StorageArrayKind],
    ) -> Result<(), ResourceError> {
        for &kind in kinds {
            let pipeline = checked_gpu(&self.device, || {
                let shader = self
                    .device
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("storage array fill"),
                        source: wgpu::ShaderSource::Wgsl(kind.shader().into()),
                    });
                let ty = match kind {
                    StorageArrayKind::Buffers => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(4),
                    },
                    StorageArrayKind::Textures => wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                };
                // Auto layout loses the binding array count on wgpu 30.
                let group = |ty, count| {
                    self.device
                        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                            label: Some("storage fill"),
                            entries: &[wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty,
                                count,
                            }],
                        })
                };
                let array = group(ty, std::num::NonZeroU32::new(4));
                let params = group(
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(32),
                    },
                    None,
                );
                let layout = self
                    .device
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("storage fill"),
                        bind_group_layouts: &[Some(&array), Some(&params)],
                        immediate_size: 0,
                    });
                self.device
                    .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                        label: Some("storage array fill"),
                        layout: Some(&layout),
                        module: &shader,
                        entry_point: Some("fill"),
                        compilation_options: Default::default(),
                        cache: None,
                    })
            })?;
            self.storage.insert(kind, pipeline);
        }
        Ok(())
    }

    /// Whether the requested compute array layout was enabled on this device.
    pub fn supports_storage_array(&self, kind: StorageArrayKind) -> bool {
        self.storage.contains_key(&kind)
    }

    /// Fills four distinct equally sized vertex or index buffers with one word per buffer.
    pub fn fill_storage_buffers(
        &self,
        handles: [BufferHandle; 4],
        words: [u32; 4],
    ) -> Result<(), ResourceError> {
        let size = self.buffer_descriptor(handles[0])?.size;
        if size % 4 != 0 || size > self.limits.max_storage_buffer_binding_size {
            return Err(ResourceError::InvalidRange(
                "invalid storage buffer size".into(),
            ));
        }
        let mut bindings = Vec::new();
        for (i, &handle) in handles.iter().enumerate() {
            let buffer = self.buffer(handle)?;
            if handles[..i].contains(&handle)
                || buffer.descriptor.kind == BufferKind::Uniform
                || buffer.descriptor.size != size
            {
                return Err(ResourceError::InvalidDescriptor(
                    "expected distinct equal-sized vertex or index buffers".into(),
                ));
            }
            bindings.push(buffer.raw.as_entire_buffer_binding());
        }
        self.dispatch_fill(
            StorageArrayKind::Buffers,
            wgpu::BindingResource::BufferArray(&bindings),
            [
                u32::try_from(size / 4)
                    .map_err(|_| ResourceError::InvalidRange("too many words".into()))?,
                1,
            ],
            words,
        )
    }

    /// Fills four distinct equally sized 2D RGBA8Unorm textures with individual colors.
    pub fn fill_storage_textures(
        &self,
        handles: [TextureHandle; 4],
        colors: [[u8; 4]; 4],
    ) -> Result<(), ResourceError> {
        let size = self.texture_descriptor(handles[0])?.size;
        let mut views = Vec::new();
        for (i, &handle) in handles.iter().enumerate() {
            if handles[..i].contains(&handle) || self.texture_descriptor(handle)?.size != size {
                return Err(ResourceError::InvalidDescriptor(
                    "expected distinct equal-sized textures".into(),
                ));
            }
            views.push(self.storage_texture(handle)?.1);
        }
        self.dispatch_fill(
            StorageArrayKind::Textures,
            wgpu::BindingResource::TextureViewArray(&views),
            size,
            colors.map(u32::from_le_bytes),
        )
    }

    fn dispatch_fill(
        &self,
        kind: StorageArrayKind,
        targets: wgpu::BindingResource<'_>,
        [width, height]: [u32; 2],
        values: [u32; 4],
    ) -> Result<(), ResourceError> {
        let pipeline = self.storage.get(&kind).ok_or_else(|| {
            ResourceError::InvalidDescriptor(format!("storage array {kind:?} unavailable"))
        })?;
        let groups = width.div_ceil(64);
        if groups.max(height) > self.limits.max_compute_workgroups_per_dimension {
            return Err(ResourceError::InvalidRange(
                "storage fill exceeds dispatch limit".into(),
            ));
        }
        let mut bytes = [0; 32];
        for (slot, word) in bytes
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(values.into_iter().chain([width]))
        {
            slot.copy_from_slice(&word.to_le_bytes());
        }
        let params = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("storage fill parameters"),
                contents: &bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let group = |index, resource| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("storage fill"),
                layout: &pipeline.get_bind_group_layout(index),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource,
                }],
            })
        };
        let array = group(0, targets);
        let input = group(1, params.as_entire_binding());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &array, &[]);
            pass.set_bind_group(1, &input, &[]);
            pass.dispatch_workgroups(1, groups, height);
        }
        self.queue.submit([encoder.finish()]);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
