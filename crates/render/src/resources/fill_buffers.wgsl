enable wgpu_binding_array;

struct Words { data: array<u32> }
@group(0) @binding(0) var<storage, read_write> outputs: binding_array<Words, 4>;
struct Params { values: vec4<u32>, width: u32 }
@group(1) @binding(0) var<uniform> params: Params;

@compute @workgroup_size(4, 64, 1)
fn fill(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.y < params.width {
        outputs[id.x].data[id.y] = params.values[id.x];
    }
}
