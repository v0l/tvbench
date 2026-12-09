pub mod release;

#[cfg(test)]
mod release_tests;

pub use release::{HintService, IdHint, KindHint, Parsed, parse_release_name};
