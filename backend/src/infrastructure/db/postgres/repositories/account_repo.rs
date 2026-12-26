use async_trait::async_trait;
use std::collections::HashMap;
use uuid::Uuid;

use crate::domain::task::model::{TaskConfig, TaskConfigStruct};
use crate::{
    domain::account::{
        model::{Attributes, UserModel, UserRole},
        repository::AccountRepository,
    },
    errors::{LMSError, Result},
    infrastructure::db::postgres::RepositoryPostgres,
};

#[async_trait]
impl AccountRepository for RepositoryPostgres {
    async fn get_user_by_id(&self, id: Uuid) -> Result<Option<UserModel>> {
        let mut tx = self.pool.begin().await?;

        let attributes = sqlx::query!(
            r#"
                SELECT key, value
                FROM attributes
                WHERE user_id = $1
            "#,
            id
        )
        .fetch_all(tx.as_mut())
        .await
        .map(|x| {
            x.into_iter()
                .map(|row| (row.key, row.value))
                .collect::<HashMap<String, String>>()
        })?;

        let user = sqlx::query!(
            r#"
                SELECT u.id, u.username, u.email, u.created_at,
                       u.first_name, u.last_name, u.patronymic, u.email_verified,
                       u.role as "role: UserRole", ac.password_hash as password
                FROM users u
                LEFT JOIN auth_credentials ac ON ac.user_id = u.id
                WHERE u.id = $1
            "#,
            id
        )
        .fetch_optional(tx.as_mut())
        .await?
        .map(|x| UserModel {
            id: x.id,
            username: x.username,
            email: x.email,
            role: x.role,
            first_name: x.first_name,
            last_name: x.last_name,
            patronymic: x.patronymic,
            email_verified: x.email_verified,
            password: x.password,
            attributes,
            created_at: x.created_at,
        });

        Ok(user)
    }

    async fn get_user_by_email(&self, email: String) -> Result<Option<UserModel>> {
        let mut tx = self.pool.begin().await?;

        let user = sqlx::query!(
            r#"
                SELECT u.id, u.username, u.email, u.created_at,
                       u.first_name, u.last_name, u.patronymic, u.email_verified,
                       u.role as "role: UserRole", ac.password_hash as password
                FROM users u
                LEFT JOIN auth_credentials ac ON ac.user_id = u.id
                WHERE u.email = $1
            "#,
            email
        )
        .fetch_optional(tx.as_mut())
        .await?
        .map(|x| UserModel {
            id: x.id,
            username: x.username,
            email: x.email,
            role: x.role,
            first_name: x.first_name,
            last_name: x.last_name,
            patronymic: x.patronymic,
            email_verified: x.email_verified,
            password: x.password,
            attributes: Attributes::default(),
            created_at: x.created_at,
        });

        if let Some(mut new_user) = user {
            let attributes = sqlx::query!(
                r#"
                SELECT key, value
                FROM attributes
                WHERE user_id = $1
            "#,
                new_user.id
            )
            .fetch_all(tx.as_mut())
            .await
            .map(|x| {
                x.into_iter()
                    .map(|row| (row.key, row.value))
                    .collect::<HashMap<String, String>>()
            })?;
            new_user.attributes = attributes;
            return Ok(Some(new_user));
        }
        Ok(None)
    }

    async fn upsert_attributes(&self, id: Uuid, attributes: Attributes) -> Result<Attributes> {
        let (keys, values): (Vec<String>, Vec<String>) = attributes.into_iter().unzip();

        let _ = sqlx::query!(
            r#"
                INSERT INTO attributes (user_id, key, value)
                SELECT $1, key, value
                FROM UNNEST($2::text[], $3::text[]) AS x(key, value)
                ON CONFLICT (user_id, key) DO UPDATE SET value = EXCLUDED.value
            "#,
            id,
            &keys,
            &values
        )
        .execute(&self.pool)
        .await
        .map_err(|err| match err {
            sqlx::Error::Database(e) if e.is_foreign_key_violation() => {
                LMSError::NotFound("No user was found with that id.".to_string())
            }
            _ => LMSError::DatabaseError(err),
        })?;

        let attributes = sqlx::query!(
            r#"
                SELECT key, value
                FROM attributes
                WHERE user_id = $1
            "#,
            id
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| (row.key, row.value))
        .collect::<HashMap<String, String>>();

        Ok(attributes)
    }

    async fn delete_attribute(&self, id: Uuid, key: &str) -> Result<bool> {
        let result = sqlx::query!(
            r#"
                DELETE FROM attributes
                WHERE user_id = $1 AND key = $2
            "#,
            id,
            key
        )
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    async fn get_user_active_ctfd_tasks(&self, user_id: Uuid) -> Result<Vec<usize>> {
        let tasks = sqlx::query_as!(
            TaskConfigStruct,
            r#"
                SELECT t.configuration
                FROM attempts a
                LEFT JOIN exam_entities et ON et.exam_id = a.exam_id
                LEFT JOIN exams e ON e.id = a.exam_id
                LEFT JOIN tasks t ON t.id = et.task_id
                WHERE
                    a.user_id = $1 AND a.ends_at > NOW() AND
                    t.task_type = 'ctfd'
            "#,
            user_id
        )
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(|task_config| match task_config.configuration {
            TaskConfig::CTFd { task_id } => task_id,
            _ => unreachable!(),
        })
        .collect::<Vec<usize>>();

        Ok(tasks)
    }

    async fn list_users(
        &self,
        limit: i32,
        offset: i32,
        search: Option<String>,
    ) -> Result<Vec<UserModel>> {
        let mut tx = self.pool.begin().await?;

        let mut users = sqlx::query!(
            r#"
                SELECT u.id, u.username, u.email, u.created_at,
                       u.first_name, u.last_name, u.patronymic, u.email_verified,
                       u.role as "role: UserRole",
                       (SELECT ac.password_hash
                        FROM auth_credentials ac
                        WHERE ac.user_id = u.id AND ac.provider = 'basic'
                        LIMIT 1) as password
                FROM users u
                WHERE $3::text IS NULL
                   OR u.username ILIKE '%' || $3 || '%'
                   OR u.email ILIKE '%' || $3 || '%'
                ORDER BY u.created_at DESC
                LIMIT $1 OFFSET $2
            "#,
            i64::from(limit),
            i64::from(offset),
            search
        )
        .fetch_all(tx.as_mut())
        .await?
        .into_iter()
        .map(|x| UserModel {
            id: x.id,
            username: x.username,
            email: x.email,
            role: x.role,
            first_name: x.first_name,
            last_name: x.last_name,
            patronymic: x.patronymic,
            email_verified: x.email_verified,
            password: x.password,
            attributes: Attributes::default(),
            created_at: x.created_at,
        })
        .collect::<Vec<UserModel>>();

        let ids: Vec<Uuid> = users.iter().map(|u| u.id).collect();
        if !ids.is_empty() {
            let rows = sqlx::query!(
                r#"
                    SELECT user_id, key, value
                    FROM attributes
                    WHERE user_id = ANY($1)
                "#,
                &ids
            )
            .fetch_all(tx.as_mut())
            .await?;

            let mut attr_map: HashMap<Uuid, HashMap<String, String>> = HashMap::new();
            for row in rows {
                if let Some(uid) = row.user_id {
                    attr_map.entry(uid).or_default().insert(row.key, row.value);
                }
            }

            for user in &mut users {
                if let Some(attrs) = attr_map.remove(&user.id) {
                    user.attributes = attrs;
                }
            }
        }

        tx.commit().await?;
        Ok(users)
    }

    async fn count_users(&self, search: Option<String>) -> Result<i64> {
        let count = sqlx::query_scalar!(
            r#"
                SELECT COUNT(*) AS "count!"
                FROM users u
                WHERE $1::text IS NULL
                   OR u.username ILIKE '%' || $1 || '%'
                   OR u.email ILIKE '%' || $1 || '%'
            "#,
            search
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(count)
    }

    async fn update_user_role(&self, id: Uuid, role: UserRole) -> Result<()> {
        let result = sqlx::query!(
            r#"
                UPDATE users
                SET role = $1
                WHERE id = $2
            "#,
            role as UserRole,
            id
        )
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Err(LMSError::NotFound(
                "No user was found with that id.".to_string(),
            ));
        }

        Ok(())
    }

    async fn update_profile(
        &self,
        id: Uuid,
        first_name: &str,
        last_name: &str,
        patronymic: Option<&str>,
    ) -> Result<()> {
        let result = sqlx::query!(
            r#"
                UPDATE users
                SET first_name = $2,
                    last_name  = $3,
                    patronymic = $4
                WHERE id = $1
            "#,
            id,
            first_name,
            last_name,
            patronymic,
        )
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Err(LMSError::NotFound(
                "No user was found with that id.".to_string(),
            ));
        }

        Ok(())
    }

    async fn set_email_verified(&self, id: Uuid) -> Result<()> {
        let result = sqlx::query!(
            r#"
                UPDATE users
                SET email_verified = TRUE
                WHERE id = $1
            "#,
            id,
        )
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Err(LMSError::NotFound(
                "No user was found with that id.".to_string(),
            ));
        }

        Ok(())
    }

    async fn get_user_predefined_attributes(&self, email: String) -> Result<Attributes> {
        let attributes = sqlx::query!(
            r#"
                SELECT key, value
                FROM predefined_attributes
                WHERE email = $1
            "#,
            email
        )
        .fetch_all(&self.pool)
        .await
        .map(|x| {
            x.into_iter()
                .map(|row| (row.key, row.value))
                .collect::<HashMap<String, String>>()
        })?;
        Ok(attributes)
    }

    async fn delete_user_predefined_attribute(&self, email: String) -> Result<()> {
        let _ = sqlx::query!(
            r#"
                DELETE FROM predefined_attributes
                WHERE email = $1
            "#,
            email
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
