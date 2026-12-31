//! Provider-independent engine. Knows nothing about HTTP, MCP or any provider.

pub mod audit;
mod batch;
pub mod budget;
pub mod config;
pub mod display;
pub mod engine;
pub mod policy;
pub mod redact;
pub mod registry;
pub mod tool;

pub use config::{Config, Paths};
pub use engine::{Engine, SubmitOptions};

/// Random identifier or key: `bytes` of operating-system randomness as hex.
pub fn random_hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).expect("the operating system provides randomness");
    hex(&buffer)
}

pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    hex(&sha2::Sha256::digest(data))
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Compare without leaking the position of the first difference.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
