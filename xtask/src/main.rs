extern crate core;

use crate::easytier::EasyTierFiles;
use indicatif::MultiProgress;
use std::env;
use std::ffi::OsStr;
use std::process::Command;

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
        ["build"] | ["build", "--dev"] => build_dev(&progress),
        ["build", "--release"] => todo!(),
        ["dev"] => {
            build_dev(&progress);

            if let Err(e) = Command::new(join!(ROOT, "target/debug/platform-pc.exe"))
                .args([OsStr::new("--dev"), join!(ROOT, "target/tmp/running-terracotta").as_os_str()])
                .current_dir(join!(ROOT, "target/debug"))
                .status() {
                fatal!("Cannot launch platform-pc: {}", e);
            }
        }
        ["init"] => delegate(CARGO, ["check", "--all-targets", "--workspace", "--keep-going"]),
        [] => println!("Usage: cargo x <build [--dev|--release]|dev|init>"),
        _ => fatal!("Usage: cargo x <build [--dev|--release]|dev|init>"),
    }
}

fn build_dev(progress: &MultiProgress) {
    delegate(CARGO, ["build", "--target", TARGET, "--package", "platform-pc", "--package", "jvmti-agent"]);
    EasyTierFiles::current_target()
        .extract_to(join!(ROOT, "target/debug"), progress);

    progress::copy_file(
        progress, "Executable PDB",
        join!(ROOT, "target", TARGET, "debug/platform_pc.pdb"),
        join!(ROOT, "target/debug/platform_pc.pdb"));

    progress::copy_file(
        progress, "Executable",
        join!(ROOT, "target", TARGET, "debug/platform-pc.exe"),
        join!(ROOT, "target/debug/platform-pc.exe")
    );
}

fn delegate<S, I, E>(program: S, args: I)
where
    S: AsRef<OsStr>,
    I: IntoIterator<Item=E>,
    E: AsRef<OsStr>,
{
    let program = program.as_ref();

    let mut command = Command::new(program);

    command
        .args(args)
        .current_dir(ROOT);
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
macro_rules! join {
    ($($part:expr),+ $(,)?) => {{
        let mut path = ::std::path::PathBuf::new();
        $(
            path.push(::core::convert::AsRef::<::std::ffi::OsStr>::as_ref(&$part));
        )+
        path
    }};
}

#[macro_export]
macro_rules! fatal {
    ($($arg:tt)*) => {{
        ::std::eprint!("{}: ", <&str as ::owo_colors::OwoColorize>::red(&"error"));
        ::std::eprintln!($($arg)*);
        // ::std::eprintln!("{}", ::std::backtrace::Backtrace::force_capture());
        ::std::process::exit(1)
    }}
}
