use super::error::LedgerError;

#[derive(Clone, Default)]
pub(crate) struct LedgerWorkflow;

impl LedgerWorkflow {
    pub(crate) async fn close(&self) -> Result<(), LedgerError> {
        Err(LedgerError::Closed)
    }
}
