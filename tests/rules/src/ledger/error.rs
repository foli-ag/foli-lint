use std::fmt;

#[derive(Debug)]
pub(crate) enum LedgerError {
    Closed,
    Missing,
    Internal(anyhow::Error),
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ledger")
    }
}

impl std::error::Error for LedgerError {}
