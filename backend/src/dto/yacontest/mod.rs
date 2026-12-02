use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

use crate::domain::yacontest::model::{ContestAccount, ContestAccountRow};
use crate::domain::yacontest::service::YACONTEST_INTERNAL_URL;

/// Credentials of the internal Yandex Contest user assigned to the caller.
#[derive(Serialize, Deserialize, ToSchema)]
pub struct YaContestAccountDTO {
    pub login: String,
    pub password: String,
    /// Where to sign in with these credentials
    pub login_url: String,
}

impl From<ContestAccount> for YaContestAccountDTO {
    fn from(value: ContestAccount) -> Self {
        Self {
            login: value.login,
            password: value.password,
            login_url: YACONTEST_INTERNAL_URL.to_string(),
        }
    }
}

/// Paginated + searchable pool listing query.
#[derive(Serialize, Deserialize, ToSchema, Validate)]
pub struct YaContestAccountsQuery {
    #[serde(default = "default_page_limit")]
    #[validate(range(min = 1, max = 500))]
    pub limit: i64,
    #[serde(default)]
    #[validate(range(min = 0))]
    pub offset: i64,
    /// `true` - only assigned accounts, `false` - only free ones, absent - all
    #[serde(default)]
    pub assigned: Option<bool>,
    /// Case-insensitive substring match on login, user email, username or name
    #[serde(default)]
    pub search: Option<String>,
}

fn default_page_limit() -> i64 {
    50
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct YaContestAccountAdminDTO {
    pub login: String,
    pub password: String,
    pub user_id: Option<Uuid>,
    pub user_email: Option<String>,
    /// Full name of the assigned user, or their username if the name is not set
    pub user_name: Option<String>,
    pub assigned_at: Option<DateTime<Utc>>,
}

impl From<ContestAccountRow> for YaContestAccountAdminDTO {
    fn from(value: ContestAccountRow) -> Self {
        let full_name = [value.user_first_name, value.user_last_name]
            .into_iter()
            .flatten()
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let user_name = if full_name.is_empty() {
            value.user_username
        } else {
            Some(full_name)
        };
        Self {
            login: value.login,
            password: value.password,
            user_id: value.user_id,
            user_email: value.user_email,
            user_name,
            assigned_at: value.assigned_at,
        }
    }
}

/// A page of the pool. `total` and `free` describe the whole pool,
/// `matched` is the number of accounts matching the filters (for pagination).
#[derive(Serialize, Deserialize, ToSchema)]
pub struct YaContestAccountsPageDTO {
    pub total: i64,
    pub free: i64,
    pub matched: i64,
    pub items: Vec<YaContestAccountAdminDTO>,
}

#[derive(Serialize, Deserialize, ToSchema, Validate)]
pub struct ImportYaContestAccountsRequestDTO {
    /// Raw content of the logins/passwords file exported from Yandex Contest
    #[validate(length(min = 1, message = "The file is empty"))]
    pub content: String,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct ImportYaContestAccountsResponseDTO {
    pub imported: i64,
    pub updated: i64,
    pub total: i64,
    pub free: i64,
}

#[derive(Serialize, Deserialize, ToSchema, Validate)]
pub struct AssignYaContestAccountRequestDTO {
    pub user_id: Uuid,
}
