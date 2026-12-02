#![allow(clippy::needless_for_each)]

use utoipa::{
    Modify, OpenApi,
    openapi::security::{ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityScheme},
};

struct BearerAuthAddon;
impl Modify for BearerAuthAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components: &mut utoipa::openapi::Components = openapi
            .components
            .as_mut()
            .expect("shit happened at SecurityAddon");

        let scheme = SecurityScheme::Http(
            HttpBuilder::new()
                .scheme(HttpAuthScheme::Bearer)
                .bearer_format("JWT")
                .build(),
        );

        components.add_security_scheme("BearerAuth", scheme);
    }
}

struct CookieAuthAddon;
impl Modify for CookieAuthAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components: &mut utoipa::openapi::Components = openapi
            .components
            .as_mut()
            .expect("shit happened at CookieAuthAddon");
        let scheme = SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new("refresh_token")));
        components.add_security_scheme("CookieAuth", scheme);
    }
}

#[derive(OpenApi)]
#[openapi(
    tags(
        (name = "Account", description = "User management"),
        (name = "Auth", description = "Token refresh and session management"),
        (name = "Basic", description = "Auth using email and password"),
        (name = "Course", description = "Courses management"),
        (name = "OAuth", description = "OAuth providers with callback and login routes"),
        (name = "Task", description = "Task management"),
        (name = "Topic", description = "Topic management"),
        (name = "Video", description = "Video creation and streaming"),
        (name = "Exam", description = "Exam management"),
        (name = "Lecture", description = "Lecture management and course material"),
        (name = "Attachment", description = "Additional materials (files in S3) attached to lectures and tasks"),
        (name = "Practice", description = "Endless practice tasks outside of exams"),
        (name = "Report", description = "Dashboards and exam result export (CSV/XLSX)"),
        (name = "Rating", description = "Student scoring across courses, exams and practice (CSV/XLSX)"),
        (name = "SSO", description = "LMS as an OpenID Connect provider: sign in to other applications with an LMS account"),
        (name = "Yandex Contest", description = "Pool of internal Yandex Contest users handed out to students")
    ),
    info(title = "LMS Backend"),
    modifiers(&BearerAuthAddon, &CookieAuthAddon)
)]
pub struct ApiDoc;
