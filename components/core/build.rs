use std::env;

fn main() {
    for (key, value) in env::vars() {
        if key.starts_with("CARGO_CFG_") {
            println!("cargo::rustc-env={}={}", key, value);
        }
    }
}