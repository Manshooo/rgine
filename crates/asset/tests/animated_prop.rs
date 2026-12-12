use std::{fs, time::Duration};

use engine_asset::gltf_prop::AnimatedProp;
use glam::Vec3;
use serde_json::json;

#[test]
fn step_scale_on_meshless_parent_and_bad_channels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("marker.gltf");
    let mut model: serde_json::Value =
        serde_json::from_slice(include_bytes!("fixtures/marker.gltf")).unwrap();
    let mut bytes = include_bytes!("fixtures/marker.bin").to_vec();
    bytes.resize(80, 0);
    for v in [0.0f32, 1., 1., 1., 1., 2., 2., 2.] {
        bytes.extend(v.to_le_bytes());
    }
    model["buffers"][0]["byteLength"] = bytes.len().into();
    model["bufferViews"].as_array_mut().unwrap().extend([
        json!({"buffer":0,"byteOffset":80,"byteLength":8}),
        json!({"buffer":0,"byteOffset":88,"byteLength":24}),
    ]);
    model["accessors"].as_array_mut().unwrap().extend([
        json!({"bufferView":2,"componentType":5126,"count":2,"type":"SCALAR","min":[0],"max":[1]}),
        json!({"bufferView":3,"componentType":5126,"count":2,"type":"VEC3"}),
    ]);
    model["animations"] = json!([{
        "samplers":[{"input":2,"output":3,"interpolation":"STEP"}],
        "channels":[{"sampler":0,"target":{"node":0,"path":"scale"}}]
    }]);
    let open = |model: &serde_json::Value, bytes: &[u8]| {
        fs::write(&path, serde_json::to_vec(model).unwrap()).unwrap();
        fs::write(dir.path().join("marker.bin"), bytes).unwrap();
        AnimatedProp::open(&path)
    };
    let asset = open(&model, &bytes).unwrap();
    let mut out = Vec::new();
    for (ms, x) in [(999, 0.), (1000, -2.), (1001, -2.)] {
        asset
            .sample(0, Duration::from_millis(ms), &mut out)
            .unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].transform_point3(Vec3::ZERO), Vec3::new(x, 0., -3.));
    }
    let mut bad = model.clone();
    bad["accessors"][3]["count"] = 1.into();
    assert!(open(&bad, &bytes).is_err());
    bad = model.clone();
    bad["animations"][0]["samplers"][0]["interpolation"] = "CUBICSPLINE".into();
    assert!(open(&bad, &bytes).is_err());
    bytes[84..88].copy_from_slice(&0f32.to_le_bytes());
    assert!(open(&model, &bytes).is_err());
}
