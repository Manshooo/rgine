use std::{
    borrow::Cow,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use engine_asset::{AssetGuid, pak::Pak};

/// The game chooses the source and parses its bytes.
pub enum ConfigSource<'a> {
    Archive(&'a Pak, AssetGuid),
    Installed(&'a Path),
    User(&'a Path),
    Explicit(&'a Path),
}

pub struct GameFiles {
    install: PathBuf,
    game_id: Option<String>,
}

impl GameFiles {
    pub fn new(install: PathBuf, game_id: Option<String>) -> Self {
        Self { install, game_id }
    }

    /// Lookups and construction never create profile directories.
    pub fn read<'a>(&self, source: ConfigSource<'a>) -> io::Result<Cow<'a, [u8]>> {
        let path = match source {
            ConfigSource::Archive(pak, id) => return pak.get(id).map(Cow::Borrowed),
            ConfigSource::Installed(path) => self.install.join(engine_asset::relative_file(path)?),
            ConfigSource::User(path) => {
                self.user_dirs()?.0.join(engine_asset::relative_file(path)?)
            }
            ConfigSource::Explicit(path) => path.to_owned(),
        };
        read(&path).map(Cow::Owned)
    }

    fn user_dirs(&self) -> io::Result<(PathBuf, PathBuf)> {
        engine_platform::user_directories(self.game_id.as_deref().ok_or_else(|| {
            io::Error::other("set game_id in project.ron to use per-user storage")
        })?)
    }

    pub fn write_config(&self, name: &Path, data: &[u8]) -> io::Result<()> {
        write(
            &self.user_dirs()?.0.join(engine_asset::relative_file(name)?),
            data,
        )
    }

    pub fn read_slot(&self, slot: &Path) -> io::Result<Vec<u8>> {
        read(&self.user_dirs()?.1.join(engine_asset::relative_file(slot)?))
    }

    pub fn write_slot(&self, slot: &Path, data: &[u8]) -> io::Result<()> {
        write(
            &self.user_dirs()?.1.join(engine_asset::relative_file(slot)?),
            data,
        )
    }
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    fs::read(path).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))
}

fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("missing parent directory"))?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
