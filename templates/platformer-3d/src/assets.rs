use engine_app::game_files::{ConfigSource, GameFiles};
use engine_asset::{AssetGuid, pak::Pak};
use std::{borrow::Cow, io, path::Path};

include!(concat!(env!("OUT_DIR"), "/asset_ids.rs"));

pub fn default_archive() -> io::Result<Pak> {
    #[cfg(all(rgine_packaged, target_os = "android"))]
    return Pak::mount(
        Path::new("APK assets/game.pak"),
        engine_app::platform::android_entry::read_apk_asset("game.pak")?,
    );
    #[cfg(all(rgine_packaged, not(target_os = "android")))]
    return Pak::open(&std::env::current_exe()?.with_file_name("game.pak"));
    #[cfg(not(rgine_packaged))]
    Pak::mount(
        Path::new("embedded platformer.pak"),
        &include_bytes!(concat!(env!("OUT_DIR"), "/platformer.pak"))[..],
    )
}

pub struct GameAssets {
    archive: Pak,
    pub files: GameFiles,
}

impl GameAssets {
    pub fn new(archive: Pak) -> io::Result<Self> {
        #[cfg(all(rgine_packaged, not(target_os = "android")))]
        let install = std::env::current_exe()?
            .parent()
            .ok_or_else(|| io::Error::other("missing install directory"))?
            .to_owned();
        #[cfg(any(not(rgine_packaged), target_os = "android"))]
        let install = Path::new(env!("OUT_DIR")).to_owned();
        Ok(Self {
            archive,
            files: GameFiles::new(install, GAME_ID.map(str::to_owned)),
        })
    }

    pub fn get(&self, id: AssetGuid) -> io::Result<Cow<'_, [u8]>> {
        if let Some((_, dest, staged)) = LOOSE.iter().find(|(guid, ..)| *guid == id) {
            #[cfg(all(rgine_packaged, target_os = "android"))]
            {
                let _ = staged;
                return engine_app::platform::android_entry::read_apk_asset(
                    &dest.replace('\\', "/"),
                )
                .map(Cow::Owned);
            }
            #[cfg(not(all(rgine_packaged, target_os = "android")))]
            {
                let path = if cfg!(rgine_packaged) { dest } else { staged };
                return self.files.read(ConfigSource::Installed(Path::new(path)));
            }
        }
        self.files.read(ConfigSource::Archive(&self.archive, id))
    }
}
