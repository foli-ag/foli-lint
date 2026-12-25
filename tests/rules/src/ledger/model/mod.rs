use std::{fmt, time::SystemTime};

use serde::{Serialize, Serializer};
use sqlx::{PgConnection, Postgres};
use utoipa::{PartialSchema, ToSchema};

use super::workflow::LedgerWorkflow;

/// Selected by a query and returned as JSON.
#[derive(Serialize, ToSchema)]
pub(crate) struct Entry {
    pub id: i64, //~ openapi_field_docs
    #[serde(skip)]
    pub secret: String, //~ model_hidden_fields
}

pub(crate) struct Tally {
    pub id: i64,
    pub total: i64,
}

pub(crate) enum Kind {
    Debit,
}

impl Serialize for Kind {
    //~^ model_serde_implementation
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str("debit")
    }
}

impl sqlx::Type<Postgres> for Kind {
    //~^ model_sqlx_implementation
    fn type_info() -> sqlx::postgres::PgTypeInfo {
        <String as sqlx::Type<Postgres>>::type_info()
    }
}

impl PartialSchema for Kind {
    //~^ model_utoipa_implementation
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::Schema> {
        String::schema()
    }
}

impl Kind {
    fn load(_db: &mut PgConnection) {} //~ model_database_access

    fn coordinate(_workflow: &LedgerWorkflow) {} //~ model_orchestration

    fn sampled() -> SystemTime {
        SystemTime::now() //~ model_clock
    }

    async fn wait() {} //~ model_async
}

pub(crate) fn helper() {} //~ model_free_function

#[derive(Debug)]
pub(crate) struct Misplaced; //~ domain_error_location

impl fmt::Display for Misplaced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("misplaced")
    }
}

impl std::error::Error for Misplaced {}
