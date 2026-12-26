use axum::{
    Json,
    http::{HeaderValue, StatusCode, header::RETRY_AFTER},
    response::IntoResponse,
};
use tracing::{error, info};
use yandex_cloud::tonic_exports;

pub type Result<T> = std::result::Result<T, LMSError>;

#[derive(thiserror::Error, Debug)]
pub enum LMSError {
    #[error("JWT error")]
    InvalidToken(#[from] jsonwebtoken::errors::Error),

    #[error("hashing error")]
    HashingError(#[from] argon2::Error),

    /// If the request was invalid or malformed.
    #[error("{0}")]
    InvalidRequest(#[from] validator::ValidationErrors),

    /// A generic catch-all error for unexpected situations.
    #[error("{0}")]
    ShitHappened(String),

    #[error("{0}")]
    AlreadyExists(String),

    /// An error occurred when connecting to or using the database.
    #[error("{0}")]
    DatabaseError(#[from] sqlx::Error),

    /// Error while parsing the email
    #[error("{0}")]
    EmailParseError(#[from] structured_email_address::Error),

    #[error("User already submit verification request")]
    VerificationError,

    /// Error indicating a resource was not found.
    #[error("{0}")]
    NotFound(String),

    /// Error indicating a conflict (e.g., duplicate data).
    #[error("{0}")]
    Conflict(String),

    /// Forbidden Error
    #[error("{0}")]
    Forbidden(String),

    /// The user is authenticated but has not verified their email yet.
    /// Carries a stable machine-readable code the frontend can branch on.
    #[error("email_not_verified")]
    EmailNotVerified,

    /// The user is authenticated but has not completed their required profile
    /// (first + last name). Common for OAuth users on first login.
    #[error("profile_incomplete")]
    ProfileIncomplete,

    /// The account (or the OAuth provider's answer) has no email address. Such
    /// accounts may not sign in: email is what identifies and links accounts.
    #[error("email_missing")]
    EmailMissing,

    /// The Yandex `SmartCaptcha` challenge was missing, expired, already spent
    /// or judged to be a robot.
    #[error("captcha_failed")]
    CaptchaFailed,

    /// Too many attempts; carries a stable code the frontend can branch on.
    #[error("too_many_requests")]
    TooManyRequests {
        /// Seconds until the client may try again.
        retry_after: u64,
    },

    /// Unauthorized Error
    #[error("{0}")]
    Unauthorized(String),

    #[error("Unimplemented route with current configuration")]
    Unimplemented,

    /// Any other, unknown error sources.
    #[error("{0}")]
    Unknown(#[source] Box<dyn std::error::Error + Send + Sync>),

    #[error("{0}")]
    DeployError(String),

    /// An error occured when connection to or using the redis.
    #[error("{0}")]
    RedisError(#[from] redis::RedisError),

    #[error("{0}")]
    SerdeError(#[from] serde_json::Error),

    #[error("{0}")]
    GRPCError(#[from] tonic_exports::Status),

    #[error("{0}")]
    S3Error(#[from] s3::error::S3Error),

    /// General server error
    #[error("{0}")]
    ServerError(String),

    /// The uploaded body is over the allowed size.
    #[error("{0}")]
    PayloadTooLarge(String),

    #[error("You've sent your request not in allowed timespan: {0}")]
    NotInTime(String),
}

impl IntoResponse for LMSError {
    fn into_response(self) -> axum::response::Response {
        let status = match &self {
            Self::AlreadyExists(_)
            | Self::InvalidRequest(_)
            | Self::ShitHappened(_)
            | Self::EmailParseError(_) => StatusCode::BAD_REQUEST,
            Self::DatabaseError(_)
            | Self::Unknown(_)
            | Self::HashingError(_)
            | Self::DeployError(_)
            | Self::RedisError(_)
            | Self::SerdeError(_)
            | Self::GRPCError(_)
            | Self::S3Error(_)
            | Self::ServerError(_) => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Unimplemented => StatusCode::NOT_IMPLEMENTED,
            Self::Forbidden(_)
            | Self::InvalidToken(_)
            | Self::EmailNotVerified
            | Self::EmailMissing
            | Self::ProfileIncomplete
            | Self::CaptchaFailed => StatusCode::FORBIDDEN,
            Self::Conflict(_) | Self::VerificationError | Self::NotInTime(_) => {
                StatusCode::CONFLICT
            }
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::TooManyRequests { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::PayloadTooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Unauthorized(_) => StatusCode::UNAUTHORIZED,
        };

        // Internal failures carry SQL, S3, gRPC and similar details: those belong
        // in the log, not in the response.
        let message = if status == StatusCode::INTERNAL_SERVER_ERROR {
            error!(error = ?self, "request failed with an internal error");
            "Internal server error".to_string()
        } else {
            let message = self.to_string();
            info!("returning error: {}", message);
            message
        };

        let mut response = (status, Json(serde_json::json!({ "error": message }))).into_response();
        if let Self::TooManyRequests { retry_after } = self {
            response
                .headers_mut()
                .insert(RETRY_AFTER, HeaderValue::from(retry_after));
        }
        response
    }
}
