use std::ffi::OsString;
use std::path::PathBuf;
use std::{env, fs};

fn main() {
    let mut path = PathBuf::from(get_var("CARGO_MANIFEST_DIR"));
    path.pop();
    path.pop();
    path.push("Cargo.toml");
    let input = fs::read_to_string(path).expect("Cannot read Cargo.toml file.")
        .parse::<toml::Table>().expect("Cargo.toml must be a valid toml file.");
    let version = input["workspace"]["dependencies"]["easytier"]["tag"]
        .as_str().expect("Cannot read $.workspace.dependencies.easytier.tag");
    println!("cargo::rustc-env=TERRACOTTA_ET_VERSION={}", version);
}

pub fn get_var<>(key: &str) -> OsString {
    println!("cargo::rerun-if-env-changed={}", key);
    env::var_os(key).unwrap_or_else(|| panic!("Cannot access env variable {}", key))
}
