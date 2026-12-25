//! The one path the linter matches: `foli_axum_rate_limit::extractor::Policy`.
pub mod extractor {
    pub trait Policy {
        fn admit(&self) -> bool;
    }
}
