use std::{env, fs};
use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=Cargo.toml");

    let manifest = Path::new(&env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("Cargo.toml");
    let manifest = fs::read_to_string(&manifest)
        .unwrap_or_else(|error| panic!("Cannot read {}: {}", manifest.display(), error))
        .parse::<toml::Table>()
        .unwrap_or_else(|error| panic!("Cannot parse {}: {}", manifest.display(), error));

    let version = manifest
        .get("package")
        .and_then(|package| package.get("metadata"))
        .and_then(|metadata| metadata.get("easytier"))
        .and_then(|easytier| easytier.get("version"))
        .and_then(|version| version.as_str())
        .expect("Cannot find package.metadata.easytier.version");

    println!("cargo::rustc-env=TERRACOTTA_ET_VERSION={}", version);
}
