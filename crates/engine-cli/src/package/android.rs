use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use super::Result;

pub(super) struct Tools {
    abi: &'static str,
    manifest: PathBuf,
    clang: PathBuf,
    android_jar: PathBuf,
    aapt2: PathBuf,
    zipalign: PathBuf,
    apksigner: PathBuf,
}

impl Tools {
    pub(super) fn find(project: &Path, abi: &'static str) -> Result<Self> {
        let host = match (env::consts::OS, env::consts::ARCH) {
            ("windows", "x86_64") => "windows-x86_64",
            ("linux", "x86_64") => "linux-x86_64",
            ("macos", _) => "darwin-x86_64",
            _ => return Err("Android packaging needs an Android NDK supported host".into()),
        };
        let sdk = env::var_os("ANDROID_HOME")
            .or_else(|| env::var_os("ANDROID_SDK_ROOT"))
            .ok_or("install the Android SDK and set ANDROID_HOME to its directory")?;
        let sdk = std::path::absolute(sdk)?;
        let ndk = env::var_os("ANDROID_NDK_HOME")
            .map(std::path::absolute)
            .transpose()?
            .unwrap_or_else(|| sdk.join("ndk/27.1.12297006"));
        let build_tools = sdk.join("build-tools/35.0.0");
        let exe = env::consts::EXE_SUFFIX;
        let signer = if cfg!(windows) {
            "apksigner.bat"
        } else {
            "apksigner"
        };
        let require = |path: PathBuf, hint: &str| -> Result<PathBuf> {
            if !path.is_file() {
                return Err(format!("missing {}; {hint}", path.display()).into());
            }
            Ok(path)
        };
        Ok(Self {
            abi,
            clang: require(
                ndk.join("toolchains/llvm/prebuilt")
                    .join(host)
                    .join("bin")
                    .join(format!("clang{exe}")),
                "install Android NDK 27.1.12297006 or set ANDROID_NDK_HOME",
            )?,
            android_jar: require(
                sdk.join("platforms/android-35/android.jar"),
                "install Android SDK Platform 35",
            )?,
            aapt2: require(
                build_tools.join(format!("aapt2{exe}")),
                "install Android SDK Build-Tools 35.0.0",
            )?,
            zipalign: require(
                build_tools.join(format!("zipalign{exe}")),
                "install Android SDK Build-Tools 35.0.0",
            )?,
            apksigner: require(
                build_tools.join(signer),
                "install Android SDK Build-Tools 35.0.0",
            )?,
            manifest: require(
                project.join("android/AndroidManifest.xml"),
                "add android/AndroidManifest.xml from the current platformer template",
            )?,
        })
    }

    pub(super) fn configure_build(&self, cargo: &mut Command, target: &str) {
        let prefix = format!("CARGO_TARGET_{}", target.to_uppercase().replace('-', "_"));
        cargo
            .args(["rustc", "--lib", "--crate-type", "cdylib"])
            .env(format!("{prefix}_LINKER"), &self.clang)
            .env(
                format!("{prefix}_RUSTFLAGS"),
                format!("-Clink-arg=--target={target}26"),
            );
    }

    pub(super) fn assemble(
        &self,
        project: &Path,
        bundle: &Path,
        library: &Path,
        distribution: &Path,
    ) -> Result<()> {
        if !bundle.join("assets/game.pak").is_file() {
            return Err(
                "the Android package layout must supply game.pak at the package root".into(),
            );
        }
        let lib = bundle.join("lib").join(self.abi);
        fs::create_dir_all(&lib)?;
        fs::copy(
            library,
            lib.join(library.file_name().ok_or("invalid library filename")?),
        )?;

        let unsigned = bundle.join("unsigned.apk");
        run(
            Command::new(&self.aapt2)
                .args(["link", "-I"])
                .arg(&self.android_jar)
                .arg("--manifest")
                .arg(&self.manifest)
                .arg("-o")
                .arg(&unsigned),
            "linking the APK manifest",
        )?;
        run(
            java_tool("jar")
                .current_dir(bundle)
                .args(["--update", "--no-manifest", "--file"])
                .arg(&unsigned)
                .args(["assets", "lib"]),
            "adding APK contents",
        )?;
        let aligned = bundle.join("aligned.apk");
        run(
            Command::new(&self.zipalign)
                .args(["-f", "4"])
                .arg(&unsigned)
                .arg(&aligned),
            "aligning the APK",
        )?;
        let key = debug_key(&project.join(".rgine/android"))?;
        let apk = distribution.join("game.apk");
        run(
            Command::new(&self.apksigner)
                .args(["sign", "--ks"])
                .arg(&key)
                .args([
                    "--ks-key-alias",
                    "androiddebugkey",
                    "--ks-pass",
                    "pass:android",
                    "--key-pass",
                    "pass:android",
                    "--out",
                ])
                .arg(&apk)
                .arg(&aligned),
            "signing the APK",
        )?;
        run(
            Command::new(&self.apksigner).arg("verify").arg(&apk),
            "verifying the APK signature",
        )
    }
}

fn debug_key(dir: &Path) -> Result<PathBuf> {
    let key = dir.join("debug.keystore");
    if !key.is_file() {
        fs::create_dir_all(dir)?;
        let staging = tempfile::tempdir_in(dir)?;
        let staged = staging.path().join("debug.keystore");
        run(
            java_tool("keytool")
                .args(["-genkeypair", "-keystore"])
                .arg(&staged)
                .args([
                    "-storetype",
                    "JKS",
                    "-alias",
                    "androiddebugkey",
                    "-storepass",
                    "android",
                    "-keypass",
                    "android",
                    "-dname",
                    "CN=Android Debug",
                    "-keyalg",
                    "RSA",
                    "-keysize",
                    "2048",
                    "-validity",
                    "10000",
                ]),
            "creating the Android debug key",
        )?;
        let mut key_file = tempfile::NamedTempFile::new_in(dir)?;
        io::copy(&mut fs::File::open(staged)?, key_file.as_file_mut())?;
        match key_file.persist_noclobber(&key) {
            Ok(_) => {}
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists && key.is_file() => {}
            Err(error) => return Err(format!("publishing {}: {error}", key.display()).into()),
        }
    }
    Ok(key)
}

fn java_tool(tool: &str) -> Command {
    let name = format!("{tool}{}", env::consts::EXE_SUFFIX);
    let path = env::var_os("JAVA_HOME")
        .map(PathBuf::from)
        .map_or_else(|| PathBuf::from(&name), |home| home.join("bin").join(&name));
    Command::new(path)
}

fn run(command: &mut Command, step: &str) -> Result<()> {
    let output = command
        .output()
        .map_err(|error| format!("{step}: starting {:?}: {error}", command.get_program()))?;
    if !output.status.success() {
        return Err(format!(
            "{step} failed ({}):\n{}{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}
