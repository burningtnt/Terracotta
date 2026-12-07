mod errors;
mod runtime;
mod report;
mod transform;

use jvmti_bindings::jni::jint;
use jvmti_bindings::prelude::*;
use parking_lot::Mutex;
use runtime::Runtime;

pub static RUNTIME: Mutex<Runtime> = Mutex::new(Runtime { port: 0, env: None});

#[derive(Default)]
struct TerracottaJVMTI;

export_agent!(TerracottaJVMTI);
impl Agent for TerracottaJVMTI {
    fn on_load(&self, context: AgentLoadContext<'_>) -> jint {
        if let Err(e) = runtime::on_initialize(&context) {
            let _ = report::try_report_err(e);
        }

        jni::JNI_OK
    }

    fn vm_init(&self, _: CallbackContext<'_>, _: ThreadEvent) {}

    fn vm_death(&self, _: CallbackContext<'_>) {}

    fn class_file_load_hook<'callback>(&self, context: CallbackContext<'callback>, event: ClassFileLoadHookEvent<'callback>) {
        if let Err(e) = runtime::on_load_classes(context, event) {
            let _ = report::try_report_err(e);
        }
    }
}
