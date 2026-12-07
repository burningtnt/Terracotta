extern crate proc_macro;
use proc_macro::TokenStream;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

#[proc_macro]
pub fn compile_time(_: TokenStream) -> TokenStream {
    static TIMESTAMP: LazyLock<u128> = LazyLock::new(||
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );

    format!("({}u128)", *TIMESTAMP).parse().unwrap()
}