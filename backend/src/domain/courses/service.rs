use uuid::Uuid;

use crate::{
    domain::{
        account::{
            model::{Attributes, UserRole},
            service::AccountService,
        },
        courses::{
            model::{AttributeFilter, ConditionOp, CourseModel},
            repository::CourseRepository,
        },
    },
    dto::course::UpsertCourseRequestDTO,
    errors::{LMSError, Result},
    repo,
};
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone)]
pub struct CourseService {
    repo: repo!(CourseRepository),
    account_service: AccountService,
}

impl CourseService {
    pub fn new(repo: repo!(CourseRepository), account_service: AccountService) -> Self {
        Self {
            repo,
            account_service,
        }
    }

    pub async fn get_all_courses(&self, user_id: Uuid, role: UserRole) -> Result<Vec<CourseModel>> {
        if role != UserRole::Student {
            return self.repo.get_all_courses().await;
        }

        let user_promise = self.account_service.get_user(user_id);
        let courses_promise = self.repo.get_all_courses();
        let (user, courses) = tokio::try_join!(user_promise, courses_promise)?;

        let mut filtered_courses: Vec<CourseModel> = courses
            .into_iter()
            .filter(|course| {
                if course.access_filter.is_none() {
                    return true;
                }

                if let Some(filter) = &course.access_filter {
                    return Self::evaluate_filter(filter, &user.attributes);
                }

                true
            })
            .collect();

        for course in &mut filtered_courses {
            course.access_filter = None;
        }

        Ok(filtered_courses)
    }

    pub async fn get_course_by_id(
        &self,
        user_id: Uuid,
        role: UserRole,
        course_id: i32,
    ) -> Result<CourseModel> {
        if role != UserRole::Student {
            return self.repo.get_course_by_id(course_id).await;
        }

        let user_promise = self.account_service.get_user(user_id);
        let course_promise = self.repo.get_course_by_id(course_id);
        let (user, mut course) = tokio::try_join!(user_promise, course_promise)?;

        if course.access_filter.is_none() {
            return Ok(course);
        }

        if let Some(filter) = &course.access_filter
            && !Self::evaluate_filter(filter, &user.attributes)
        {
            return Err(LMSError::Forbidden(
                "You do not have access to this course.".to_string(),
            ));
        }
        course.access_filter = None;

        Ok(course)
    }

    /// Attributes are always stored as strings, while a filter may hold a number
    /// or a boolean. Anything that is not a scalar never matches.
    fn scalar_equals(value: &Value, attr: &str) -> bool {
        match value {
            Value::String(s) => s == attr,
            Value::Number(n) => n.to_string() == attr,
            Value::Bool(b) => b.to_string() == attr,
            _ => false,
        }
    }

    fn evaluate_filter(filter: &AttributeFilter, user_attrs: &Attributes) -> bool {
        match filter {
            AttributeFilter::Condition { key, op, value } => match op {
                ConditionOp::Eq => user_attrs
                    .get(key)
                    .is_some_and(|attr| Self::scalar_equals(value, attr)),
                ConditionOp::Neq => !user_attrs
                    .get(key)
                    .is_some_and(|attr| Self::scalar_equals(value, attr)),
                ConditionOp::Gt => {
                    if let (Some(user_val), Some(cond_val)) = (user_attrs.get(key), value.as_i64())
                        && let Ok(user_val_num) = user_val.parse::<i64>()
                    {
                        return user_val_num > cond_val;
                    }
                    false
                }
                ConditionOp::Gte => {
                    if let (Some(user_val), Some(cond_val)) = (user_attrs.get(key), value.as_i64())
                        && let Ok(user_val_num) = user_val.parse::<i64>()
                    {
                        return user_val_num >= cond_val;
                    }
                    false
                }
                ConditionOp::Lt => {
                    if let (Some(user_val), Some(cond_val)) = (user_attrs.get(key), value.as_i64())
                        && let Ok(user_val_num) = user_val.parse::<i64>()
                    {
                        return user_val_num < cond_val;
                    }
                    false
                }
                ConditionOp::Lte => {
                    if let (Some(user_val), Some(cond_val)) = (user_attrs.get(key), value.as_i64())
                        && let Ok(user_val_num) = user_val.parse::<i64>()
                    {
                        return user_val_num <= cond_val;
                    }
                    false
                }
                ConditionOp::In => {
                    if let Some(cond_vals) = value.as_array()
                        && let Some(user_val) = user_attrs.get(key)
                    {
                        return cond_vals.iter().any(|v| Self::scalar_equals(v, user_val));
                    }
                    false
                }
                ConditionOp::Nin => {
                    if let Some(cond_vals) = value.as_array()
                        && let Some(user_val) = user_attrs.get(key)
                    {
                        return !cond_vals.iter().any(|v| Self::scalar_equals(v, user_val));
                    }
                    false
                }
            },
            AttributeFilter::And(children) => children
                .iter()
                .all(|c| Self::evaluate_filter(c, user_attrs)),
            AttributeFilter::Or(attribute_filters) => attribute_filters
                .iter()
                .any(|c| Self::evaluate_filter(c, user_attrs)),
        }
    }

    pub async fn create_course(
        &self,
        user_id: Uuid,
        course: UpsertCourseRequestDTO,
    ) -> Result<CourseModel> {
        self.repo.create_course(user_id, course).await
    }

    pub async fn edit_course(
        &self,
        course_id: i32,
        user_id: Uuid,
        course: UpsertCourseRequestDTO,
        role: UserRole,
    ) -> Result<CourseModel> {
        self.repo
            .edit_course(course_id, user_id, course, role)
            .await
    }

    pub async fn delete_course(&self, course_id: i32, user_id: Uuid, role: UserRole) -> Result<()> {
        self.repo.delete_course(course_id, user_id, role).await
    }

    pub fn get_course_feed() -> Result<()> {
        todo!()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn allows(op: ConditionOp, value: Value, attrs: &[(&str, &str)]) -> bool {
        let attrs = attrs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        let filter = AttributeFilter::Condition {
            key: "class".to_string(),
            op,
            value,
        };
        CourseService::evaluate_filter(&filter, &attrs)
    }

    #[test]
    fn numeric_condition_does_not_match_a_missing_attribute() {
        assert!(!allows(ConditionOp::Eq, json!(10), &[]));
        assert!(allows(ConditionOp::Eq, json!(10), &[("class", "10")]));
        assert!(!allows(ConditionOp::Eq, json!(10), &[("class", "11")]));
        assert!(!allows(ConditionOp::Eq, json!(null), &[]));
    }

    #[test]
    fn numeric_exclusions_work() {
        assert!(!allows(ConditionOp::Neq, json!(10), &[("class", "10")]));
        assert!(allows(ConditionOp::Neq, json!("10"), &[]));
        assert!(!allows(ConditionOp::Nin, json!([10]), &[("class", "10")]));
        assert!(allows(ConditionOp::In, json!([10]), &[("class", "10")]));
    }
}
