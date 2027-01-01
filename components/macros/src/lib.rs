extern crate proc_macro;
use proc_macro::TokenStream;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

#[proc_macro]
pub fn compile_time(_: TokenStream) -> TokenStream {
    static TIMESTAMP: LazyLock<u128> = LazyLock::new(||
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("Duration since UNIX_EPOCH should never fail.")
            .as_millis()
    );

    format!("({}u128)", *TIMESTAMP).parse().expect("(<u128>u128) is always a valid token stream.")
}