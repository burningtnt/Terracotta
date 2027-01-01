use std::fmt::Display;
use anyhow::Context;
use jvmti_bindings::jni::jint;
use jvmti_bindings::prelude::jvmti::{error_name, jvmtiError};

pub trait IntoAnyhow<T> {
    fn context<C>(self, context: C) -> anyhow::Result<T>
    where
        C: Display + Send + Sync + 'static;

    // fn with_context<C, F>(self, context: F) -> anyhow::Result<T>
    // where
    //     C: Display + Send + Sync + 'static,
    //     F: FnOnce() -> C;
}

fn from_jvmti<T>(err: Result<T, jvmtiError>) -> anyhow::Result<T> {
    err.map_err(|err| match error_name(err) {
        "JVMTI_ERROR_UNKNOWN" => anyhow::anyhow!("Cannot invoke a JVMTI function: err = JVMTI_ERROR_UNKNOWN ({})", err.raw()),
        err => anyhow::anyhow!("Cannot invoke a JVMTI function: err = {}", err)
    })
}

impl<T> IntoAnyhow<T> for Result<T, jvmtiError> {
    fn context<C>(self, context: C) -> anyhow::Result<T>
    where
        C: Display + Send + Sync + 'static
    {
        from_jvmti(self).context(context)
    }

    // fn with_context<C, F>(self, context: F) -> anyhow::Result<T>
    // where
    //     C: Display + Send + Sync + 'static,
    //     F: FnOnce() -> C
    // {
    //     from_jvmti(self).with_context(context)
    // }
}

fn from_jint<T>(err: Result<T, jint>) -> anyhow::Result<T> {
    err.map_err(|err| anyhow::anyhow!("Cannot invoke a JNI function: err = {}", err))
}

impl<T> IntoAnyhow<T> for Result<T, jint> {
    fn context<C>(self, context: C) -> anyhow::Result<T>
    where
        C: Display + Send + Sync + 'static
    {
        from_jint(self).context(context)
    }

    // fn with_context<C, F>(self, context: F) -> anyhow::Result<T>
    // where
    //     C: Display + Send + Sync + 'static,
    //     F: FnOnce() -> C
    // {
    //     from_jint(self).with_context(context)
    // }
}