#![deny(clippy::unwrap_used)]
#![warn(clippy::all, clippy::pedantic, clippy::nursery)]
#![allow(
    clippy::missing_errors_doc,
    clippy::must_use_candidate,
    clippy::missing_panics_doc,
    clippy::wildcard_imports,
    clippy::significant_drop_tightening,
    // TODO: fix this warning
    clippy::result_large_err
)]

use crate::{
    app::{Services, generate_router},
    config::Config,
    domain::{
        account::service::AccountService,
        attachments::{model::ATTACHMENTS_KEY_PREFIX, service::AttachmentService},
        basic::service::BasicAuthService,
        courses::service::CourseService,
        exam::service::ExamService,
        lectures::service::LectureService,
        oauth::service::OAuthService,
        practice::service::PracticeService,
        rate_limit::service::RateLimiter,
        rating::service::RatingService,
        refresh_token::service::RefreshTokenService,
        report::service::ReportService,
        sso::service::SsoService,
        task::service::TaskService,
        topics::service::TopicService,
        video::service::VideoService,
    },
    infrastructure::{
        db::postgres::{RepositoryPostgres, run_migrations},
        email::EmailService,
        iam::IAMTokenManager,
        logging::init_tracing,
        s3::S3Manager,
        sso_keys::SsoKeys,
    },
    utils::set_secure_cookies,
};

use axum::http::{
    Method,
    header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE},
};
use infrastructure::{db::redis::RepositoryRedis, jwt::JWT};
use openapi::ApiDoc;
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::net::TcpListener;
use tower_cookies::CookieManagerLayer;
use tower_http::{
    compression::CompressionLayer,
    cors::{AllowCredentials, AllowOrigin, CorsLayer},
    trace::{DefaultMakeSpan, DefaultOnResponse, TraceLayer},
};
use tracing::{info, warn};
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

#[cfg(feature = "swagger")]
use utoipa_swagger_ui::SwaggerUi;

mod gen_openapi;

pub mod api;
pub mod app;
pub mod config;
pub mod domain;
pub mod dto;
pub mod errors;
pub mod infrastructure;
pub mod macros;
pub mod openapi;
pub mod utils;

const fn is_lms_frontend_origin(origin: &[u8]) -> bool {
    matches!(origin, b"http://localhost:3000" | b"http://127.0.0.1:3000")
}

fn cors_layer() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin, parts| {
            api::sso::is_cross_origin_path(parts.uri.path())
                || is_lms_frontend_origin(origin.as_bytes())
        }))
        .allow_credentials(AllowCredentials::predicate(|origin, parts| {
            !api::sso::is_cross_origin_path(parts.uri.path())
                && is_lms_frontend_origin(origin.as_bytes())
        }))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([ACCEPT, AUTHORIZATION, CONTENT_TYPE])
}

#[tokio::main]
#[allow(clippy::too_many_lines)] // plain service wiring
async fn main() -> anyhow::Result<()> {
    #[cfg(feature = "gen-openapi")]
    gen_openapi::save_openapi();

    init_tracing();

    let config = Config::from_env()?;
    set_secure_cookies(&config.yandex_callback_url);
    if config.jwt_secret.len() < 32 {
        warn!(
            "JWT_SECRET is shorter than 32 bytes: anyone holding a token can brute-force it \
             offline and forge an admin session. Use a long random value."
        );
    }
    let addr = SocketAddr::from(([0, 0, 0, 0], config.server_port));

    let db_repo = Arc::new(RepositoryPostgres::new(&config.database_url).await?);
    run_migrations(&db_repo).await?;

    let client = reqwest::Client::builder()
        .user_agent("lms.infosec.moscow")
        .build()
        .expect("Failed to build client");

    let s3 = Arc::new(S3Manager::new(config.clone(), client.clone()).await?);
    // The bucket policy makes only some prefixes public (avatars); attachments
    // must stay reachable through presigned links alone.
    s3.warn_if_publicly_readable(ATTACHMENTS_KEY_PREFIX).await;
    let jwt = Arc::new(JWT::new(&config.jwt_secret));
    let iam = Arc::new(IAMTokenManager::new(&config.iam_key_file)?);
    let rdb_repo = Arc::new(RepositoryRedis::new(&config.redis_url).await?);
    let email = EmailService::new(&config)?;
    email.verify_connection().await;

    let account = AccountService::new(
        db_repo.clone(),
        rdb_repo.clone(),
        rdb_repo.clone(),
        email.clone(),
        s3.clone(),
        &config.frontend_redirect_url,
        client.clone(),
        config.ctfd_token.clone(),
    );
    let basic_auth = BasicAuthService::new(db_repo.clone(), rdb_repo.clone(), email.clone());
    let course = CourseService::new(db_repo.clone(), account.clone());
    let topic = TopicService::new(db_repo.clone(), course.clone());
    let exam = ExamService::new(
        db_repo.clone(),
        client.clone(),
        config.ctfd_token.clone(),
        topic.clone(),
    );
    let lecture = LectureService::new(db_repo.clone(), topic.clone());
    let oauth = OAuthService::new(db_repo.clone(), s3.clone());
    let refresh_token = RefreshTokenService::new(rdb_repo.clone(), jwt.clone());
    let task = TaskService::new(db_repo.clone(), client.clone(), config.ctfd_token.clone());
    let practice = PracticeService::new(db_repo.clone(), task.clone(), topic.clone());
    let report = ReportService::new(exam.clone(), db_repo.clone());
    let rating = RatingService::new(course.clone(), db_repo.clone());
    let rate_limiter = RateLimiter::new(rdb_repo.clone(), config.rate_limit_by_ip);
    let video = VideoService::new(db_repo.clone(), config.channel_id.clone(), iam)?;
    let attachment = AttachmentService::new(
        db_repo.clone(),
        s3.clone(),
        lecture.clone(),
        task.clone(),
        practice.clone(),
        exam.clone(),
        config.attachment_max_size,
    );
    attachment.spawn_object_cleanup(Duration::from_secs(10 * 60));

    let sso_keys = Arc::new(if config.sso_private_key.is_empty() {
        SsoKeys::generate_ephemeral()?
    } else {
        SsoKeys::from_pem(&config.sso_private_key)?
    });

    let sso = SsoService::new(
        db_repo.clone(),
        rdb_repo.clone(),
        account.clone(),
        sso_keys,
        &config.sso_issuer,
        &config.frontend_base_url,
        &format!("{}/{}", config.s3_endpoint, config.s3_bucket_name),
    );

    let services = Services {
        account,
        attachment,
        basic_auth,
        course,
        exam,
        lecture,
        oauth,
        practice,
        rate_limiter,
        rating,
        report,
        refresh_token,
        sso,
        task,
        topic,
        video,
    };

    let app_router = generate_router(&jwt, client, config, services)?;

    #[allow(unused_variables)]
    let (router, api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .nest("/api", app_router)
        .layer(CookieManagerLayer::new())
        .layer(
            // headers carry tokens and cookies, they must not reach the log
            TraceLayer::new_for_http()
                .make_span_with(DefaultMakeSpan::new().include_headers(false))
                .on_response(DefaultOnResponse::new().include_headers(false)),
        )
        .layer(CompressionLayer::new())
        .layer(cors_layer())
        .split_for_parts();

    #[cfg(feature = "swagger")]
    let router = router.merge(SwaggerUi::new("/swagger").url("/openapi.json", api));

    info!("Listening on {}", addr);

    let listener = TcpListener::bind(&addr).await?;
    axum::serve(listener, router).await?;

    Ok(())
}
