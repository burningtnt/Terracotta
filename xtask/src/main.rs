extern crate core;

use owo_colors::OwoColorize;
use std::ffi::OsStr;
use std::process::Command;
use crate::easytier::EasyTierFiles;

mod easytier;

const TARGET: &str = env!("XTASK_TARGET");
// const RUSTC: &str = env!("XTASK_RUSTC");
const CARGO: &str = env!("XTASK_CARGO");

fn main() {
    match std::env::args_os()
        .skip(1)
        .map(|s| s.leak().to_str().unwrap_or_else(|| fatal!("Usage: cargo x <build [--dev|--release]|dev|init>")))
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["build"] | ["build", "--dev"] => todo!(),
        ["build", "--release"] => todo!(),
        ["dev"] => {
            delegate(CARGO, ["build", "--target", TARGET, "--debug", "--package", "platform-pc", "--package", "jvmti-agent"]);
            EasyTierFiles::current_target()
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

    if !Command::new(program).args(args).status().is_ok_and(|status| status.success()) {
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
