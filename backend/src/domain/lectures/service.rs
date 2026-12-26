use crate::domain::account::model::UserRole;
use crate::domain::lectures::model::{LectureModel, LectureNoteModel, TopicLectureModel};
use crate::domain::lectures::repository::LectureRepository;
use crate::domain::topics::service::TopicService;
use crate::dto::lectures::{CreateLectureRequestDTO, UpdateLectureRequestDTO};
use crate::errors::{LMSError, Result};
use crate::repo;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone)]
pub struct LectureService {
    repo: repo!(LectureRepository),
    topic_service: TopicService,
}

impl LectureService {
    pub fn new(repo: repo!(LectureRepository), topic_service: TopicService) -> Self {
        Self {
            repo,
            topic_service,
        }
    }

    /// Ensures the caller may act on the topic a lecture lives in (course access
    /// filter for students, unrestricted for teachers/admins).
    async fn ensure_topic_access(&self, user: Uuid, role: UserRole, topic_id: i32) -> Result<()> {
        let _ = self
            .topic_service
            .get_topic_by_id(user, role, topic_id)
            .await?;
        Ok(())
    }

    /// Ensures the lecture exists and the caller may access its topic.
    pub async fn ensure_access(&self, user: Uuid, role: UserRole, id: i32) -> Result<()> {
        let topic_id = self.repo.get_topic_id(id).await?;
        self.ensure_topic_access(user, role, topic_id).await
    }

    /// Ensures the caller may watch a video: staff may watch any, students only
    /// those shown in a lecture they have access to.
    pub async fn ensure_video_access(
        &self,
        user: Uuid,
        role: UserRole,
        video_id: &str,
    ) -> Result<()> {
        if matches!(role, UserRole::Admin | UserRole::Teacher) {
            return Ok(());
        }

        for topic_id in self.repo.get_topic_ids_by_video(video_id).await? {
            match self.ensure_topic_access(user, role, topic_id).await {
                Ok(()) => return Ok(()),
                Err(LMSError::Forbidden(_) | LMSError::NotFound(_)) => {}
                Err(err) => return Err(err),
            }
        }

        Err(LMSError::Forbidden(
            "You do not have access to this video".to_string(),
        ))
    }

    pub async fn create_lecture(
        &self,
        user: Uuid,
        role: UserRole,
        lecture: CreateLectureRequestDTO,
    ) -> Result<LectureModel> {
        self.ensure_topic_access(user, role, lecture.topic_id)
            .await?;
        self.repo.create(lecture).await
    }

    pub async fn get_lecture(
        &self,
        user: Uuid,
        role: UserRole,
        id: i32,
    ) -> Result<(LectureModel, bool)> {
        let topic_id = self.repo.get_topic_id(id).await?;
        self.ensure_topic_access(user, role, topic_id).await?;
        let lecture = self.repo.get(id).await?;
        let completed = self.repo.is_completed(user, id).await?;
        Ok((lecture, completed))
    }

    pub async fn list_in_topic(
        &self,
        user: Uuid,
        role: UserRole,
        topic_id: i32,
    ) -> Result<Vec<TopicLectureModel>> {
        self.ensure_topic_access(user, role, topic_id).await?;
        self.repo.list_in_topic(topic_id, user).await
    }

    pub async fn update_lecture(
        &self,
        user: Uuid,
        role: UserRole,
        id: i32,
        lecture: UpdateLectureRequestDTO,
    ) -> Result<LectureModel> {
        let topic_id = self.repo.get_topic_id(id).await?;
        self.ensure_topic_access(user, role, topic_id).await?;
        self.repo.update(id, lecture).await
    }

    pub async fn delete_lecture(&self, user: Uuid, role: UserRole, id: i32) -> Result<()> {
        let topic_id = self.repo.get_topic_id(id).await?;
        self.ensure_topic_access(user, role, topic_id).await?;
        self.repo.delete(id).await
    }

    pub async fn mark_completed(&self, user: Uuid, role: UserRole, id: i32) -> Result<()> {
        let topic_id = self.repo.get_topic_id(id).await?;
        self.ensure_topic_access(user, role, topic_id).await?;
        self.repo.mark_completed(user, id).await
    }

    pub async fn unmark_completed(&self, user: Uuid, role: UserRole, id: i32) -> Result<()> {
        let topic_id = self.repo.get_topic_id(id).await?;
        self.ensure_topic_access(user, role, topic_id).await?;
        self.repo.unmark_completed(user, id).await
    }

    pub async fn get_note(
        &self,
        user: Uuid,
        role: UserRole,
        id: i32,
    ) -> Result<Option<LectureNoteModel>> {
        let topic_id = self.repo.get_topic_id(id).await?;
        self.ensure_topic_access(user, role, topic_id).await?;
        self.repo.get_note(user, id).await
    }

    pub async fn save_note(
        &self,
        user: Uuid,
        role: UserRole,
        id: i32,
        content: &str,
    ) -> Result<Option<LectureNoteModel>> {
        let topic_id = self.repo.get_topic_id(id).await?;
        self.ensure_topic_access(user, role, topic_id).await?;

        if content.trim().is_empty() {
            self.repo.delete_note(user, id).await?;
            return Ok(None);
        }

        self.repo.upsert_note(user, id, content).await.map(Some)
    }
}
