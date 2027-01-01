use std::ffi::OsString;
use std::path::PathBuf;
use std::{env, fs};

fn main() {
    let mut path = PathBuf::from(get_var("CARGO_MANIFEST_DIR"));
    path.pop();
    path.pop();
    path.push("Cargo.toml");
    println!("cargo::rerun-if-changed={}", path.display());
    let input = fs::read_to_string(path).expect("Cannot read Cargo.toml file.")
        .parse::<toml::Table>().expect("Cargo.toml must be a valid toml file.");
    let dependency = &input["workspace"]["dependencies"]["easytier"];
    let version = dependency.get("tag").or_else(|| dependency.get("branch"))
        .and_then(toml::Value::as_str).expect("Missing EasyTier tag or branch");
    println!("cargo::rustc-env=TERRACOTTA_ET_VERSION={}", version);
}

pub fn get_var<>(key: &str) -> OsString {
    println!("cargo::rerun-if-env-changed={}", key);
    env::var_os(key).unwrap_or_else(|| panic!("Cannot access env variable {}", key))
}
