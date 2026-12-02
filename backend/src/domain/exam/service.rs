use crate::domain::account::model::UserRole;
use crate::domain::exam::model::{Exam, ExamEntity, ExamExtendedEntity, ExamType, TextEntity};
use crate::domain::exam::repository::ExamRepository;
use crate::domain::task::model::{
    CtfdMetadataResponse, CtfdUsersReponse, Task, TaskAnswer, TaskConfig, TaskType,
};
use crate::domain::task::service::CTFD_API_URL;
use crate::domain::topics::service::TopicService;
use crate::domain::yacontest::model::SolveWindow;
use crate::domain::yacontest::service::YaContestService;
use crate::dto::exam::{ExamAttempt, ScoringData, UpsertExamRequestDTO};
use crate::dto::task::TaskVerdict;
use crate::errors::{LMSError, Result};
use crate::repo;
use crate::utils::send_and_parse;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use chrono::Utc;
use sqlx::types::Json;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone)]
pub struct ExamService {
    repo: repo!(ExamRepository),
    http_client: reqwest::Client,
    ctfd_token: String,
    topic_service: TopicService,
    yacontest: YaContestService,
}

impl ExamService {
    pub fn new(
        repo: repo!(ExamRepository),
        http_client: reqwest::Client,
        ctfd_token: String,
        topic_service: TopicService,
        yacontest: YaContestService,
    ) -> Self {
        Self {
            repo,
            http_client,
            ctfd_token,
            topic_service,
            yacontest,
        }
    }

    pub async fn create_exam(&self, exam: UpsertExamRequestDTO) -> Result<Exam> {
        self.repo.create(exam).await
    }

    pub async fn get_exam(&self, exam_id: Uuid, user: Uuid, role: UserRole) -> Result<Exam> {
        let exam = self.repo.get(exam_id).await?;
        let _ = self
            .topic_service
            .get_topic_by_id(user, role, exam.topic_id)
            .await?; // need it to check for access
        Ok(exam)
    }

    pub async fn delete_exam(&self, exam_id: Uuid) -> Result<()> {
        self.repo.delete(exam_id).await
    }

    pub async fn update_exam(
        &self,
        exam_id: Uuid,
        exam_data: UpsertExamRequestDTO,
    ) -> Result<Exam> {
        self.repo.update(exam_id, exam_data).await
    }

    pub async fn get_entities(&self, exam_id: Uuid) -> Result<Vec<ExamExtendedEntity>> {
        self.repo.get_entities(exam_id).await
    }

    /// Whether the caller may see the exam's entities: staff always, students
    /// only during an active attempt or once results of an attempt are shown.
    pub async fn can_view_entities(
        &self,
        exam_id: Uuid,
        user: Uuid,
        role: UserRole,
    ) -> Result<bool> {
        if matches!(role, UserRole::Admin | UserRole::Teacher) {
            return Ok(true);
        }
        let attempts = self.get_user_attempts_in_exam(exam_id, user).await?;
        Ok(attempts.iter().any(|att| att.ends_at > Utc::now())
            || attempts.iter().any(|att| att.scoring_data.show_results))
    }

    pub async fn update_entities(&self, exam_id: Uuid, entities: Vec<ExamEntity>) -> Result<()> {
        if entities.iter().collect::<HashSet<_>>().len() != entities.len() {
            return Err(LMSError::Conflict(
                "You can use the same entity only once in an exam".to_string(),
            ));
        }
        self.repo.update_entities(exam_id, entities).await
    }

    pub async fn get_exam_attempts(
        &self,
        exam_id: Uuid,
        limit: i32,
        offset: i32,
        ungraded_first: bool,
    ) -> Result<Vec<ExamAttempt>> {
        let mut attempts = self.repo.get_exam_attempts(exam_id, limit, offset).await?;
        for attempt in &mut attempts {
            if attempt.ends_at <= Utc::now()
                && attempt.scoring_data.results.is_empty()
                && !attempt.answer_data.answers.is_empty()
            {
                let scoring = self.score_attempt(attempt.clone()).await?;
                attempt.scoring_data = Json(scoring);
            }
        }
        if ungraded_first {
            attempts.sort_by(|a, b| {
                b.scoring_data
                    .results
                    .iter()
                    .filter(|(_, task_verdict)| matches!(task_verdict, TaskVerdict::OnReview))
                    .count()
                    .cmp(
                        &a.scoring_data
                            .results
                            .iter()
                            .filter(|(_, task_verdict)| {
                                matches!(task_verdict, TaskVerdict::OnReview)
                            })
                            .count(),
                    )
            });
        }
        Ok(attempts)
    }

    /// Every attempt for an exam (unpaginated), scoring any whose window has
    /// closed but were never scored. Intended for reporting/export.
    pub async fn get_all_attempts_scored(&self, exam_id: Uuid) -> Result<Vec<ExamAttempt>> {
        let mut attempts = self.repo.get_all_exam_attempts(exam_id).await?;
        for attempt in &mut attempts {
            if attempt.ends_at <= Utc::now()
                && attempt.scoring_data.results.is_empty()
                && !attempt.answer_data.answers.is_empty()
            {
                let scoring = self.score_attempt(attempt.clone()).await?;
                attempt.scoring_data = Json(scoring);
            }
        }
        Ok(attempts)
    }

    pub async fn get_usernames(&self, ids: &[Uuid]) -> Result<HashMap<Uuid, String>> {
        Ok(self.repo.get_usernames(ids).await?.into_iter().collect())
    }

    pub async fn get_user_attempts_in_exam(
        &self,
        exam_id: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<ExamAttempt>> {
        let mut attempts = self
            .repo
            .get_user_attempts_in_exam(exam_id, user_id)
            .await?;
        for attempt in &mut attempts {
            if attempt.ends_at <= Utc::now()
                && attempt.scoring_data.results.is_empty()
                && !attempt.answer_data.answers.is_empty()
            {
                let scoring = self.score_attempt(attempt.clone()).await?;
                attempt.scoring_data = Json(scoring);
            }
        }
        Ok(attempts)
    }

    // here clippy would be wrong in the full_score case for `score != max_score`: we really want to check that we've got two fully equal floats
    #[allow(clippy::float_cmp)]
    #[allow(clippy::cast_possible_truncation)]
    pub async fn update_attempt_verdict(
        &self,
        attempt_id: Uuid,
        exam_id: Uuid,
        task_id: i32,
        verdict: TaskVerdict,
    ) -> Result<()> {
        let entities = self.repo.get_entities(exam_id).await?;
        let tasks = entities
            .iter()
            .filter_map(|e| match e {
                ExamExtendedEntity::Task { task } => Some(task),
                ExamExtendedEntity::Text { .. } => None,
            })
            .collect::<Vec<_>>();
        let updating_task = tasks.iter().find(|&&t| t.id == i64::from(task_id));
        match updating_task {
            None => {
                return Err(LMSError::NotFound(
                    "No such task exists in this exam".to_string(),
                ));
            }
            Some(task) => match verdict {
                TaskVerdict::FullScore {
                    score, max_score, ..
                } => {
                    if !score.is_finite()
                        || !max_score.is_finite()
                        || score < 0f64
                        || score != max_score
                        || max_score as i64 != task.points
                    {
                        return Err(LMSError::ShitHappened(
                            "You provided invalid score".to_string(),
                        ));
                    }
                }
                TaskVerdict::PartialScore {
                    score, max_score, ..
                } => {
                    if !score.is_finite()
                        || !max_score.is_finite()
                        || score < 0f64
                        || score >= max_score
                        || max_score as i64 != task.points
                    {
                        return Err(LMSError::ShitHappened(
                            "You provided invalid score".to_string(),
                        ));
                    }
                }
                TaskVerdict::Incorrect {
                    score, max_score, ..
                } => {
                    if !score.is_finite()
                        || !max_score.is_finite()
                        || score != 0f64
                        || max_score as i64 != task.points
                    {
                        return Err(LMSError::ShitHappened(
                            "You provided invalid score".to_string(),
                        ));
                    }
                }
                TaskVerdict::OnReview => {}
            },
        }

        self.repo
            .update_attempt_verdict(attempt_id, task_id, verdict)
            .await
    }

    pub async fn update_attempt_visibility_by_id(
        &self,
        attempt_id: Uuid,
        show_results: bool,
    ) -> Result<()> {
        self.repo
            .update_attempt_visibility_by_id(attempt_id, show_results)
            .await
    }

    pub async fn update_attempts_visibility_by_exam(
        &self,
        exam_id: Uuid,
        show_results: bool,
    ) -> Result<()> {
        self.repo
            .update_attempts_visibility_by_exam(exam_id, show_results)
            .await
    }

    pub async fn get_user_last_attempt_in_exam(
        &self,
        exam_id: Uuid,
        user_id: Uuid,
    ) -> Result<ExamAttempt> {
        let mut attempt = self
            .repo
            .get_user_last_attempt_in_exam(exam_id, user_id)
            .await?;
        if attempt.ends_at <= Utc::now()
            && attempt.scoring_data.results.is_empty()
            && !attempt.answer_data.answers.is_empty()
        {
            let scoring = self.score_attempt(attempt.clone()).await?;
            attempt.scoring_data = Json(scoring);
        }
        Ok(attempt)
    }

    pub async fn start_exam(&self, exam_id: Uuid, user_id: Uuid) -> Result<ExamAttempt> {
        let user = self.repo.get_user_by_id(user_id).await?;
        let exam = self.get_exam(exam_id, user_id, user.role).await?;
        if let Some(starts_at) = exam.starts_at
            && starts_at > Utc::now()
        {
            return Err(LMSError::NotInTime("Exam hasn't started yet".to_string()));
        }
        if let Some(ends_at) = exam.ends_at
            && ends_at <= Utc::now()
        {
            return Err(LMSError::NotInTime("Exam has ended".to_string()));
        }
        self.repo.start_exam(exam_id, user_id).await
    }

    pub async fn stop_exam(&self, exam_id: Uuid, user_id: Uuid) -> Result<()> {
        let attempt = self.get_user_last_attempt_in_exam(exam_id, user_id).await?;
        if attempt.ends_at <= Utc::now() {
            if attempt.scoring_data.results.is_empty() {
                let _ = self.score_attempt(attempt).await?;
            }
            return Err(LMSError::NotFound(
                "You have no active attempts".to_string(),
            ));
        }
        let () = self.repo.stop_attempt(attempt.id).await?;
        let _ = self.score_attempt(attempt).await?;
        Ok(())
    }

    #[allow(clippy::cast_possible_wrap)]
    pub async fn modify_attempt(
        &self,
        exam_id: Uuid,
        user_id: Uuid,
        task_id: usize,
        user_answer: TaskAnswer,
    ) -> Result<ExamAttempt> {
        let attempt = self.get_user_last_attempt_in_exam(exam_id, user_id).await?;
        if attempt.ends_at <= Utc::now() {
            return Err(LMSError::NotFound(
                "You have no active attempts".to_string(),
            ));
        }
        let entities = self.get_entities(exam_id).await?;
        let tasks = entities
            .iter()
            .filter_map(|e| match e {
                ExamExtendedEntity::Task { task } => Some(task),
                ExamExtendedEntity::Text { .. } => None,
            })
            .collect::<Vec<_>>();
        if let Some(task) = tasks.iter().find(|t| t.id == task_id as i64) {
            task.validate_answer(&user_answer)?;
            // CTFd tasks additionally require verifying the solve against CTFd
            if let (
                TaskConfig::CTFd {
                    task_id: ctfd_task_id,
                },
                TaskAnswer::CTFd,
            ) = (&task.configuration, &user_answer)
            {
                let user = self.repo.get_user_by_id(attempt.user_id).await?;
                let solve_status = self
                    .check_if_ctfd_task_solved(*ctfd_task_id, user.email)
                    .await?;
                if !solve_status {
                    return Err(LMSError::ShitHappened(
                        "You haven't solved this task yet".to_string(),
                    ));
                }
            }
            if let (
                TaskConfig::YandexContest {
                    contest_id,
                    problem_alias,
                },
                TaskAnswer::YandexContest,
            ) = (&task.configuration, &user_answer)
            {
                let exam = self.repo.get(exam_id).await?;
                let solved = self
                    .yacontest
                    .is_solved(
                        user_id,
                        *contest_id,
                        problem_alias,
                        Self::solve_window(&exam),
                    )
                    .await?;
                if !solved {
                    return Err(LMSError::ShitHappened(
                        "No accepted solution for this problem during the exam yet".to_string(),
                    ));
                }
            }
            self.repo
                .modify_attempt(exam_id, user_id, task_id, user_answer)
                .await
        } else {
            Err(LMSError::NotFound("This exam has no such task".to_string()))
        }
    }

    #[allow(clippy::too_many_lines)]
    #[allow(clippy::cast_possible_wrap)]
    #[allow(clippy::cast_precision_loss)]
    #[allow(clippy::cast_possible_truncation)]
    #[allow(clippy::cast_sign_loss)]
    pub async fn score_attempt(&self, mut attempt: ExamAttempt) -> Result<ScoringData> {
        let user = self.repo.get_user_by_id(attempt.user_id).await?;
        let mut scoring_data = ScoringData {
            show_results: false,
            results: HashMap::default(),
        };
        let exam = self
            .get_exam(attempt.exam_id, attempt.user_id, user.role)
            .await?;
        let entities = self.get_entities(attempt.exam_id).await?;
        let tasks = entities
            .iter()
            .filter_map(|e| match e {
                ExamExtendedEntity::Task { task } => Some(task),
                ExamExtendedEntity::Text { .. } => None,
            })
            .collect::<Vec<_>>();
        for ctfd_task in tasks
            .iter()
            .filter(|x| matches!(x.task_type, TaskType::CTFd))
        {
            if let TaskConfig::CTFd {
                task_id: ctfd_task_id,
            } = ctfd_task.configuration
            {
                let solve_status = self
                    .check_if_ctfd_task_solved(ctfd_task_id, user.email.clone())
                    .await?;
                if solve_status {
                    attempt
                        .answer_data
                        .answers
                        .insert(ctfd_task.id as usize, TaskAnswer::CTFd);
                }
            }
        }
        self.sync_yacontest_answers(&mut attempt, &exam, &tasks)
            .await?;
        for (task_id, user_answer) in attempt.answer_data.answers.clone() {
            let task = tasks
                .iter()
                .find(|t| t.id == task_id as i64)
                .expect("There are answers for tasks that are not in exam");
            scoring_data
                .results
                .insert(task_id, task.grade(&user_answer));
        }

        if matches!(exam.r#type, ExamType::Instant) {
            scoring_data.show_results = true;
        }
        self.repo
            .update_attempt_score(attempt.id, &scoring_data)
            .await?;

        Ok(scoring_data)
    }

    /// Accepted Yandex Contest submissions count only within the exam's time span.
    const fn solve_window(exam: &Exam) -> SolveWindow {
        SolveWindow {
            from: exam.starts_at,
            to: exam.ends_at,
        }
    }

    /// Marks Yandex Contest tasks solved during the exam as answered.
    /// Problems of the same contest are checked with a single set of requests.
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    async fn sync_yacontest_answers(
        &self,
        attempt: &mut ExamAttempt,
        exam: &Exam,
        tasks: &[&Task],
    ) -> Result<()> {
        let mut by_contest: HashMap<u64, Vec<(i64, &str)>> = HashMap::new();
        for task in tasks {
            if let TaskConfig::YandexContest {
                contest_id,
                problem_alias,
            } = &task.configuration
            {
                by_contest
                    .entry(*contest_id)
                    .or_default()
                    .push((task.id, problem_alias.as_str()));
            }
        }
        // without a Yandex Contest account nothing can be solved; don't break scoring of other tasks
        if by_contest.is_empty() || !self.yacontest.has_account(attempt.user_id).await? {
            return Ok(());
        }
        for (contest_id, contest_tasks) in by_contest {
            let solved = self
                .yacontest
                .solved_problems(attempt.user_id, contest_id, Self::solve_window(exam))
                .await?;
            for (task_id, alias) in contest_tasks {
                if solved.contains(alias) {
                    attempt
                        .answer_data
                        .answers
                        .insert(task_id as usize, TaskAnswer::YandexContest);
                }
            }
        }
        Ok(())
    }

    pub async fn score_unscored(&self, exam_id: Uuid) -> Result<usize> {
        let attempts = self.repo.get_exam_unscored_attempts(exam_id).await?;
        let mut counter: usize = 0;
        for attempt in attempts {
            let _ = self.score_attempt(attempt).await?;
            counter += 1;
        }
        Ok(counter)
    }

    pub async fn find_ctfd_id_by_email(&self, user_email: String) -> Result<i32> {
        let existent_user = send_and_parse::<CtfdUsersReponse>(
            self.http_client
                .get(format!(
                    "{CTFD_API_URL}/users?view=admin&field=email&q={user_email}"
                ))
                .header(CONTENT_TYPE, "application/json")
                .header(AUTHORIZATION, format!("Token {}", self.ctfd_token)),
            "CTFd user checking",
        )
        .await?;

        if existent_user.meta.pagination.total != 0 {
            return Ok(existent_user.data[0].id);
        }
        Err(LMSError::NotFound("CTFd user not found".to_string()))
    }

    pub async fn check_if_ctfd_task_solved(
        &self,
        task_id: usize,
        user_email: String,
    ) -> Result<bool> {
        let answer = send_and_parse::<CtfdMetadataResponse>(
            self.http_client
                .get(format!(
                    "{CTFD_API_URL}/submissions?challenge_id={task_id}&user_id={}&type=correct",
                    self.find_ctfd_id_by_email(user_email).await?
                ))
                .header(CONTENT_TYPE, "application/json")
                .header(AUTHORIZATION, format!("Token {}", self.ctfd_token)),
            "CTFd task solve status check",
        )
        .await?;
        if answer.meta.pagination.total == 0 {
            return Ok(false);
        }
        Ok(true)
    }

    pub async fn create_text(&self, text: String) -> Result<TextEntity> {
        self.repo.create_text(text).await
    }

    pub async fn update_text(&self, text_id: Uuid, text: String) -> Result<TextEntity> {
        self.repo.update_text(text_id, text).await
    }

    pub async fn delete_text(&self, text_id: Uuid) -> Result<()> {
        self.repo.delete_text(text_id).await
    }
}
