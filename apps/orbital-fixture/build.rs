use std::{env, fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=ship.gltf");
    println!("cargo:rerun-if-env-changed=RGINE_PACKAGE_BUILD");
    println!("cargo:rustc-check-cfg=cfg(packaged)");
    if env::var_os("RGINE_PACKAGE_BUILD").is_some() {
        println!("cargo:rustc-cfg=packaged");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::copy("ship.gltf", out.join("ship.gltf"))?;
    fs::write(
        out.join("package-layout.ron"),
        r#"[("ship.gltf","ship.gltf")]"#,
    )
}
