use axum::{Json, extract::State, http::HeaderMap};
use structured_email_address::EmailAddress;
use tower_cookies::Cookies;
use tracing::{error, warn};

use crate::{
    domain::rate_limit::service::{
        LOGIN_PER_EMAIL, LOGIN_PER_IP, PASSWORD_RESET_PER_EMAIL, PASSWORD_RESET_PER_IP,
        REGISTER_PER_IP,
    },
    dto::basic::{
        BasicLoginRequest, BasicLoginResponse, BasicRegisterRequest, BasicRegisterResponse,
        ForgotPasswordRequest, ResetPasswordRequest, VerifyEmailRequest,
    },
    errors::LMSError,
    utils::{ValidatedJson, add_cookie, client_ip, device_from_headers},
};

use super::BasicAuthState;

/// Register a new user with their username, name, email and password.
///
/// The account is created immediately (and the user is logged in), but their
/// email starts out unverified, so feature routes stay gated until they open
/// the verification link sent to their inbox.
#[utoipa::path(
    post,
    tag = "Basic",
    path = "/register",
    request_body = BasicRegisterRequest,
    responses(
        (status = 200, body = BasicRegisterResponse, description = "Create new user", headers(
            ("Set-Cookie" = String, description = "Contains the `refresh_token`")
        )),
        (status = 403, description = "`captcha_failed` - the SmartCaptcha token is missing, expired or invalid"),
        (status = 409, description = "`email_taken` or `username_taken` - the email or username is already in use"),
        (status = 429, description = "`too_many_requests` - see the `Retry-After` header")
    )
)]
pub async fn register(
    cookies: Cookies,
    headers: HeaderMap,
    State(state): State<BasicAuthState>,
    ValidatedJson(payload): ValidatedJson<BasicRegisterRequest>,
) -> Result<Json<BasicRegisterResponse>, LMSError> {
    let BasicRegisterRequest {
        username,
        last_name,
        first_name,
        patronymic,
        email,
        password,
        captcha_token,
    } = payload;

    let device = device_from_headers(&headers);
    state
        .limiter
        .check_ip(&REGISTER_PER_IP, device.ip.as_deref())
        .await?;
    state
        .captcha_service
        .verify(&captcha_token, device.ip.as_deref())
        .await?;

    let email = email.to_lowercase();

    let parsed_email = EmailAddress::parse_with(&email, &state.email_config)?;

    let user = state
        .basic_auth_service
        .register(
            username,
            first_name,
            last_name,
            patronymic,
            parsed_email.clone(),
            password,
        )
        .await?;

    if let Err(err) = state
        .account_service
        .send_verification_email(user.id, &parsed_email.canonical())
        .await
    {
        error!(
            user.id = %user.id,
            recipient = %email,
            error = ?err,
            "registration succeeded but the verification email could not be sent"
        );
    }

    let (refresh_token, _) = state
        .refresh_service
        .create_refresh_token(user.id, device)
        .await?;
    let access_token = state
        .jwt
        .generate_access_token(user.id, user.role, false, true)?;

    add_cookie(&cookies, ("refresh_token", refresh_token));

    Ok(Json(BasicRegisterResponse { access_token }))
}

/// Login user with email and password
///
/// Gated behind a Yandex `SmartCaptcha` challenge, so the endpoint can't be
/// used for credential stuffing or password brute-forcing.
#[utoipa::path(
    post,
    tag = "Basic",
    path = "/login",
    request_body = BasicLoginRequest,
    responses(
        (status = 200, body = BasicLoginResponse, description = "Returns access and refresh tokens", headers(
            ("Set-Cookie" = String, description = "Contains the `refresh_token`")
        )),
        (status = 403, description = "Wrong email or password, or `captcha_failed`"),
        (status = 429, description = "`too_many_requests` - see the `Retry-After` header")
    )
)]
pub async fn login(
    cookies: Cookies,
    headers: HeaderMap,
    State(state): State<BasicAuthState>,
    Json(payload): Json<BasicLoginRequest>,
) -> Result<Json<BasicLoginResponse>, LMSError> {
    let BasicLoginRequest {
        email,
        password,
        captcha_token,
    } = payload;

    let device = device_from_headers(&headers);
    state
        .limiter
        .check_ip(&LOGIN_PER_IP, device.ip.as_deref())
        .await?;
    state
        .captcha_service
        .verify(&captcha_token, device.ip.as_deref())
        .await?;

    // after the captcha, so that locking someone else's login out is not free
    let email = email.trim().to_lowercase();
    state.limiter.check(&LOGIN_PER_EMAIL, &email).await?;

    let user = state.basic_auth_service.login(email, password).await?;

    let (refresh_token, _) = state
        .refresh_service
        .create_refresh_token(user.id, device)
        .await?;

    let profile_complete = !user.first_name.trim().is_empty() && !user.last_name.trim().is_empty();
    let access_token = state.jwt.generate_access_token(
        user.id,
        user.role,
        user.email_verified,
        profile_complete,
    )?;

    add_cookie(&cookies, ("refresh_token", refresh_token));

    Ok(Json(BasicLoginResponse { access_token }))
}

/// Verify an email address from the token embedded in the verification link.
#[utoipa::path(
    post,
    tag = "Basic",
    path = "/verify-email",
    request_body = VerifyEmailRequest,
    responses(
        (status = 200, description = "Email verified successfully"),
        (status = 404, description = "Invalid or expired verification link")
    )
)]
pub async fn verify_email(
    State(state): State<BasicAuthState>,
    Json(payload): Json<VerifyEmailRequest>,
) -> Result<(), LMSError> {
    state.account_service.verify_email(&payload.token).await?;
    Ok(())
}

/// Request a password-reset link.
///
/// Always returns 200 regardless of whether an account exists, so the endpoint
/// can't be used to probe which emails are registered.
#[utoipa::path(
    post,
    tag = "Basic",
    path = "/forgot-password",
    request_body = ForgotPasswordRequest,
    responses(
        (status = 200, description = "If an account exists, a reset link has been sent"),
        (status = 429, description = "`too_many_requests` - see the `Retry-After` header")
    )
)]
pub async fn forgot_password(
    headers: HeaderMap,
    State(state): State<BasicAuthState>,
    ValidatedJson(payload): ValidatedJson<ForgotPasswordRequest>,
) -> Result<(), LMSError> {
    state
        .limiter
        .check_ip(&PASSWORD_RESET_PER_IP, client_ip(&headers).as_deref())
        .await?;

    let parsed_email = EmailAddress::parse_with(&payload.email, &state.email_config)?;
    // Counted whether or not the account exists, so it reveals nothing.
    state
        .limiter
        .check(
            &PASSWORD_RESET_PER_EMAIL,
            &parsed_email.canonical().to_lowercase(),
        )
        .await?;
    state
        .basic_auth_service
        .request_password_reset(&parsed_email.canonical())
        .await?;
    Ok(())
}

/// Reset a password using the token from the recovery link.
///
/// On success the user's other sessions are revoked, and - since clicking the
/// emailed link proves ownership of the mailbox - their email is marked verified.
#[utoipa::path(
    post,
    tag = "Basic",
    path = "/reset-password",
    request_body = ResetPasswordRequest,
    responses(
        (status = 200, description = "Password reset successfully"),
        (status = 404, description = "Invalid or expired reset link")
    )
)]
pub async fn reset_password(
    State(state): State<BasicAuthState>,
    ValidatedJson(payload): ValidatedJson<ResetPasswordRequest>,
) -> Result<(), LMSError> {
    let user_id = state
        .basic_auth_service
        .reset_password(&payload.token, &payload.new_password)
        .await?;

    if let Err(err) = state.account_service.mark_email_verified(user_id).await {
        warn!("Failed to mark email verified after reset for {user_id}: {err:?}");
    }

    state.refresh_service.logout_all_sessions(user_id).await?;

    Ok(())
}
