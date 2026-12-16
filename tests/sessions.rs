#[path = "support/session.rs"]
mod session;

#[test]
fn mixed_session_fuzz_smoke() {
    let mut seed = 0xd1ff_u64;
    let mut input = [0; 257];
    for _ in 0..256 {
        for byte in &mut input {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            *byte = (seed >> 32) as u8;
        }
        session::exercise(&input);
    }
}
