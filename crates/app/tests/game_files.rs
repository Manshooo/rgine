use engine_app::game_files::{ConfigSource, GameFiles};
use engine_asset::{
    AssetGuid,
    pak::{Pak, write_pak},
};
use std::{collections::BTreeMap, env, fs, io::ErrorKind, path::Path, process::Command};

#[test]
fn optional_configs_and_slots() {
    // Give the child a private home without changing the environment of test threads.
    if env::var_os("RGINE_STORAGE_TEST_CHILD").is_none() {
        let temp = tempfile::tempdir().unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .args(["--exact", "optional_configs_and_slots"])
            .current_dir(temp.path())
            .env("RGINE_STORAGE_TEST_CHILD", "1")
            .env("LOCALAPPDATA", temp.path())
            .env("HOME", temp.path())
            .env("XDG_CONFIG_HOME", temp.path().join("cfg"))
            .env("XDG_DATA_HOME", temp.path().join("data"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let install = env::current_dir().unwrap();
    let id = "storage-test";
    let (config, saves) = engine_app::platform::user_directories(id).unwrap();
    let files = GameFiles::new(install.clone(), Some(id.into()));
    assert_eq!(
        files.read_slot("slot-1".as_ref()).unwrap_err().kind(),
        ErrorKind::NotFound
    );
    assert_eq!(
        files
            .read(ConfigSource::User("binding.ron".as_ref()))
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );
    fs::write(install.join("rules.txt"), "rules").unwrap();
    let no_profile = GameFiles::new(install.clone(), None);
    for source in [
        ConfigSource::Installed(Path::new("rules.txt")),
        ConfigSource::Explicit(Path::new("rules.txt")),
    ] {
        assert_eq!(no_profile.read(source).unwrap().as_ref(), b"rules");
    }
    let guid = AssetGuid::new_v4();
    let archive = install.join("game.pak");
    write_pak(&archive, &BTreeMap::from([(guid, b"default".to_vec())])).unwrap();
    let pak = Pak::open(&archive).unwrap();
    assert_eq!(
        files
            .read(ConfigSource::Archive(&pak, guid))
            .unwrap()
            .as_ref(),
        b"default"
    );
    assert!(!config.exists() && !saves.exists());
    assert!(files.write_slot("../escape".as_ref(), b"x").is_err());
    assert!(no_profile.write_config("prefs".as_ref(), b"x").is_err());
    files
        .write_config("input/bindings".as_ref(), b"keys")
        .unwrap();
    files.write_config("volume".as_ref(), b"42").unwrap();
    assert!(!saves.exists());
    files.write_slot("slot-1".as_ref(), b"old").unwrap();
    files.write_slot("slot-1".as_ref(), b"new").unwrap();
    let moved = GameFiles::new(install.join("other-install"), Some(id.into()));
    assert_eq!(moved.read_slot("slot-1".as_ref()).unwrap(), b"new");
    assert_eq!(
        moved
            .read(ConfigSource::User("input/bindings".as_ref()))
            .unwrap()
            .as_ref(),
        b"keys"
    );
}
