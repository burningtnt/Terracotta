use crate::{ROOT, TARGET, fatal, progress};
use indicatif::MultiProgress;
use std::env::{VarError, temp_dir, var};
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::{fs, process};

pub struct EasyTierFiles {
    url: &'static str,
    files: &'static [&'static str],
}

impl EasyTierFiles {
    pub fn current_target() -> EasyTierFiles {
        let dash1 = TARGET.find('-').unwrap_or_else(|| fatal!("Cannot parse target: {}", TARGET));
        let dash2 = TARGET[dash1 + 1..].find('-')
            .map(|i| i + dash1 + 1)
            .unwrap_or_else(|| fatal!("Cannot parse target: {}", TARGET));
        let dash3 = TARGET[dash2 + 1..].find('-')
            .map(|i| i + dash2 + 1)
            .unwrap_or(TARGET.len());
        Self::platform(&TARGET[(dash2 + 1)..dash3], &TARGET[0..dash1])
    }

    pub fn platform(target_os: &str, target_arch: &str) -> EasyTierFiles {
        match (target_os, target_arch) {
            ("windows", "x86_64") => EasyTierFiles {
                url: "https://github.com/$repository/releases/download/$version/easytier-windows-x86_64-$version.zip",
                files: &[
                    "easytier-windows-x86_64/easytier-core.exe",
                    "easytier-windows-x86_64/easytier-cli.exe",
                    "easytier-windows-x86_64/Packet.dll",
                ],
            },
            ("windows", "aarch64") => EasyTierFiles {
                url: "https://github.com/$repository/releases/download/$version/easytier-windows-arm64-$version.zip",
                files: &[
                    "easytier-windows-arm64/easytier-core.exe",
                    "easytier-windows-arm64/easytier-cli.exe",
                    "easytier-windows-arm64/Packet.dll",
                ],
            },
            ("linux", "x86_64") => EasyTierFiles {
                url: "https://github.com/$repository/releases/download/$version/easytier-linux-x86_64-$version.zip",
                files: &[
                    "easytier-linux-x86_64/easytier-core",
                    "easytier-linux-x86_64/easytier-cli",
                ],
            },
            ("linux", "aarch64") => EasyTierFiles {
                url: "https://github.com/$repository/releases/download/$version/easytier-linux-aarch64-$version.zip",
                files: &[
                    "easytier-linux-aarch64/easytier-core",
                    "easytier-linux-aarch64/easytier-cli",
                ],
            },
            ("linux", "riscv64") => EasyTierFiles {
                url: "https://github.com/$repository/releases/download/$version/easytier-linux-riscv64-$version.zip",
                files: &[
                    "easytier-linux-riscv64/easytier-core",
                    "easytier-linux-riscv64/easytier-cli",
                ],
            },
            ("linux", "loongarch64") => EasyTierFiles {
                url: "https://github.com/$repository/releases/download/$version/easytier-linux-loongarch64-$version.zip",
                files: &[
                    "easytier-linux-loongarch64/easytier-core",
                    "easytier-linux-loongarch64/easytier-cli",
                ],
            },
            ("macos", "x86_64") => EasyTierFiles {
                url: "https://github.com/$repository/releases/download/$version/easytier-macos-x86_64-$version.zip",
                files: &[
                    "easytier-macos-x86_64/easytier-core",
                    "easytier-macos-x86_64/easytier-cli",
                ],
            },
            ("macos", "aarch64") => EasyTierFiles {
                url: "https://github.com/$repository/releases/download/$version/easytier-macos-aarch64-$version.zip",
                files: &[
                    "easytier-macos-aarch64/easytier-core",
                    "easytier-macos-aarch64/easytier-cli",
                ],
            },
            ("freebsd", "x86_64") => EasyTierFiles {
                url: "https://github.com/$repository/releases/download/$version/easytier-freebsd-13.2-x86_64-$version.zip",
                files: &[
                    "easytier-freebsd-13.2-x86_64/easytier-core",
                    "easytier-freebsd-13.2-x86_64/easytier-cli",
                ],
            },
            ("android", "arm") | ("android", "aarch64") | ("android", "x86") | ("android", "x86_64") => EasyTierFiles {
                url: "",
                files: &[],
            },
            _ => fatal!("Cannot compile Terracotta for {}-{}: Cannot find valid EasyTier binary.", target_os, target_arch),
        }
    }

    pub fn extract_to(&self, directory: impl AsRef<Path>, progress: &MultiProgress) {
        let marker = directory.as_ref().join(".xtask");
        if fs::metadata(&marker).is_ok() {
            return;
        }

        let path = temp_dir().join(format!("downloaded-easytier-{}.zip", process::id()));
        let file = self.download(&self.make_url(), &path, progress);
        let mut file = zip::ZipArchive::new(file)
            .unwrap_or_else(|e| fatal!("Cannot open the downloaded bundle {}: {}", path.display(), e));

        for entry_name in self.files {
            let mut entry = file.by_name(entry_name).unwrap_or_else(|e| fatal!("Cannot find entry {} inside the downloaded bundle: {}", entry_name, e));
            let path = directory.as_ref().join(
                match entry_name.rfind("/") {
                    Some(i) => &entry_name[(i + 1)..],
                    None => entry_name
                }
            );

            progress::copy(
                progress, "Decompressing", "Decompressed", entry_name.to_string(), entry.size(),
                &mut entry, &mut File::create(&path).unwrap_or_else(|e| fatal!("Cannot write {}: {}", path.display(), e))
            ).unwrap_or_else(|e| fatal!("Cannot write {}: {}", path.display(), e));
        }

        fs::write(&marker, b"").unwrap_or_else(|e| fatal!("Cannot write {}: {}", path.display(), e));
    }

    fn download(&self, url: &str, out: &Path, progress: &MultiProgress) -> File {
        let mut request = ureq::get(url);
        for token_name in ["GH_TOKEN", "GITHUB_TOKEN"] {
            match var(token_name) {
                Ok(token) => {
                    request = request.header("Authorization", format!("Bearer {}", token))
                }
                Err(VarError::NotPresent) => {}
                Err(VarError::NotUnicode(_)) => fatal!("Cannot parse env variable {}: not a unicode", token_name),
            }
        }

        let mut response = request.call()
            .unwrap_or_else(|err| fatal!("cannot request {}: {}", url, err));
        if response.status() != 200 {
            unreachable!("ureq's http_status_as_error is true.")
        }

        let mut file = OpenOptions::new()
            .read(true).write(true).create(true).truncate(true)
            .open(out)
            .unwrap_or_else(|err| fatal!("cannot create the out file: {}", err));
        progress::copy(
            progress, "Downloading", "Downloaded", "EasyTier",
            response.body().content_length().unwrap_or(0),
            &mut response.body_mut().as_reader(),
            &mut file,
        ).unwrap_or_else(|err| fatal!("cannot write the out file: {}", err));
        file
    }

    fn make_url(&self) -> String {
        let path = Path::new(ROOT).join("Cargo.toml");
        let content = fs::read_to_string(&path)
            .unwrap_or_else(|e| fatal!("Cannot read Cargo.toml at {}: {}", path.display(), e));

        let manifest = toml::from_str::<toml::Table>(&content)
            .unwrap_or_else(|e| fatal!("Cannot parse Cargo.toml at {}: {}", path.display(), e));

        let metadata = &manifest["package"]["metadata"]["terracotta"]["easytier"];
        let mut url = self.url.to_string();
        for name in ["repository", "version"] {
            url = url.replace(
                &format!("${}", name),
                metadata[name].as_str()
                    .unwrap_or_else(|| fatal!("Cannot parse Cargo.toml at {}: cannot read {}", path.display(), name)),
            );
        }
        url
    }
}

