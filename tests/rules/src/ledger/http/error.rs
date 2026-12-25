use sebs_problem::Problem;

use crate::ledger::error::LedgerError;

#[derive(Problem)]
pub(crate) enum CloseProblem {
    #[response(status = 409)]
    Closed,
    #[response(status = 404)]
    Missing,
}

impl From<LedgerError> for Problem<CloseProblem> {
    fn from(error: LedgerError) -> Self {
        match error {
            //~^ problem_internal_variant
            LedgerError::Closed => CloseProblem::Closed.into(),
            LedgerError::Missing | LedgerError::Internal(_) => CloseProblem::Missing.into(),
        }
    }
}

#[derive(Problem)]
pub(crate) enum ReadProblem {
    #[response(status = 404)]
    Missing,
    #[response(status = 503)]
    #[problem(internal)]
    Unavailable,
}

impl From<LedgerError> for Problem<ReadProblem> {
    fn from(error: LedgerError) -> Self {
        match error {
            LedgerError::Internal(_) => ReadProblem::Unavailable.into(), //~ problem_cause
            _ => ReadProblem::Missing.into(),                            //~ problem_catch_all
        }
    }
}
