enable wgpu_binding_array;

@group(0) @binding(0) var outputs: binding_array<texture_storage_2d<rgba8unorm, write>, 4>;
struct Params { values: vec4<u32>, width: u32 }
@group(1) @binding(0) var<uniform> params: Params;

@compute @workgroup_size(4, 64, 1)
fn fill(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.y < params.width {
        textureStore(outputs[id.x], id.yz, unpack4x8unorm(params.values[id.x]));
    }
}
