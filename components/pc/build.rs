use std::{env, path::Path};

fn main() {
    let desc = get_var("TARGET").unwrap().replace('-', "_").to_uppercase();

    let version = get_var("TERRACOTTA_VERSION").unwrap_or_else(|_| "snapshot".to_string());
    println!("cargo::rustc-env=TERRACOTTA_VERSION={}", version);

    let target_family = get_var("CARGO_CFG_TARGET_FAMILY").unwrap().to_string();
    if target_family == "windows" {
        println!("cargo::rerun-if-changed=../../build/windows/icon.ico");
        let mut compiler = winresource::WindowsResource::new();

        {
            let current = Path::new(&get_var("CARGO_MANIFEST_DIR").unwrap()).to_owned();

            if let Ok(windres) = get_var(format!("CARGO_TARGET_{}_WINDRES_PATH", desc)) {
                let windres = current.join(windres);
                compiler.set_windres_path(windres.to_str().unwrap());
            }
            if let Ok(ar) = get_var(format!("CARGO_TARGET_{}_AR", desc)) {
                let ar = current.join(ar);
                compiler.set_ar_path(ar.to_str().unwrap());
            }
        }

        for vs in ["FileVersion", "ProductVersion"] {
            compiler.set(vs, &version);
        }
        compiler.set_icon("../../build/windows/icon.ico");
        compiler.compile().unwrap();
    }

    for (key, value) in env::vars() {
        if key.starts_with("CARGO_CFG_") {
            println!("cargo::rustc-env={}={}", key, value);
        }
    }
}

pub fn get_var<K: AsRef<std::ffi::os_str::OsStr>>(key: K) -> Result<String, env::VarError> {
    println!(
        "cargo::rerun-if-env-changed={}",
        key.as_ref().to_string_lossy()
    );
    env::var(key.as_ref())
}
