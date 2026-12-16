#![no_main]
#[path = "../../tests/support/session.rs"]
mod session;

libfuzzer_sys::fuzz_target!(|input: &[u8]| session::exercise(input));
