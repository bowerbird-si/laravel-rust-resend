#![no_main]

#[path = "../checks/verify_webhook_signature.rs"]
mod checks;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| checks::check(data));
