use super::{ResourceError, ResourceTable, StorageArrayKind};

pub(crate) const BINDLESS_TEXTURES: u32 = 128;
pub(crate) const BINDLESS_SAMPLERS: u32 = 16;

/// The sampled-resource binding model fixed when a render device is created.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum BindingMode {
    /// Bind an individual texture view and sampler per material.
    Classic,
    /// Index shared texture and sampler arrays, per instance when supported.
    Bindless,
}

const NON_UNIFORM: wgpu::Features =
    wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING;
pub(crate) const INSTANCE_STRIDE: u64 = 512;
pub(crate) const MAX_INSTANCES: usize = 32;
pub(crate) const INSTANCE_BYTES: u64 = INSTANCE_STRIDE * MAX_INSTANCES as u64;

fn device_descriptor(
    features: wgpu::Features,
    limits: &wgpu::Limits,
    force_classic: bool,
) -> (BindingMode, wgpu::DeviceDescriptor<'static>) {
    let mut descriptor = wgpu::DeviceDescriptor::default();
    // Mobile Vulkan implementations may expose only the 16 KiB portable minimum.
    descriptor.required_limits.max_uniform_buffer_binding_size =
        limits.max_uniform_buffer_binding_size.clamp(
            INSTANCE_BYTES,
            descriptor.required_limits.max_uniform_buffer_binding_size,
        );
    // wgpu counts both arrays toward the general array limit. Keep the same
    // ordinary limits as the classic device, including its pipeline limits.
    let required_limits = wgpu::Limits {
        max_binding_array_elements_per_shader_stage: BINDLESS_TEXTURES + BINDLESS_SAMPLERS,
        max_binding_array_sampler_elements_per_shader_stage: BINDLESS_SAMPLERS,
        ..descriptor.required_limits.clone()
    };
    let required_features = wgpu::Features::TEXTURE_BINDING_ARRAY;
    if force_classic
        || !features.contains(required_features)
        || !required_limits.check_limits(limits)
    {
        return (BindingMode::Classic, descriptor);
    }
    // A single uniform window covers a whole instanced draw. The default
    // limits already cover its size and alignment on the bindless profile.
    descriptor.required_features = required_features | (features & NON_UNIFORM);
    descriptor.required_limits = required_limits;
    (BindingMode::Bindless, descriptor)
}

impl ResourceTable {
    pub(crate) fn non_uniform_materials(&self) -> bool {
        self.binding_mode() == BindingMode::Bindless && self.device.features().contains(NON_UNIFORM)
    }

    #[cfg(test)]
    pub(crate) fn request(
        adapter: &wgpu::Adapter,
        force_classic: bool,
        gpu_timing: bool,
    ) -> Result<Self, ResourceError> {
        Self::request_with_storage(adapter, force_classic, gpu_timing, &[])
    }

    pub(crate) fn request_with_storage(
        adapter: &wgpu::Adapter,
        force_classic: bool,
        gpu_timing: bool,
        kinds: &[StorageArrayKind],
    ) -> Result<Self, ResourceError> {
        Self::request_with_features(
            adapter,
            adapter.features(),
            force_classic,
            gpu_timing,
            kinds,
        )
    }

    #[cfg(test)]
    pub(crate) fn request_draw_uniform(adapter: &wgpu::Adapter) -> Result<Self, ResourceError> {
        Self::request_with_features(adapter, adapter.features() - NON_UNIFORM, false, false, &[])
    }

    fn request_with_features(
        adapter: &wgpu::Adapter,
        features: wgpu::Features,
        force_classic: bool,
        gpu_timing: bool,
        kinds: &[StorageArrayKind],
    ) -> Result<Self, ResourceError> {
        let (mode, mut descriptor) = device_descriptor(features, &adapter.limits(), force_classic);
        let storage = super::storage::select(kinds, features, &adapter.limits(), &mut descriptor);
        if gpu_timing {
            descriptor.required_features |= features & wgpu::Features::TIMESTAMP_QUERY;
        }
        let (device, queue) =
            pollster::block_on(adapter.request_device(&descriptor)).map_err(|error| {
                ResourceError::Backend(format!(
                    "could not open a {mode:?} graphics device: {error}"
                ))
            })?;
        let mut table = Self::new(device, queue);
        if mode == BindingMode::Bindless {
            table.enable_bindless()?;
        }
        table.prepare_storage(&storage)?;
        Ok(table)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_uniform_limit_still_fits_a_full_instanced_draw() {
        let limits = wgpu::Limits {
            max_uniform_buffer_binding_size: 16384,
            max_binding_array_elements_per_shader_stage: 144,
            max_binding_array_sampler_elements_per_shader_stage: 16,
            ..Default::default()
        };
        for force in [true, false] {
            let (mode, descriptor) = device_descriptor(
                wgpu::Features::TEXTURE_BINDING_ARRAY | NON_UNIFORM,
                &limits,
                force,
            );
            assert_eq!(mode == BindingMode::Classic, force);
            assert_eq!(
                descriptor.required_limits.max_uniform_buffer_binding_size,
                INSTANCE_BYTES
            );
        }
    }

    #[test]
    fn requests_the_exact_draw_uniform_array_profile() {
        let limits = wgpu::Limits {
            max_binding_array_elements_per_shader_stage: 144,
            max_binding_array_sampler_elements_per_shader_stage: 16,
            ..Default::default()
        };
        let feature = wgpu::Features::TEXTURE_BINDING_ARRAY;
        let (mode, descriptor) = device_descriptor(feature, &limits, false);
        assert_eq!(mode, BindingMode::Bindless);
        assert_eq!(descriptor.required_features, feature);
        assert_eq!(descriptor.required_limits, limits);
    }

    #[test]
    fn non_uniform_indexing_requires_both_features_and_the_full_layout() {
        let limits = wgpu::Limits {
            max_binding_array_elements_per_shader_stage: 144,
            max_binding_array_sampler_elements_per_shader_stage: 16,
            ..Default::default()
        };
        let features = wgpu::Features::TEXTURE_BINDING_ARRAY | NON_UNIFORM;
        let (mode, descriptor) = device_descriptor(features, &limits, false);
        assert_eq!(mode, BindingMode::Bindless);
        assert_eq!(descriptor.required_features, features);
        assert!(descriptor.required_limits.max_uniform_buffer_binding_size >= INSTANCE_BYTES);
        assert!(
            INSTANCE_STRIDE.is_multiple_of(u64::from(
                descriptor
                    .required_limits
                    .min_uniform_buffer_offset_alignment
            ))
        );
        assert_eq!(
            device_descriptor(NON_UNIFORM, &limits, false).0,
            BindingMode::Classic
        );
    }

    #[test]
    fn selects_classic_when_forced_or_any_requirement_is_missing() {
        let exact = wgpu::Limits {
            max_binding_array_elements_per_shader_stage: 144,
            max_binding_array_sampler_elements_per_shader_stage: 16,
            ..Default::default()
        };
        let feature = wgpu::Features::TEXTURE_BINDING_ARRAY | NON_UNIFORM;
        for (features, limits, force_classic) in [
            (feature, exact.clone(), true),
            (wgpu::Features::empty(), exact.clone(), false),
            (
                feature,
                wgpu::Limits {
                    max_binding_array_elements_per_shader_stage: 143,
                    ..exact.clone()
                },
                false,
            ),
            (
                feature,
                wgpu::Limits {
                    max_binding_array_sampler_elements_per_shader_stage: 15,
                    ..exact.clone()
                },
                false,
            ),
            (
                feature,
                wgpu::Limits {
                    max_bind_groups: 1,
                    ..exact.clone()
                },
                false,
            ),
            (
                feature,
                wgpu::Limits {
                    max_bindings_per_bind_group: 1,
                    ..exact.clone()
                },
                false,
            ),
            (
                feature,
                wgpu::Limits {
                    max_uniform_buffers_per_shader_stage: 0,
                    ..exact
                },
                false,
            ),
        ] {
            let (mode, descriptor) = device_descriptor(features, &limits, force_classic);
            assert_eq!(mode, BindingMode::Classic);
            assert_eq!(descriptor.required_features, wgpu::Features::empty());
            assert_eq!(descriptor.required_limits, wgpu::Limits::default());
        }
    }
}
