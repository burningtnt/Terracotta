use crate::errors::IntoAnyhow;
use crate::{RUNTIME, report, transform::*};
use anyhow::{Context, bail};
use jvmti_bindings::agent::AgentLoadContext;
use jvmti_bindings::callbacks::{CallbackContext, ClassFileLoadHookEvent};
use jvmti_bindings::env::{JniEnv, Jvmti};
use jvmti_bindings::prelude::jvmti::jvmtiCapabilities;
use jvmti_bindings::{jni, jvm_call};
use std::path::PathBuf;
use std::ptr;
use std::str::FromStr;

#[derive(Default)]
pub struct Runtime {
    pub port: u16,
    pub env: Option<Jvmti>,
}

// SAFETY: JVMTI environment can be safely shared across threads.
unsafe impl Send for Runtime {}
unsafe impl Sync for Runtime {}

pub fn on_initialize(context: &AgentLoadContext<'_>) -> anyhow::Result<()> {
    let env = context.vm().jvmti().context("cannot attach JVMTI")?;

    let options = context.option_bytes().context("illegal context")?;
    let port = u16::from_le_bytes(
        <[u8; 2]>::try_from(&options[0..2])
            .context("illegal context: expecting 2 bytes")?
    );
    let lock = PathBuf::from_str(str::from_utf8(&options[2..])?)?;

    // SAFETY: JVMTI environment can be safely cloned, as all states are stored in the VM side.
    { *RUNTIME.lock() = Runtime { port, env: Some(unsafe { ptr::read(&env) }) }; }

    use_jni(context, |jni| {
        let mut capabilities = jvmtiCapabilities::default();
        capabilities.set_can_generate_all_class_hook_events(true);
        capabilities.set_can_retransform_classes(true);
        capabilities.set_can_retransform_any_class(true);
        env.add_capabilities(&capabilities).context("add_capabilities")?;

        env.enable_vm_lifecycle_events().context("enable_vm_lifecycle_events")?;
        env.enable_class_file_load_hook_events().context("enable_class_file_load_hook_events")?;
        env.set_default_agent_callbacks().context("set_default_agent_callbacks")?;

        let callback_class_name = callback_class_name();
        let callback_body = callback_class_body(&callback_class_name).context("Cannot rename Multicasts.class")?;
        // SAFETY: A null loader selects the bootstrap loader and the bytes match the requested name.
        let jclass_callback = unsafe {
            jni.define_class(&callback_class_name, ptr::null_mut(), &callback_body)
                .context("define_class")?
        };
        unsafe {
            jni.register_natives(jclass_callback, &callback_class_natives()).context("register_natives")?
        };

        let jclass_datagram_socket_adapter = jni.find_class_cstr(DATAGRAM_SOCKET_ADAPTER).context("find_class_cstr")?;
        unsafe { env.retransform_classes(&[jclass_datagram_socket_adapter]).context("retransform_classes")? };

        Ok(())
    })?;

    report::initialize_background(lock);

    Ok(())
}

fn use_jni<F, R>(context: &AgentLoadContext<'_>, function: F) -> anyhow::Result<R>
where
    F: FnOnce(JniEnv) -> anyhow::Result<R>,
{
    unsafe {
        let vm = context.vm().raw();
        let mut env_ptr: *mut std::os::raw::c_void = ptr::null_mut();
        match jvm_call!(vm, GetEnv, &mut env_ptr, jni::JNI_VERSION_1_8) {
            jni::JNI_EDETACHED => {
                let result = jvm_call!(vm, AttachCurrentThreadAsDaemon, &mut env_ptr, ptr::null_mut());
                if result != jni::JNI_OK {
                    bail!("Cannot call AttachCurrentThreadAsDaemon: err = {}", result)
                }
                if env_ptr.is_null() {
                    bail!("Cannot call AttachCurrentThreadAsDaemon: env = NULL while err = JNI_OK (0), your VM is corrupted!")
                }
                scopeguard::defer! { let _ = jvm_call!(vm, DetachCurrentThread); }

                function(JniEnv::from_raw(env_ptr.cast()))
            }
            jni::JNI_OK if !env_ptr.is_null() => function(JniEnv::from_raw(env_ptr.cast())),
            jni::JNI_OK => bail!("Cannot call GetEnv: env = NULL while err = JNI_OK (0), your VM is corrupted!"),
            result => bail!("Cannot call GetEnv: err = {}", result)
        }
    }
}

pub fn on_load_classes<'a>(context: CallbackContext<'a>, mut event: ClassFileLoadHookEvent<'a>) -> anyhow::Result<()> {
    if event.name().is_some_and(|name| name.eq(DATAGRAM_SOCKET_ADAPTER)) {
        let data = transform_datagram_socket_adapter(event.class_data())?;
        event.set_transformed_class(&context, &data).context("set_transformed_class")?;
    }

    Ok(())
}

