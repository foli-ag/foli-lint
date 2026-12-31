use axum::extract::State;
use sebs_problem::Problem;
use sebs_utoipa_axum::response::{Json, NoContent};
use sqlx::PgConnection;

use super::{error::CloseProblem, model::TallyView};
use crate::{
    ledger::{
        LedgerWorkflow,
        error::LedgerError,
        model::{Entry, Tally},
        reports::Reports,
    },
    state::AppState,
};

/// List entries
///
/// Returns every entry.
#[utoipa::path(get, path = "/entries")]
pub(crate) async fn entries(State(_app): State<AppState>, //~ handler_state
) -> Json<Vec<Entry>> {
    Json(Vec::new())
}

/// Show a tally
///
/// Returns the first tally.
#[utoipa::path(get, path = "/tally")]
pub(crate) async fn tally() -> Json<TallyView> {
    let row = Tally { id: 1, total: 2 };
    Json(TallyView {
        id: row.id,
        total: row.total,
    }) //~^^^ split_query_response_model
}

/// Close the ledger
///
/// Later writes fail.
#[utoipa::path(post, path = "/close")]
pub(crate) async fn close(
    State(ledger): State<LedgerWorkflow>,
) -> Result<NoContent, Problem<CloseProblem>> {
    ledger
        .close()
        .await
        .map_err(|error| -> Problem<CloseProblem> {
            match error {
                //~^ inline_problem_mapping
                LedgerError::Closed => CloseProblem::Closed.into(),
                LedgerError::Missing => CloseProblem::Missing.into(),
                LedgerError::Internal(_) => CloseProblem::Missing.into(),
            }
        })?;
    Ok(NoContent)
}

fn peek(_db: &mut PgConnection) {} //~ http_persistence

fn build() -> LedgerWorkflow {
    LedgerWorkflow::default() //~ handler_workflow_construction
}

fn build_reports() -> Reports {
    Reports::default() //~ handler_workflow_construction
}

#[derive(Problem)]
pub(crate) enum MisplacedProblem {
    //~^ http_error_location
    #[response(status = 404)]
    Missing,
}
