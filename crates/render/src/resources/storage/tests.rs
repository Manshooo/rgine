use super::*;
use crate::resources::{BufferDescriptor, TextureDescriptor};

#[test]
fn selects_only_complete_requested_storage_profiles() {
    let limits = wgpu::Limits {
        max_binding_array_elements_per_shader_stage: 4,
        ..Default::default()
    };
    for kind in StorageArrayKind::ALL {
        let pick = |features, limits: &wgpu::Limits| {
            let mut desc = wgpu::DeviceDescriptor::default();
            let result = select(&[kind], features, limits, &mut desc);
            assert_eq!(
                desc.required_features,
                if result.is_empty() {
                    wgpu::Features::empty()
                } else {
                    kind.features()
                }
            );
            result
        };
        assert_eq!(pick(wgpu::Features::all(), &limits), [kind]);
        for missing in kind.features().iter() {
            assert!(pick(kind.features() - missing, &limits).is_empty());
        }
        assert!(
            pick(
                kind.features(),
                &wgpu::Limits {
                    max_binding_array_elements_per_shader_stage: 3,
                    ..limits.clone()
                }
            )
            .is_empty()
        );
        assert!(
            pick(
                kind.features(),
                &wgpu::Limits {
                    max_compute_invocations_per_workgroup: 255,
                    ..limits.clone()
                }
            )
            .is_empty()
        );
        assert_eq!(
            select(
                &StorageArrayKind::ALL,
                kind.features(),
                &limits,
                &mut Default::default()
            ),
            [kind]
        );
    }
}

#[test]
fn validates_storage_pipeline_catalogue() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop.enable = true;
    let instance = wgpu::Instance::new(descriptor);
    for kind in StorageArrayKind::ALL {
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let table = ResourceTable::request_with_storage(&adapter, true, false, &[kind]).unwrap();
        assert_eq!(table.storage.len(), 1);
        assert!(table.supports_storage_array(kind));
    }
}

#[test]
#[ignore = "requires both non-uniform storage profiles, e.g. Vulkan"]
fn reads_back_independently_indexed_buffers_and_textures() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let mut table =
        ResourceTable::request_with_storage(&adapter, false, false, &StorageArrayKind::ALL)
            .unwrap();
    eprintln!(
        "{:?} storage pipelines: {:?}",
        adapter.get_info().backend,
        table.storage.keys()
    );
    assert_eq!(table.storage.len(), 2);
    let buffers = std::array::from_fn(|_| {
        table
            .create_buffer(BufferDescriptor {
                kind: BufferKind::Vertex,
                size: 260,
            })
            .unwrap()
    });
    let textures = std::array::from_fn(|_| {
        table
            .create_texture(TextureDescriptor::sampled_rgba8([65, 2]))
            .unwrap()
    });
    let words = [17u32, 39, 1234, 0xff00ff00];
    let colors = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [23, 42, 101, 123],
    ];
    assert!(table.fill_storage_buffers([buffers[0]; 4], words).is_err());
    assert!(
        table
            .fill_storage_textures([textures[0]; 4], colors)
            .is_err()
    );
    table.fill_storage_buffers(buffers, words).unwrap();
    table.fill_storage_textures(textures, colors).unwrap();

    let output = table.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 4 * 512,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = table.device.create_command_encoder(&Default::default());
    for (i, (buffer, texture)) in buffers.into_iter().zip(textures).enumerate() {
        let offset = i as u64 * 512;
        encoder.copy_buffer_to_buffer(table.gpu_buffer(buffer).unwrap(), 256, &output, offset, 4);
        let mut source = table.storage_texture(texture).unwrap().0.as_image_copy();
        source.origin = wgpu::Origin3d { x: 64, y: 1, z: 0 };
        encoder.copy_texture_to_buffer(
            source,
            wgpu::TexelCopyBufferInfo {
                buffer: &output,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: offset + 256,
                    ..Default::default()
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
    table.queue.submit([encoder.finish()]);
    let slice = output.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
    table
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap()
        .unwrap();
    for (i, bytes) in slice
        .get_mapped_range()
        .unwrap()
        .as_chunks::<512>()
        .0
        .iter()
        .enumerate()
    {
        assert_eq!(&bytes[..4], words[i].to_le_bytes());
        assert_eq!(&bytes[256..260], colors[i]);
    }
}
