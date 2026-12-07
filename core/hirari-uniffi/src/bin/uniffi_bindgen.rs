//! Version-locked UniFFI bindgen CLI (always matches the workspace `uniffi` crate version).

fn main() {
    uniffi::uniffi_bindgen_main();
}
