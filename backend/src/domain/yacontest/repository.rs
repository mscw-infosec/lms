use crate::domain::yacontest::model::{
    ContestAccount, ContestAccountRow, ContestAccountsImport, ContestAccountsStats,
};
use crate::errors::Result;
use crate::gen_openapi::DummyRepository;
use async_trait::async_trait;
use impl_unimplemented::impl_unimplemented;
use uuid::Uuid;

#[impl_unimplemented(DummyRepository)]
#[async_trait]
pub trait YaContestRepository {
    async fn get_account(&self, user_id: Uuid) -> Result<Option<ContestAccount>>;

    /// Hands out a free account from the pool, or returns the one the user already has.
    /// `None` when the pool is exhausted.
    async fn assign_free_account(&self, user_id: Uuid) -> Result<Option<ContestAccount>>;

    /// Upserts accounts by login, updating passwords of existing ones.
    async fn import_accounts(&self, accounts: &[(String, String)])
    -> Result<ContestAccountsImport>;

    async fn list_accounts(
        &self,
        limit: i64,
        offset: i64,
        only_assigned: Option<bool>,
        search: Option<String>,
    ) -> Result<(Vec<ContestAccountRow>, i64)>;

    async fn accounts_stats(&self) -> Result<ContestAccountsStats>;

    async fn unassign_account(&self, login: &str) -> Result<()>;

    async fn assign_account(&self, login: &str, user_id: Uuid) -> Result<()>;
}
