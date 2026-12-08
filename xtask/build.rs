use std::path::PathBuf;

fn main() {
    for name in ["TARGET", "RUSTC", "CARGO", "OUT_DIR"] {
        set_var(name, &var(name))
    }

    let mut root = PathBuf::from(var("CARGO_MANIFEST_DIR"));
    root.pop();
    set_var("ROOT", root.to_str().expect("Terracotta is placed under a folder whose path can't be represented as UTF-8."));
}

fn set_var(name: &str, value: &str) {
    println!("cargo:rustc-env=XTASK_{}={}", name, value);
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|e| unreachable!("Cannot find env variable {}: {}", name, e))
}