use std::ffi::OsString;
use std::{env, fs};
use std::path::Path;

fn main() {
    let input = fs::read_to_string(Path::new(&get_var("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap()
        .parse::<toml::Table>().unwrap();
    let version = input.get("dependencies").unwrap().as_table().unwrap()
        .get("easytier").unwrap().as_table().unwrap()
        .get("tag").unwrap().as_str().unwrap();

    println!("cargo::rustc-env=TERRACOTTA_ET_VERSION={}", version);
}

pub fn get_var<>(key: &str) -> OsString {
    println!("cargo::rerun-if-env-changed={}", key);
    env::var_os(key).unwrap_or_else(|| panic!("Cannot access env variable {}", key))
}
