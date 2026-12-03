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
    println!("cargo:rustc-check-cfg=cfg(rgine_packaged)");
    println!("cargo:rerun-if-env-changed=RGINE_PACKAGE_BUILD");
    if env::var_os("RGINE_PACKAGE_BUILD").is_some() {
        println!("cargo:rustc-cfg=rgine_packaged");
    }
    println!("cargo:rerun-if-changed=project.ron");
    #[derive(serde::Deserialize)]
    struct Identity {
        #[serde(default)]
        game_id: String,
    }
    let game_id = match fs::read_to_string("project.ron") {
        Ok(text) => ron::from_str::<Identity>(&text)?.game_id,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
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
    let mut ids = format!(
        "pub const GAME_ID: Option<&str> = {:?};\n",
        (!game_id.is_empty()).then_some(game_id.as_str())
    );
    let mut compiled_loose = BTreeMap::new();
    let mut loose_ids = Vec::new();
    for (name, path) in [
        ("LEVEL", LEVEL),
        ("TUNING", "assets/tuning.ron"),
        ("HUD", "assets/hud.xml"),
        ("PAUSE", "assets/pause.xml"),
        ("TOUCH", "assets/touch.xml"),
        ("STYLE", "assets/ui.css"),
        ("FONT", "assets/fonts/ABeeZee-Regular.ttf"),
        ("COIN_SOUND", "assets/coin.wav"),
    ] {
        let relative = Path::new(path).strip_prefix(root)?;
        extras.remove(relative);
        let id = guid(path)?;
        ids.push_str(&format!(
            "pub const {name}: engine_asset::AssetGuid = engine_asset::AssetGuid::from_u128({});\n",
            id.as_u128()
        ));
        if rules.excludes(relative) {
            if matches!(name, "TUNING" | "COIN_SOUND")
                || (name == "TOUCH" && env::var("CARGO_CFG_TARGET_OS")? != "android")
            {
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
        if let Some(destination) = rules.loose_destination(relative) {
            // A loose level still ships the compiled scene consumed by the runtime.
            let payload = format!("loose-{}", id);
            fs::write(output.join(&payload), bytes)?;
            compiled_loose.insert(relative.to_owned(), payload.clone());
            loose_ids.push((name, destination.to_owned(), payload));
            continue;
        }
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
    // Cargo output directories survive rebuilds. Only this build's manifest is published.
    let mut layout = vec![(Path::new("game.pak"), String::from("platformer.pak"))];
    for (source, destination) in rules.loose_files() {
        let payload = if let Some(file) = compiled_loose.get(source) {
            file.clone()
        } else {
            let full = root.join(source);
            if !full.canonicalize()?.starts_with(root.canonicalize()?) || !full.is_file() {
                return Err(format!("invalid loose asset {}", full.display()).into());
            }
            let file = format!("loose-extra-{}", layout.len());
            fs::copy(full, output.join(&file))?;
            file
        };
        layout.push((destination, payload));
    }
    let notice = Path::new("licenses/triple_buffer.txt");
    if let Some((_, payload)) = layout.iter().find(|(path, _)| *path == notice) {
        fs::copy(output.join(payload), output.join("triple_buffer.txt"))?;
    } else {
        write_audio_notice(&output)?;
        layout.push((notice, String::from("triple_buffer.txt")));
    }
    ids.push_str("pub const LOOSE: &[(engine_asset::AssetGuid, &str, &str)] = &[");
    for (name, dest, payload) in loose_ids {
        ids.push_str(&format!(
            "({name}, {:?}, {payload:?}),",
            dest.to_str().ok_or("non-UTF8 destination")?
        ));
    }
    ids.push_str("];");
    fs::write(output.join("package-layout.ron"), ron::to_string(&layout)?)?;
    fs::write(output.join("asset_ids.rs"), ids)?;
    engine_asset::pak::write_pak(&output.join("platformer.pak"), &entries)?;
    Ok(())
}

fn write_audio_notice(output: &Path) -> Result<(), Box<dyn Error>> {
    use std::fmt::Write;

    let project =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory"));
    let lockfile = project
        .ancestors()
        .map(|dir| dir.join("Cargo.lock"))
        .find(|path| path.is_file())
        .ok_or("could not find Cargo.lock for the audio license notice")?;
    println!("cargo:rerun-if-changed={}", lockfile.display());
    let lock: toml_edit::DocumentMut = fs::read_to_string(&lockfile)?.parse()?;
    let packages = lock
        .get("package")
        .and_then(toml_edit::Item::as_array_of_tables)
        .ok_or("missing package list in Cargo.lock")?;
    let mut sources = String::new();
    for package in packages
        .iter()
        .filter(|p| p["name"].as_str() == Some("triple_buffer"))
    {
        let version = package["version"]
            .as_str()
            .ok_or("missing triple_buffer version")?;
        if package.get("source").and_then(toml_edit::Item::as_str)
            != Some("registry+https://github.com/rust-lang/crates.io-index")
        {
            return Err("for a patched triple_buffer, map the corresponding source notice to licenses/triple_buffer.txt in package.ron".into());
        }
        writeln!(
            sources,
            "triple_buffer {version}: https://static.crates.io/crates/triple_buffer/triple_buffer-{version}.crate"
        )?;
    }
    if sources.is_empty() {
        return Err("Cargo.lock is missing Kira's triple_buffer dependency".into());
    }
    fs::write(
        output.join("triple_buffer.txt"),
        format!(
            "This game includes triple_buffer under the Mozilla Public License 2.0.\n\nCorresponding source code and license notices:\n{sources}\nLicense text: https://www.mozilla.org/MPL/2.0/\n"
        ),
    )?;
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
