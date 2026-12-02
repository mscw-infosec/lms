use chrono::{DateTime, Utc};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
pub struct ContestProblems {
    pub problems: Vec<ContestProblem>,
}

#[derive(Deserialize)]
pub struct ContestProblem {
    pub alias: String,
    pub name: String,
}

#[derive(Deserialize)]
pub struct ContestParticipant {
    pub id: i64,
    pub login: String,
}

#[derive(Deserialize)]
pub struct ParticipantStats {
    #[serde(default)]
    pub runs: Vec<RunReport>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RunReport {
    pub problem_alias: String,
    pub submission_time: String,
    pub verdict: String,
}

/// Time window an accepted submission must fall into to count.
/// `None` bounds are open.
#[derive(Clone, Copy, Default)]
pub struct SolveWindow {
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

/// Internal Yandex Contest user from the pool, handed out to LMS users.
#[derive(Clone, Debug)]
pub struct ContestAccount {
    pub login: String,
    pub password: String,
}

/// A pool entry as seen by an administrator.
#[derive(Clone, Debug)]
pub struct ContestAccountRow {
    pub login: String,
    pub password: String,
    pub user_id: Option<Uuid>,
    pub assigned_at: Option<DateTime<Utc>>,
    pub user_email: Option<String>,
    pub user_username: Option<String>,
    pub user_first_name: Option<String>,
    pub user_last_name: Option<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ContestAccountsStats {
    pub total: i64,
    pub free: i64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ContestAccountsImport {
    pub inserted: i64,
    pub updated: i64,
}
