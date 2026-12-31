use sqlx::PgConnection;

use crate::ledger::{model::Tally, store::LedgerStore};

pub(crate) struct ReportsStore<'a>(&'a mut PgConnection);

pub(crate) trait ReportsExt {
    fn reports(&mut self) -> ReportsStore<'_>;
}

impl ReportsExt for LedgerStore<'_> {
    fn reports(&mut self) -> ReportsStore<'_> {
        ReportsStore(self.connection())
    }
}

// A shortcut is still invalid when the full path also exists.
impl ReportsExt for PgConnection {
    //~^ store_accessor
    fn reports(&mut self) -> ReportsStore<'_> {
        ReportsStore(self)
    }
}

impl ReportsStore<'_> {
    async fn tallies(&mut self) -> sqlx::Result<Vec<Tally>> {
        // Neither the SQL nor the projection belongs to reports.
        sqlx::query_file_as!(Tally, "src/ledger/sql/tallies.sql") //~ store_query_file
            .fetch_all(&mut *self.0) //~^ store_query_model
            .await
    }
}
