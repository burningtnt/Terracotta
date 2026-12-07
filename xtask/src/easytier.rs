use crate::{TARGET, fatal};
use std::path::Path;

pub struct EasyTierFiles {
    url: &'static str,
    files: &'static [&'static str],
}

impl EasyTierFiles {
    pub fn current_target() -> EasyTierFiles {
        let dash1 = TARGET.find('-').unwrap_or_else(|| fatal!("Cannot parse target: {}", TARGET));
        let dash2 = TARGET.find('-').unwrap_or_else(|| fatal!("Cannot parse target: {}", TARGET));
        let dash3 = TARGET.find('-').unwrap_or(TARGET.len());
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

    pub fn extract_to(path: impl AsRef<Path>) {
        let path = path.as_ref();
        
        
    }
}
