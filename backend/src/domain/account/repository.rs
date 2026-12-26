use async_trait::async_trait;
use impl_unimplemented::impl_unimplemented;
use uuid::Uuid;

use super::model::UserModel;
use crate::domain::account::model::{Attributes, UserRole};
use crate::errors::Result;
use crate::gen_openapi::DummyRepository;

#[async_trait]
#[impl_unimplemented(DummyRepository)]
pub trait AccountRepository {
    async fn get_user_by_id(&self, id: Uuid) -> Result<Option<UserModel>>;
    async fn get_user_by_email(&self, email: String) -> Result<Option<UserModel>>;
    async fn upsert_attributes(&self, id: Uuid, attributes: Attributes) -> Result<Attributes>;
    /// Returns whether the user had the attribute.
    async fn delete_attribute(&self, id: Uuid, key: &str) -> Result<bool>;
    async fn get_user_active_ctfd_tasks(&self, user_id: Uuid) -> Result<Vec<usize>>;
    async fn list_users(
        &self,
        limit: i32,
        offset: i32,
        search: Option<String>,
    ) -> Result<Vec<UserModel>>;
    async fn count_users(&self, search: Option<String>) -> Result<i64>;
    async fn update_user_role(&self, id: Uuid, role: UserRole) -> Result<()>;
    async fn update_profile(
        &self,
        id: Uuid,
        first_name: &str,
        last_name: &str,
        patronymic: Option<&str>,
    ) -> Result<()>;
    async fn set_email_verified(&self, id: Uuid) -> Result<()>;
    async fn get_user_predefined_attributes(&self, email: String) -> Result<Attributes>;
    async fn delete_user_predefined_attribute(&self, email: String) -> Result<()>;
}

#[impl_unimplemented(DummyRepository)]
#[async_trait]
pub trait AccountCacheRepository {
    fn user_key(id: Uuid) -> String
    where
        Self: Sized;
    async fn get_user_by_id(&self, id: Uuid) -> Result<Option<UserModel>>;
    async fn store_user(&self, user: &UserModel) -> Result<()>;
    async fn update_attributes(&self, id: Uuid, attributes: Attributes) -> Result<()>;
    async fn invalidate_user(&self, id: Uuid) -> Result<()>;
}

#[impl_unimplemented(DummyRepository)]
#[async_trait]
pub trait EmailVerificationCacheRepository {
    async fn store_verification(&self, token: &str, user_id: Uuid, ttl_secs: u64) -> Result<()>;
    async fn take_verification(&self, token: &str) -> Result<Option<Uuid>>;
}

#[impl_unimplemented(DummyRepository)]
#[async_trait]
pub trait PasswordResetCacheRepository {
    async fn store_reset(&self, token: &str, user_id: Uuid, ttl_secs: u64) -> Result<()>;
    async fn take_reset(&self, token: &str) -> Result<Option<Uuid>>;
}
