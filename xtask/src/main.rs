extern crate core;

use crate::easytier::EasyTierFiles;
use indicatif::MultiProgress;
use std::ffi::OsStr;
use std::fs::File;
use std::path::Path;
use std::process::Command;
use std::env;

mod easytier;
mod progress;

const TARGET: &str = env!("XTASK_TARGET");
// const RUSTC: &str = env!("XTASK_RUSTC");
const CARGO: &str = env!("XTASK_CARGO");
// const OUT_DIR: &str = env!("XTASK_OUT_DIR");
const ROOT: &str = env!("XTASK_ROOT");

fn main() {
    let progress = MultiProgress::new();

    match env::args_os()
        .skip(1)
        .map(|s| s.leak().to_str().unwrap_or_else(|| fatal!("Usage: cargo x <build [--dev|--release]|dev|init>")))
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["build"] | ["build", "--dev"] => todo!(),
        ["build", "--release"] => todo!(),
        ["dev"] => {
            delegate(CARGO, ["build", "--target", TARGET, "--package", "platform-pc", "--package", "jvmti-agent"]);
            EasyTierFiles::current_target()
                .extract_to(Path::new(ROOT).join("target/debug"), &progress);

            let mut from = Path::new(ROOT).join("target");
            from.push(TARGET);
            from.push("debug/platform-pc.exe");
            let to = Path::new(ROOT).join("target/debug/platform-pc.exe");
            progress::copy(
                &progress, "Copying", "Copied", "Platform PC", 0,
                &mut File::open(&from).unwrap_or_else(|e| fatal!("Cannot open {}: {}", from.display(), e)),
                &mut File::create(&to).unwrap_or_else(|e| fatal!("Cannot open {}: {}", to.display(), e)),
            ).unwrap_or_else(|e| fatal!("Unable to copy {} to {}: {}", from.display(), to.display(), e));

            if let Err(e) = Command::new(&to)
                .args([OsStr::new("--dev"), Path::new(ROOT).join("target/tmp/running-terracotta").as_os_str()])
                .current_dir(Path::new(ROOT).join("target/debug"))
                .status() {
                fatal!("Cannot launch platform-pc: {}", e);
            }
        }
        ["init"] => delegate(CARGO, ["check", "--all-targets", "--workspace", "--keep-going"]),
        [] => println!("Usage: cargo x <build [--dev|--release]|dev|init>"),
        _ => fatal!("Usage: cargo x <build [--dev|--release]|dev|init>"),
    }
}

fn delegate<S, I, E>(program: S, args: I)
where
    S: AsRef<OsStr>,
    I: IntoIterator<Item=E>,
    E: AsRef<OsStr>,
{
    let program = program.as_ref();

    let temp = Path::new(ROOT).join("target").join("tmp");
    if let Err(e) = std::fs::create_dir_all(&temp) {
        fatal!("Cannot create the temporary directory {}: {}", temp.display(), e);
    }

    let mut command = Command::new(program);

    command
        .args(args)
        .current_dir(ROOT)
        .env("TMP", &temp)
        .env("TEMP", &temp)
        .env("TMPDIR", &temp);
    for (name, _) in env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"CARGO_") {
            command.env_remove(&name);
        }
    }

    if !command.status().is_ok_and(|status| status.success()) {
        fatal!("Cannot execute {}: process terminated unexpectedly", program.to_str().unwrap_or("<unknown>"));
    }
}

#[macro_export]
macro_rules! fatal {
    ($($arg:tt)*) => {{
        ::std::print!("{}: ", <&str as ::owo_colors::OwoColorize>::red(&"error"));
        ::std::println!($($arg)*);
        ::std::process::exit(1)
    }}
}
