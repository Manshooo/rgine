use std::{env, error::Error, fs, io, path::PathBuf};

use engine_asset::AssetGuid;
use engine_core::{Reflect, TypeRegistry};
use engine_scene::{SceneTypeName, Truth, TruthObject, register_prefabs};
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::path::Path;

#[path = "src/level_data.rs"]
mod level_data;
use level_data::{Kind, Piece};

const LEVEL: &str = "assets/level.scene.ron";
const PLATFORM: &str = "assets/platform.prefab.ron";
const COIN: &str = "assets/coin.prefab.ron";
fn guid(path: &str) -> io::Result<AssetGuid> {
    println!("cargo:rerun-if-changed={path}.meta");
    engine_asset::source_guid(path.as_ref())
}

#[derive(Reflect)]
#[allow(dead_code)]
struct AuthoredPiece {
    kind: Kind,
    position: [f32; 3],
    size: [f32; 3],
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut registry = TypeRegistry::default();
    registry
        .register_reflect::<AuthoredPiece>()
        .insert_metadata(SceneTypeName("platformer.piece"));
    register_prefabs(&mut registry);
    let load = |path: &str| -> Result<Truth<'_>, Box<dyn Error>> {
        println!("cargo:rerun-if-changed={path}");
        let input = fs::read_to_string(path)?;
        Ok(Truth::from_ron(&registry, &input).map_err(|error| format!("{path}: {error}"))?)
    };
    let platform = load(PLATFORM)?;
    let coin = load(COIN)?;
    let platform_guid = guid(PLATFORM)?;
    let coin_guid = guid(COIN)?;
    let level = load(LEVEL)?.resolve_prefabs(|id| {
        if id == platform_guid {
            Some(&platform)
        } else if id == coin_guid {
            Some(&coin)
        } else {
            None
        }
    })?;
    let compiled = level.compile(|_, object, _| lower(object))?.into_compiled();
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    println!("cargo:rerun-if-changed=package.ron");
    println!("cargo:rerun-if-changed=assets");
    let root = Path::new("assets");
    let rules = engine_asset::PackageRules::load(Path::new("package.ron"))?;
    let mut extras = rules.extra_files(root)?;
    let mut entries = BTreeMap::new();
    let mut ids = String::new();
    for (name, path) in [
        ("LEVEL", LEVEL),
        ("TUNING", "assets/tuning.ron"),
        ("HUD", "assets/hud.xml"),
        ("PAUSE", "assets/pause.xml"),
        ("TOUCH", "assets/touch.xml"),
        ("STYLE", "assets/ui.css"),
        ("FONT", "assets/fonts/ABeeZee-Regular.ttf"),
    ] {
        let relative = Path::new(path).strip_prefix(root)?;
        extras.remove(relative);
        let id = guid(path)?;
        ids.push_str(&format!(
            "pub const {name}: engine_asset::AssetGuid = engine_asset::AssetGuid::from_u128({});\n",
            id.as_u128()
        ));
        if rules.excludes(relative) {
            if name == "TOUCH" && env::var("CARGO_CFG_TARGET_OS")? != "android" {
                continue;
            }
            return Err(format!(
                "package.ron excludes {path}, required by the platformer on this target"
            )
            .into());
        }
        let bytes = if path == LEVEL {
            ron::to_string(&compiled)?.into_bytes()
        } else {
            fs::read(path)?
        };
        if entries.insert(id, bytes).is_some() {
            return Err(format!("{path}: duplicate GUID {}", id).into());
        }
    }
    for relative in extras {
        let path = root.join(relative);
        let id = engine_asset::import_source_guid(&path)?;
        if entries.insert(id, fs::read(&path)?).is_some() {
            return Err(format!("{}: duplicate GUID {id}", path.display()).into());
        }
    }
    fs::write(output.join("asset_ids.rs"), ids)?;
    engine_asset::pak::write_pak(&output.join("platformer.pak"), &entries)?;
    Ok(())
}

fn field<T: DeserializeOwned + 'static>(object: &TruthObject, name: &str) -> io::Result<T> {
    object
        .property(name)
        .ok_or_else(|| io::Error::other(format!("missing property {name}")))?
        .read()
        .map_err(|error| io::Error::other(format!("{name}: {error}")))
}

fn lower(object: &TruthObject) -> io::Result<Piece> {
    let piece = Piece {
        kind: field(object, "kind")?,
        position: field(object, "position")?,
        size: field(object, "size")?,
    };
    if piece.position.into_iter().all(f32::is_finite)
        && piece
            .size
            .into_iter()
            .all(|extent| extent.is_finite() && extent > 0.0)
    {
        Ok(piece)
    } else {
        Err(io::Error::other(
            "expected a finite position and positive, finite dimensions",
        ))
    }
}
