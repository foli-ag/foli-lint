use sqlx::{Connection, PgConnection};

use super::model::{Entry, Tally};

pub(crate) trait LedgerExt {
    fn ledger(&mut self) -> LedgerStore<'_>;
}

impl LedgerExt for PgConnection {
    fn ledger(&mut self) -> LedgerStore<'_> {
        LedgerStore {
            db: self,
            limit: 10,
        }
    }
}

pub(crate) struct LedgerStore<'a> {
    //~^ store_borrowed_db
    db: &'a mut PgConnection,
    limit: i64,
}

pub(crate) struct AuditStore<'a>(&'a mut PgConnection); //~ store_accessor

struct Stray {
    id: i64,
    total: i64,
}

impl LedgerStore<'_> {
    pub(super) fn connection(&mut self) -> &mut PgConnection {
        self.db
    }

    pub(crate) async fn entries(&mut self) -> sqlx::Result<Vec<Entry>> {
        sqlx::query_file_as!(Entry, "src/ledger/sql/entries.sql") //~ model_explicit_projection
            .fetch_all(&mut *self.db)
            .await
    }

    pub(crate) async fn tallies(&mut self) -> sqlx::Result<Vec<Tally>> {
        sqlx::query_file_as!(Tally, "src/ledger/sql/tallies.sql")
            .fetch_all(&mut *self.db)
            .await
    }

    #[cfg_attr(foli_lint, allow(foli::pedantic))] // cannot reach store_query_model
    async fn strays(&mut self) -> sqlx::Result<Vec<Stray>> {
        sqlx::query_file_as!(Stray, "src/ledger/sql/tallies.sql") //~ store_query_model
            .fetch_all(&mut *self.db)
            .await
    }

    pub(crate) async fn touch(&mut self) -> sqlx::Result<()> {
        let mut tx = self.db.begin().await?; //~ store_transaction_boundary
        sqlx::query("SELECT 1").execute(&mut *tx).await?; //~ store_query_file
        Ok(())
    }

    pub(crate) async fn limit(&self) -> i64 {
        //~^ store_method
        self.limit
    }
}
