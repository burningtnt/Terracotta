use std::env::var;

fn main() {
    let target = var("TARGET").expect("Cannot find env variable: TARGET");
    let rustc = var("RUSTC").expect("Cannot find env variable: RUSTC");
    let cargo = var("CARGO").expect("Cannot find env variable: RUSTC");

    println!("cargo:rustc-env=XTASK_TARGET={}", target);
    println!("cargo:rustc-env=XTASK_RUSTC={}", rustc);
    println!("cargo:rustc-env=XTASK_CARGO={}", cargo);
}