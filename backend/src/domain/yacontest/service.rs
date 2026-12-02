use crate::domain::yacontest::model::{
    ContestAccount, ContestAccountRow, ContestAccountsImport, ContestAccountsStats,
    ContestParticipant, ContestProblem, ContestProblems, ParticipantStats, RunReport, SolveWindow,
};
use crate::domain::yacontest::repository::YaContestRepository;
use crate::errors::{LMSError, Result};
use crate::repo;
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use reqwest::StatusCode;
use reqwest::header::AUTHORIZATION;
use serde::de::DeserializeOwned;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tracing::{error, warn};
use uuid::Uuid;

pub const YACONTEST_API_URL: &str = "https://api.contest.yandex.net/api/public/v2";
/// Where internal Yandex Contest users sign in.
pub const YACONTEST_INTERNAL_URL: &str = "https://int.contest.yandex.ru";
const ACCEPTED_VERDICT: &str = "OK";

#[derive(Clone)]
pub struct YaContestService {
    repo: repo!(YaContestRepository),
    http_client: reqwest::Client,
    token: String,
    tz: Tz,
}

impl YaContestService {
    pub fn new(
        repo: repo!(YaContestRepository),
        http_client: reqwest::Client,
        token: String,
        tz: Tz,
    ) -> Self {
        Self {
            repo,
            http_client,
            token,
            tz,
        }
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        context: &str,
    ) -> Result<T> {
        let response = self
            .http_client
            .get(format!("{YACONTEST_API_URL}{path}"))
            .query(query)
            .header(AUTHORIZATION, format!("OAuth {}", self.token))
            .send()
            .await
            .map_err(|err| {
                warn!("Failed to send request to Yandex Contest ({context}): {err:?}");
                LMSError::ServerError("Yandex Contest is unavailable".to_string())
            })?;

        match response.status() {
            status if status.is_success() => response.json::<T>().await.map_err(|err| {
                warn!("Failed to deserialize Yandex Contest response ({context}): {err:?}");
                LMSError::ServerError("Unexpected response from Yandex Contest".to_string())
            }),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                error!(
                    "Yandex Contest rejected the token ({context}): {}",
                    response.status()
                );
                Err(LMSError::ServerError(
                    "Yandex Contest token is invalid or has no access to this contest".to_string(),
                ))
            }
            StatusCode::NOT_FOUND => Err(LMSError::NotFound(
                "Contest or participant not found in Yandex Contest".to_string(),
            )),
            status => {
                warn!("Yandex Contest returned {status} ({context})");
                Err(LMSError::ServerError(format!(
                    "Yandex Contest returned {status}"
                )))
            }
        }
    }

    pub async fn get_problems(&self, contest_id: u64) -> Result<Vec<ContestProblem>> {
        let problems = self
            .get::<ContestProblems>(
                &format!("/contests/{contest_id}/problems"),
                &[],
                "contest problems",
            )
            .await?;
        Ok(problems.problems)
    }

    pub async fn get_problem(&self, contest_id: u64, alias: &str) -> Result<ContestProblem> {
        self.get_problems(contest_id)
            .await?
            .into_iter()
            .find(|p| p.alias == alias)
            .ok_or_else(|| {
                LMSError::NotFound(format!(
                    "Problem `{alias}` not found in Yandex Contest {contest_id}"
                ))
            })
    }

    /// Login of the internal Yandex Contest user handed out to the LMS user.
    /// Solve checks never hand out accounts themselves.
    async fn get_contest_login(&self, user_id: Uuid) -> Result<String> {
        self.repo
            .get_account(user_id)
            .await?
            .map(|account| account.login)
            .ok_or_else(|| {
                LMSError::ShitHappened(
                    "Get your Yandex Contest account on the task page first".to_string(),
                )
            })
    }

    pub async fn has_account(&self, user_id: Uuid) -> Result<bool> {
        Ok(self.repo.get_account(user_id).await?.is_some())
    }

    pub async fn get_or_assign_account(&self, user_id: Uuid) -> Result<ContestAccount> {
        self.repo
            .assign_free_account(user_id)
            .await?
            .ok_or_else(|| {
                LMSError::NotFound(
                    "No free Yandex Contest accounts left, ask an administrator".to_string(),
                )
            })
    }

    pub async fn import_accounts(&self, content: &str) -> Result<ContestAccountsImport> {
        let accounts = parse_accounts_file(content)?;
        if accounts.is_empty() {
            return Err(LMSError::ShitHappened(
                "The file contains no accounts".to_string(),
            ));
        }
        self.repo.import_accounts(&accounts).await
    }

    pub async fn list_accounts(
        &self,
        limit: i64,
        offset: i64,
        only_assigned: Option<bool>,
        search: Option<String>,
    ) -> Result<(Vec<ContestAccountRow>, i64)> {
        let search = search
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.repo
            .list_accounts(limit, offset, only_assigned, search)
            .await
    }

    pub async fn accounts_stats(&self) -> Result<ContestAccountsStats> {
        self.repo.accounts_stats().await
    }

    pub async fn assign_account(&self, login: &str, user_id: Uuid) -> Result<()> {
        self.repo.assign_account(login, user_id).await
    }

    pub async fn unassign_account(&self, login: &str) -> Result<()> {
        self.repo.unassign_account(login).await
    }

    /// Participations of the user in the contest. The API filters by login
    /// substring, so only exact matches are kept.
    async fn participant_ids(&self, contest_id: u64, login: &str) -> Result<Vec<i64>> {
        let wanted = normalize_login(login);
        let participants = self
            .get::<Vec<ContestParticipant>>(
                &format!("/contests/{contest_id}/participants"),
                &[("login", login.to_string())],
                "contest participants",
            )
            .await?;
        Ok(participants
            .into_iter()
            .filter(|p| normalize_login(&p.login) == wanted)
            .map(|p| p.id)
            .collect())
    }

    /// Aliases of problems the user has an accepted submission for in the contest,
    /// limited to submissions made inside `window`.
    pub async fn solved_problems(
        &self,
        user_id: Uuid,
        contest_id: u64,
        window: SolveWindow,
    ) -> Result<HashSet<String>> {
        let login = self.get_contest_login(user_id).await?;
        let mut solved = HashSet::new();
        for participant_id in self.participant_ids(contest_id, &login).await? {
            let stats = self
                .get::<ParticipantStats>(
                    &format!("/contests/{contest_id}/participants/{participant_id}/stats"),
                    &[],
                    "participant stats",
                )
                .await?;
            solved.extend(
                stats
                    .runs
                    .into_iter()
                    .filter(|run| self.counts(run, window))
                    .map(|run| run.problem_alias),
            );
        }
        Ok(solved)
    }

    pub async fn is_solved(
        &self,
        user_id: Uuid,
        contest_id: u64,
        alias: &str,
        window: SolveWindow,
    ) -> Result<bool> {
        Ok(self
            .solved_problems(user_id, contest_id, window)
            .await?
            .contains(alias))
    }

    fn counts(&self, run: &RunReport, window: SolveWindow) -> bool {
        if !run.verdict.eq_ignore_ascii_case(ACCEPTED_VERDICT) {
            return false;
        }
        if window.from.is_none() && window.to.is_none() {
            return true;
        }
        let Some(time) = self.parse_time(&run.submission_time) else {
            warn!(
                "Unparsable Yandex Contest submission time `{}`",
                run.submission_time
            );
            return false;
        };
        window.from.is_none_or(|from| time >= from) && window.to.is_none_or(|to| time <= to)
    }

    /// Submission times come either with an offset or as local time of the
    /// token owner (configured via `YANDEX_CONTEST_TZ`).
    fn parse_time(&self, value: &str) -> Option<DateTime<Utc>> {
        let value = value.trim();
        if let Ok(time) = DateTime::parse_from_rfc3339(value) {
            return Some(time.with_timezone(&Utc));
        }
        for format in ["%Y-%m-%dT%H:%M:%S%.f%z", "%Y-%m-%d %H:%M:%S%.f%z"] {
            if let Ok(time) = DateTime::parse_from_str(value, format) {
                return Some(time.with_timezone(&Utc));
            }
        }
        for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
            if let Ok(naive) = NaiveDateTime::parse_from_str(value, format) {
                return self
                    .tz
                    .from_local_datetime(&naive)
                    .earliest()
                    .map(|time| time.with_timezone(&Utc));
            }
        }
        None
    }
}

/// Parses the logins/passwords file exported by Yandex Contest. Each line holds
/// a login and a password separated by a tab, `;`, `,` or spaces; a header line
/// is skipped. Later duplicates of a login win.
pub fn parse_accounts_file(content: &str) -> Result<Vec<(String, String)>> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut accounts: Vec<(String, String)> = Vec::new();
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut malformed = Vec::new();

    for (index, line) in content.lines().enumerate() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        let separators: &[char] = if line.contains('\t') {
            &['\t']
        } else if line.contains(';') {
            &[';']
        } else if line.contains(',') {
            &[',']
        } else {
            &[' ']
        };
        let mut fields = line
            .split(separators)
            .map(|field| unquote(field.trim()))
            .filter(|field| !field.is_empty());
        let (Some(login), Some(password)) = (fields.next(), fields.next()) else {
            malformed.push(index + 1);
            continue;
        };
        if login.eq_ignore_ascii_case("login") || login.to_lowercase() == "логин" {
            continue;
        }
        if login.chars().any(char::is_whitespace) {
            malformed.push(index + 1);
            continue;
        }
        let account = (login.to_string(), password.to_string());
        if let Some(&position) = positions.get(login) {
            accounts[position] = account;
        } else {
            positions.insert(login.to_string(), accounts.len());
            accounts.push(account);
        }
    }

    if !malformed.is_empty() {
        let lines = malformed
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        return Err(LMSError::ShitHappened(format!(
            "Malformed lines in the accounts file (expected `login password`): {lines}"
        )));
    }
    Ok(accounts)
}

fn unquote(field: &str) -> &str {
    for quote in ['"', '\''] {
        if field.len() >= 2 && field.starts_with(quote) && field.ends_with(quote) {
            return field[1..field.len() - 1].trim();
        }
    }
    field
}

/// Yandex treats `.` and `-` in logins as the same character, case-insensitively.
fn normalize_login(login: &str) -> String {
    login.trim().to_lowercase().replace('.', "-")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gen_openapi::DummyRepository;

    fn service() -> YaContestService {
        YaContestService::new(
            Arc::new(DummyRepository),
            reqwest::Client::new(),
            String::new(),
            chrono_tz::Europe::Moscow,
        )
    }

    fn run(time: &str, verdict: &str) -> RunReport {
        RunReport {
            problem_alias: "A".to_string(),
            submission_time: time.to_string(),
            verdict: verdict.to_string(),
        }
    }

    #[test]
    fn parses_times() {
        let s = service();
        let expected = Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).single();
        assert_eq!(s.parse_time("2026-12-01T12:00:00+03:00"), expected);
        assert_eq!(s.parse_time("2026-12-01T09:00:00Z"), expected);
        assert_eq!(s.parse_time("2026-12-01T12:00:00.000+0300"), expected);
        assert_eq!(s.parse_time("2026-12-01T12:00:00"), expected);
        assert_eq!(s.parse_time("2026-12-01 12:00:00.000"), expected);
        assert_eq!(s.parse_time("garbage"), None);
    }

    struct LoginRepo(String);

    #[async_trait::async_trait]
    impl YaContestRepository for LoginRepo {
        async fn get_account(&self, _: Uuid) -> Result<Option<ContestAccount>> {
            Ok(Some(ContestAccount {
                login: self.0.clone(),
                password: String::new(),
            }))
        }

        async fn assign_free_account(&self, user_id: Uuid) -> Result<Option<ContestAccount>> {
            self.get_account(user_id).await
        }

        async fn import_accounts(&self, _: &[(String, String)]) -> Result<ContestAccountsImport> {
            unimplemented!()
        }

        async fn list_accounts(
            &self,
            _: i64,
            _: i64,
            _: Option<bool>,
            _: Option<String>,
        ) -> Result<(Vec<ContestAccountRow>, i64)> {
            unimplemented!()
        }

        async fn accounts_stats(&self) -> Result<ContestAccountsStats> {
            unimplemented!()
        }

        async fn unassign_account(&self, _: &str) -> Result<()> {
            unimplemented!()
        }

        async fn assign_account(&self, _: &str, _: Uuid) -> Result<()> {
            unimplemented!()
        }
    }

    /// Runs against the real API:
    /// `YC_TOKEN=.. YC_CONTEST=.. YC_LOGIN=.. cargo test yacontest -- --ignored`
    #[tokio::test]
    #[ignore = "needs a real Yandex Contest token"]
    async fn live_api() {
        let (Ok(token), Ok(contest), Ok(login)) = (
            std::env::var("YC_TOKEN"),
            std::env::var("YC_CONTEST"),
            std::env::var("YC_LOGIN"),
        ) else {
            return;
        };
        let contest: u64 = contest.parse().expect("YC_CONTEST must be a number");
        let s = YaContestService::new(
            Arc::new(LoginRepo(login)),
            reqwest::Client::new(),
            token,
            chrono_tz::Europe::Moscow,
        );
        let problems = s.get_problems(contest).await.expect("problems");
        assert!(!problems.is_empty());
        println!(
            "problems: {:?}",
            problems
                .iter()
                .map(|p| (&p.alias, &p.name))
                .collect::<Vec<_>>()
        );
        let solved = s
            .solved_problems(Uuid::nil(), contest, SolveWindow::default())
            .await
            .expect("solved");
        println!("solved: {solved:?}");
        assert!(s.get_problem(contest, "no-such-alias").await.is_err());
    }

    #[test]
    fn logins() {
        assert_eq!(
            normalize_login("Ivan.Petrov"),
            normalize_login("ivan-petrov")
        );
        assert_ne!(normalize_login("ivan"), normalize_login("ivan1"));
    }

    #[test]
    fn window_and_verdict() {
        let s = service();
        let window = SolveWindow {
            from: Utc.with_ymd_and_hms(2026, 12, 1, 8, 0, 0).single(),
            to: Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).single(),
        };
        assert!(s.counts(&run("2026-12-01T12:00:00", "OK"), window));
        assert!(!s.counts(&run("2026-12-01T12:00:00", "WA"), window));
        assert!(!s.counts(&run("2026-12-01T14:00:00", "OK"), window));
        assert!(s.counts(&run("2020-01-01T00:00:00", "OK"), SolveWindow::default()));
    }

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(l, p)| ((*l).to_string(), (*p).to_string()))
            .collect()
    }

    #[test]
    fn accounts_file_tab() {
        let parsed = parse_accounts_file("lms_1\tpass1\nlms_2\tpa ss2\n\n").expect("parsed");
        assert_eq!(parsed, pairs(&[("lms_1", "pass1"), ("lms_2", "pa ss2")]));
    }

    #[test]
    fn accounts_file_semicolon_with_header_and_bom() {
        let parsed =
            parse_accounts_file("\u{feff}Login;Password\r\nlms_1;p1\r\nlms_2;p2;extra\r\n")
                .expect("parsed");
        assert_eq!(parsed, pairs(&[("lms_1", "p1"), ("lms_2", "p2")]));
    }

    #[test]
    fn accounts_file_comma_quotes_and_russian_header() {
        let parsed = parse_accounts_file("\"логин\",\"пароль\"\n\"lms_1\", \"p1\"\n'lms_2','p2'")
            .expect("parsed");
        assert_eq!(parsed, pairs(&[("lms_1", "p1"), ("lms_2", "p2")]));
    }

    #[test]
    fn accounts_file_whitespace_and_dedupe() {
        let parsed = parse_accounts_file("lms_1   p1\nlms_2 p2\nlms_1 p3").expect("parsed");
        assert_eq!(parsed, pairs(&[("lms_1", "p3"), ("lms_2", "p2")]));
    }

    #[test]
    fn accounts_file_malformed() {
        let err = parse_accounts_file("lms_1 p1\nlonely\nlms_3 p3\n;\n").expect_err("malformed");
        assert!(err.to_string().ends_with(": 2, 4"), "{err}");
    }
}
