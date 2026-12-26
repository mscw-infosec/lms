use async_trait::async_trait;
use uuid::Uuid;

use crate::{
    domain::{
        account::model::UserRole,
        oauth::{
            model::{ExistingAccount, OAuth, OAuthUser},
            repository::OAuthRepository,
        },
    },
    errors::LMSError,
    infrastructure::db::postgres::RepositoryPostgres,
};

// FIX: this is awful implementation, fix it later

#[async_trait]
impl OAuthRepository for RepositoryPostgres {
    async fn find_by_email(&self, email: &str) -> Result<Option<ExistingAccount>, LMSError> {
        // Registration lowercases emails while providers may not, so compare
        // case-insensitively, preferring an exact match.
        let account = sqlx::query_as!(
            ExistingAccount,
            r#"
                SELECT id, email_verified FROM users
                WHERE LOWER(email) = LOWER($1)
                ORDER BY (email = $1) DESC, email_verified DESC, created_at
                LIMIT 1
            "#,
            email
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(account)
    }

    async fn create_user_with_provider(&self, user: &OAuthUser) -> Result<(), LMSError> {
        // FIX: this especially
        let mut tx = self.pool.begin().await?;

        sqlx::query!(
            r#"
                INSERT INTO users(id, username, email, role, email_verified)
                VALUES ($1, $2, $3, $4, TRUE)
            "#,
            user.id,
            user.username,
            user.email,
            user.role as UserRole,
        )
        .execute(tx.as_mut())
        .await?;

        sqlx::query!(
            r#"
                INSERT INTO auth_credentials(user_id, provider, provider_user_id)
                VALUES ($1, $2, $3)
            "#,
            user.id,
            user.provider.to_string(),
            user.provider_user_id
        )
        .execute(tx.as_mut())
        .await?;

        tx.commit().await?;

        Ok(())
    }

    async fn add_provider(&self, id: Uuid, provider: OAuth) -> Result<(), LMSError> {
        sqlx::query!(
            r#"
                INSERT INTO auth_credentials(user_id, provider, provider_user_id)
                VALUES ($1, $2, $3)
                ON CONFLICT
                DO NOTHING
            "#,
            id,
            provider.provider.to_string(),
            provider.client_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn claim_unverified(&self, user_id: Uuid) -> Result<(), LMSError> {
        let mut tx = self.pool.begin().await?;

        sqlx::query!(
            r#"
                DELETE FROM auth_credentials
                WHERE user_id = $1 AND provider = 'basic'
            "#,
            user_id
        )
        .execute(tx.as_mut())
        .await?;

        sqlx::query!(
            r#"
                UPDATE users
                SET email_verified = TRUE
                WHERE id = $1
            "#,
            user_id
        )
        .execute(tx.as_mut())
        .await?;

        tx.commit().await?;

        Ok(())
    }
}
