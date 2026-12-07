use crate::{report, RUNTIME};
use jvmti_bindings::prelude::jni::*;
use jvmti_bindings::prelude::*;
use lan_protocol::LanServer;
use std::ptr;
use crate::report::try_fetch;

pub fn callback_class_name() -> String {
    format!("net/burningtnt/terracotta/JVMTICallbacks_{:016X}", ptr::from_ref(&RUNTIME) as usize)
}

pub fn callback_class_body() -> &'static [u8] {
    include_bytes!("../../java/Multicasts.class")
}

pub fn callback_class_natives() -> [JNINativeMethod; 3] {
    macro_rules! make {
        (#cstr $value:literal) => {const {
            const VALUE: &str = ::core::concat!($value, "\0");
            const VALUE_C: &::std::ffi::CStr = match ::std::ffi::CStr::from_bytes_with_nul(VALUE.as_bytes()) {
                ::core::result::Result::Ok(v) => v,
                ::core::result::Result::Err(_) => ::core::panic!("{}", ::core::concat!(
                    "Encountered null byte in \"", $value, "\"",
                )),
            };
            VALUE_C
        }};
        ($name:literal, $signature:literal, $fn:ident) => {{
            const NAME: &::std::ffi::CStr = make!(#cstr $name);
            const SIGNATURE: &::std::ffi::CStr = make!(#cstr $signature);
            JNINativeMethod { name: NAME.as_ptr(), signature: SIGNATURE.as_ptr(), fnPtr: $fn as _ }
        }};
    }

    [
        make!("onSend", "([BII)V", on_send),
        make!("onReceive", "()[B", on_recv),
        make!("setAccessible", "(Ljava/lang/reflect/AccessibleObject;)I", set_accessible)
    ]
}

unsafe extern "system" fn on_send(env: *mut JNIEnv, _: jclass, buffer: jbyteArray, offset: jint, length: jint) {
    unsafe {
        let env = JniEnv::from_raw(env);

        let mut vec = Box::<[jbyte]>::new_uninit_slice(length as usize);
        env.get_byte_array_region(buffer, offset, length, vec.assume_init_mut());
        let vec = Box::from_raw(Box::into_raw(vec.assume_init()) as *mut [u8]);

        if let Some(server) = LanServer::parse(&vec) && let Err(e) = report::try_report_ok(server) {
            let _ = report::try_report_err(e);
        }
    }
}

unsafe extern "system" fn on_recv(env: *mut JNIEnv, _: jclass) -> jbyteArray {
    unsafe {
        let env = JniEnv::from_raw(env);
        match try_fetch() {
            Ok(Some(server)) => {
                let string = Box::from_raw(Box::into_raw(server.to_mc()) as *mut [jbyte]);
                let Some(array) = env.new_byte_array(string.len() as jsize) else { return ptr::null_mut() };
                env.set_byte_array_region(array, 0, string.len() as jsize, &string);
                array
            }
            Ok(None) => ptr::null_mut(),
            Err(e) => {
                let _ = report::try_report_err(e);
                ptr::null_mut()
            }
        }
    }
}

unsafe extern "system" fn set_accessible(env: *mut JNIEnv, _: jclass, object: jobject) -> jint {
    unsafe {
        let env = JniEnv::from_raw(env);
        let Some(ao) = env.find_class_cstr(c"java/lang/reflect/AccessibleObject") else { return 1; };
        let Some(mid) = env.get_method_id_cstr(ao, c"setAccessible", c"setAccessible(Z)V") else { return 2; };
        env.call_nonvirtual_void_method(object, ao, mid, &[jvalue { z: true as jboolean }]);
        0
    }
}