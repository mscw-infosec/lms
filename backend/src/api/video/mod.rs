pub mod routes;

use axum_macros::FromRef;
use std::sync::Arc;
use utoipa_axum::routes;

use utoipa_axum::router::OpenApiRouter;

use crate::{
    domain::{lectures::service::LectureService, video::service::VideoService},
    errors::Result,
    infrastructure::jwt::JWT,
};

#[derive(FromRef, Clone)]
pub struct VideoState {
    pub video_service: VideoService,
    pub lecture_service: LectureService,
    pub jwt: Arc<JWT>,
}

pub fn configure(
    video_service: VideoService,
    lecture_service: LectureService,
    jwt: Arc<JWT>,
) -> Result<OpenApiRouter> {
    let state = VideoState {
        video_service,
        lecture_service,
        jwt,
    };

    let router = OpenApiRouter::new()
        .routes(routes!(routes::create))
        .routes(routes!(routes::get_video_url))
        .with_state(state);

    Ok(router)
}
