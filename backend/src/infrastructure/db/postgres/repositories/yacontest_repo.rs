use async_trait::async_trait;
use uuid::Uuid;

use crate::{
    domain::yacontest::{
        model::{ContestAccount, ContestAccountRow, ContestAccountsImport, ContestAccountsStats},
        repository::YaContestRepository,
    },
    errors::{LMSError, Result},
    infrastructure::db::postgres::RepositoryPostgres,
};

#[async_trait]
impl YaContestRepository for RepositoryPostgres {
    async fn get_account(&self, user_id: Uuid) -> Result<Option<ContestAccount>> {
        let account = sqlx::query_as!(
            ContestAccount,
            r#"
                SELECT login, password
                FROM yacontest_accounts
                WHERE user_id = $1
            "#,
            user_id
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(account)
    }

    async fn assign_free_account(&self, user_id: Uuid) -> Result<Option<ContestAccount>> {
        if let Some(account) = self.get_account(user_id).await? {
            return Ok(Some(account));
        }

        let assigned = sqlx::query_as!(
            ContestAccount,
            r#"
                UPDATE yacontest_accounts
                SET user_id = $1, assigned_at = now()
                WHERE user_id IS NULL
                  AND login = (
                    SELECT login
                    FROM yacontest_accounts
                    WHERE user_id IS NULL
                    ORDER BY created_at, length(login), login
                    FOR UPDATE SKIP LOCKED
                    LIMIT 1
                  )
                RETURNING login, password
            "#,
            user_id
        )
        .fetch_optional(&self.pool)
        .await;

        match assigned {
            Ok(Some(account)) => Ok(Some(account)),
            // a concurrent request of the same user may have won the race
            Ok(None) => self.get_account(user_id).await,
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                self.get_account(user_id).await
            }
            Err(err) => Err(err.into()),
        }
    }

    async fn import_accounts(
        &self,
        accounts: &[(String, String)],
    ) -> Result<ContestAccountsImport> {
        let (logins, passwords): (Vec<String>, Vec<String>) = accounts.iter().cloned().unzip();

        let inserted_flags = sqlx::query_scalar!(
            r#"
                INSERT INTO yacontest_accounts(login, password)
                SELECT * FROM UNNEST($1::text[], $2::text[])
                ON CONFLICT (login) DO UPDATE
                SET password = EXCLUDED.password
                WHERE yacontest_accounts.password IS DISTINCT FROM EXCLUDED.password
                RETURNING (xmax = 0) AS "inserted!"
            "#,
            &logins,
            &passwords
        )
        .fetch_all(&self.pool)
        .await?;

        let inserted = inserted_flags.iter().filter(|inserted| **inserted).count();
        let updated = inserted_flags.len() - inserted;

        Ok(ContestAccountsImport {
            inserted: i64::try_from(inserted).unwrap_or(i64::MAX),
            updated: i64::try_from(updated).unwrap_or(i64::MAX),
        })
    }

    async fn list_accounts(
        &self,
        limit: i64,
        offset: i64,
        only_assigned: Option<bool>,
        search: Option<String>,
    ) -> Result<(Vec<ContestAccountRow>, i64)> {
        let rows = sqlx::query_as!(
            ContestAccountRow,
            r#"
                SELECT a.login,
                       a.password,
                       a.user_id,
                       a.assigned_at,
                       u.email AS "user_email?",
                       u.username AS "user_username?",
                       u.first_name AS "user_first_name?",
                       u.last_name AS "user_last_name?"
                FROM yacontest_accounts a
                LEFT JOIN users u ON u.id = a.user_id
                WHERE ($3::bool IS NULL OR (a.user_id IS NOT NULL) = $3)
                  AND ($4::text IS NULL
                    OR a.login ILIKE '%' || $4 || '%'
                    OR u.email ILIKE '%' || $4 || '%'
                    OR u.username ILIKE '%' || $4 || '%'
                    OR concat_ws(' ', u.first_name, u.last_name) ILIKE '%' || $4 || '%'
                    OR concat_ws(' ', u.last_name, u.first_name) ILIKE '%' || $4 || '%')
                ORDER BY a.created_at, length(a.login), a.login
                LIMIT $1 OFFSET $2
            "#,
            limit,
            offset,
            only_assigned,
            search
        )
        .fetch_all(&self.pool)
        .await?;

        let matched = sqlx::query_scalar!(
            r#"
                SELECT COUNT(*) AS "count!"
                FROM yacontest_accounts a
                LEFT JOIN users u ON u.id = a.user_id
                WHERE ($1::bool IS NULL OR (a.user_id IS NOT NULL) = $1)
                  AND ($2::text IS NULL
                    OR a.login ILIKE '%' || $2 || '%'
                    OR u.email ILIKE '%' || $2 || '%'
                    OR u.username ILIKE '%' || $2 || '%'
                    OR concat_ws(' ', u.first_name, u.last_name) ILIKE '%' || $2 || '%'
                    OR concat_ws(' ', u.last_name, u.first_name) ILIKE '%' || $2 || '%')
            "#,
            only_assigned,
            search
        )
        .fetch_one(&self.pool)
        .await?;

        Ok((rows, matched))
    }

    async fn accounts_stats(&self) -> Result<ContestAccountsStats> {
        let stats = sqlx::query_as!(
            ContestAccountsStats,
            r#"
                SELECT COUNT(*) AS "total!",
                       COUNT(*) FILTER (WHERE user_id IS NULL) AS "free!"
                FROM yacontest_accounts
            "#
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(stats)
    }

    async fn unassign_account(&self, login: &str) -> Result<()> {
        let result = sqlx::query!(
            r#"
                UPDATE yacontest_accounts
                SET user_id = NULL, assigned_at = NULL
                WHERE login = $1
            "#,
            login
        )
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Err(LMSError::NotFound(
                "Yandex Contest account not found".to_string(),
            ));
        }
        Ok(())
    }

    async fn assign_account(&self, login: &str, user_id: Uuid) -> Result<()> {
        let mut tx = self.pool.begin().await?;

        let current = sqlx::query_scalar!(
            r#"
                SELECT user_id
                FROM yacontest_accounts
                WHERE login = $1
                FOR UPDATE
            "#,
            login
        )
        .fetch_optional(tx.as_mut())
        .await?
        .ok_or_else(|| LMSError::NotFound("Yandex Contest account not found".to_string()))?;

        match current {
            Some(owner) if owner == user_id => return Ok(()),
            Some(_) => {
                return Err(LMSError::Conflict(
                    "This Yandex Contest account is already assigned to another user".to_string(),
                ));
            }
            None => {}
        }

        let user_exists = sqlx::query_scalar!(
            r#"SELECT EXISTS(SELECT 1 FROM users WHERE id = $1) AS "exists!""#,
            user_id
        )
        .fetch_one(tx.as_mut())
        .await?;
        if !user_exists {
            return Err(LMSError::NotFound("User not found".to_string()));
        }

        let existing = sqlx::query_scalar!(
            r#"SELECT login FROM yacontest_accounts WHERE user_id = $1"#,
            user_id
        )
        .fetch_optional(tx.as_mut())
        .await?;
        if let Some(existing) = existing {
            return Err(LMSError::Conflict(format!(
                "The user already has Yandex Contest account {existing}"
            )));
        }

        sqlx::query!(
            r#"
                UPDATE yacontest_accounts
                SET user_id = $2, assigned_at = now()
                WHERE login = $1
            "#,
            login,
            user_id
        )
        .execute(tx.as_mut())
        .await
        .map_err(|err| match err {
            sqlx::Error::Database(e) if e.is_unique_violation() => {
                LMSError::Conflict("The user already has a Yandex Contest account".to_string())
            }
            sqlx::Error::Database(e) if e.is_foreign_key_violation() => {
                LMSError::NotFound("User not found".to_string())
            }
            _ => LMSError::DatabaseError(err),
        })?;

        tx.commit().await?;
        Ok(())
    }
}
