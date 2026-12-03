use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Component, Path, PathBuf},
};

use serde::Deserialize;

/// Project-relative rules for the files stored in a runtime archive.
/// All rule paths are relative to the game's asset directory.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PackageRules {
    include: Vec<PathBuf>,
    exclude: Vec<PathBuf>,
    loose: BTreeMap<PathBuf, PathBuf>,
}

impl PackageRules {
    pub fn load(file: &Path) -> io::Result<Self> {
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let mut rules: Self = ron::from_str(&text)
            .map_err(|e| io::Error::other(format!("{}: {e}", file.display())))?;
        for path in rules.include.iter_mut().chain(&mut rules.exclude) {
            if path.as_os_str().is_empty()
                || !path
                    .components()
                    .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
            {
                return Err(io::Error::other(format!(
                    "{}: expected an asset-relative path, got {}",
                    file.display(),
                    path.display()
                )));
            }
            *path = path
                .components()
                .filter(|part| *part != Component::CurDir)
                .collect();
        }
        for (source, destination) in &rules.loose {
            relative_file(source)?;
            relative_file(destination)?;
        }
        Ok(rules)
    }

    pub fn excludes(&self, path: &Path) -> bool {
        self.exclude.iter().any(|prefix| path.starts_with(prefix))
    }

    pub fn loose_files(&self) -> impl Iterator<Item = (&Path, &Path)> {
        self.loose
            .iter()
            .filter(|(p, _)| !self.excludes(p))
            .map(|(a, b)| (a.as_path(), b.as_path()))
    }

    pub fn loose_destination(&self, path: &Path) -> Option<&Path> {
        self.loose
            .get(path)
            .filter(|_| !self.excludes(path))
            .map(PathBuf::as_path)
    }

    /// Expand explicit inclusions, skipping excluded subtrees and metadata.
    pub fn extra_files(&self, root: &Path) -> io::Result<BTreeSet<PathBuf>> {
        let mut files = BTreeSet::new();
        for relative in &self.include {
            if self.excludes(relative) || self.loose.contains_key(relative) {
                continue;
            }
            let mut parent = root.to_owned();
            for part in relative.components() {
                parent.push(part);
                let kind = fs::symlink_metadata(&parent)
                    .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", parent.display())))?;
                if kind.is_symlink() {
                    return Err(io::Error::other(format!(
                        "cannot package symlink {}",
                        parent.display()
                    )));
                }
            }
            self.collect(root, relative, &mut files)?;
        }
        Ok(files)
    }

    fn collect(
        &self,
        root: &Path,
        relative: &Path,
        files: &mut BTreeSet<PathBuf>,
    ) -> io::Result<()> {
        if self.excludes(relative) || self.loose.contains_key(relative) {
            return Ok(());
        }
        let path = root.join(relative);
        let kind = fs::symlink_metadata(&path)?.file_type();
        if kind.is_dir() {
            for entry in fs::read_dir(path)? {
                self.collect(root, &relative.join(entry?.file_name()), files)?;
            }
        } else if kind.is_file()
            && !relative
                .as_os_str()
                .as_encoded_bytes()
                .to_ascii_lowercase()
                .ends_with(b".meta")
        {
            files.insert(relative.to_owned());
        }
        Ok(())
    }
}

/// A portable relative file path suitable for a distribution or player profile.
pub fn relative_file(path: &Path) -> io::Result<&Path> {
    let valid = path.to_str().is_some_and(|s| {
        !s.is_empty()
            && s.split(['/', '\\']).all(|part| {
                let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
                let device = matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                ) || ["COM", "LPT"].iter().any(|p| {
                    stem.strip_prefix(p).is_some_and(|suffix| {
                        matches!(
                            suffix,
                            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                        )
                    })
                });
                !part.is_empty()
                    && !part.ends_with(['.', ' '])
                    && !device
                    && !part
                        .chars()
                        .any(|c| c.is_control() || "<>:\"|?*".contains(c))
            })
    });
    if !valid || !path.components().all(|p| matches!(p, Component::Normal(_))) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid relative file path {}", path.display()),
        ));
    }
    Ok(path)
}
