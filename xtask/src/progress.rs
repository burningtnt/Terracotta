use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs::File;
use std::{io, mem};
use std::io::{Read, Write};
use crate::fatal;

pub fn template_sized() -> ProgressStyle {
    ProgressStyle::with_template("{prefix:>12.cyan.bold} {msg} [{bar:25}] {bytes}/{total_bytes} ({eta})").unwrap().progress_chars("=> ")
}

pub fn template_unsized() -> ProgressStyle {
    ProgressStyle::with_template("{prefix:>12.cyan.bold} {msg} {spinner} {bytes}").unwrap()
}

pub fn template_finished() -> ProgressStyle {
    ProgressStyle::with_template("{prefix:>12.green.bold} {msg} ({total_bytes} in {elapsed})").unwrap()
}

pub fn copy<P, Q>(
    progress: &MultiProgress,
    prefix_pending: impl Into<Cow<'static, str>>,
    prefix_finished: impl Into<Cow<'static, str>>,
    name: impl Into<Cow<'static, str>>,
    size: u64,
    from: &mut P,
    to: &mut Q,
) -> io::Result<u64>
where
    P: Read + ?Sized,
    Q: Write + ?Sized,
{
    let pb = permanent_pb(progress, if size == 0 { ProgressBar::new_spinner() } else { ProgressBar::new(size) });
    pb.set_style(if size == 0 { template_unsized() } else { template_sized() });
    pb.set_prefix(prefix_pending.into());
    pb.set_message(name.into());

    let result = io::copy(&mut pb.wrap_read(from), to);
    match &result {
        Ok(_) => {
            pb.set_style(template_finished());
            pb.set_prefix(prefix_finished.into())
        }
        Err(_) => pb.abandon_with_message("Failed"),
    }
    result
}

pub fn copy_file(progress: &MultiProgress, name: impl Into<Cow<'static, str>>, from: impl AsRef<OsStr>, to: impl AsRef<OsStr>) {
    let from = from.as_ref();
    let to = to.as_ref();
    copy(
        progress, "Copying", "Copied", name, 0,
        &mut File::open(from).unwrap_or_else(|e| fatal!("Cannot open {}: {}", from.display(), e)),
        &mut File::create(to).unwrap_or_else(|e| fatal!("Cannot open {}: {}", to.display(), e)),
    ).unwrap_or_else(|e| fatal!("Unable to copy {} to {}: {}", from.display(), to.display(), e));
}

pub fn permanent_pb(mp: &MultiProgress, pb: ProgressBar) -> ProgressBar {
    let pb = mp.add(pb);
    mem::forget(pb.clone());
    pb
}