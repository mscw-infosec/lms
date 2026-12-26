use async_trait::async_trait;
use impl_unimplemented::impl_unimplemented;
use uuid::Uuid;

use crate::errors::LMSError;
use crate::gen_openapi::DummyRepository;

use super::model::{ExistingAccount, OAuth, OAuthUser};

#[impl_unimplemented(DummyRepository)]
#[async_trait]
pub trait OAuthRepository {
    async fn find_by_email(&self, email: &str) -> Result<Option<ExistingAccount>, LMSError>;
    async fn create_user_with_provider(&self, user: &OAuthUser) -> Result<(), LMSError>;
    async fn add_provider(&self, user_id: Uuid, provider: OAuth) -> Result<(), LMSError>;
    /// Hands an account with an unconfirmed email over to the proven owner of
    /// that email: drops its password and marks the email verified.
    async fn claim_unverified(&self, user_id: Uuid) -> Result<(), LMSError>;
}
