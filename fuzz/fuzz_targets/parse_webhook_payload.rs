#![no_main]

#[path = "../checks/parse_webhook_payload.rs"]
mod checks;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| checks::check(data));
