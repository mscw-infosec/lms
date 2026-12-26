use axum::{
    extract::{Query, State},
    http::HeaderMap,
    response::Redirect,
};
use tower_cookies::Cookies;

use crate::{
    api::oauth::{YandexState, finish_login},
    domain::oauth::service::{OAuthProvider, OAuthService},
    dto::oauth::OAuthCallbackQuery,
    errors::LMSError,
    utils::add_oauth_cookie,
};

/// Redirect user to yandex oauth login page
#[utoipa::path(get, path = "/login", tag = "OAuth")]
pub async fn login(cookies: Cookies, State(state): State<YandexState>) -> Redirect {
    let (oauth_state, code_verifier, code_challenge) = OAuthService::generate();

    add_oauth_cookie(&cookies, ("oauth_state", oauth_state.clone()));
    add_oauth_cookie(&cookies, ("code_verifier", code_verifier));

    let url = state.yandex_provider.url(oauth_state, code_challenge);
    Redirect::temporary(url.as_str())
}

/// Callback for yandex oauth provider
#[utoipa::path(get, path = "/callback", tag = "OAuth")]
pub async fn callback(
    cookies: Cookies,
    headers: HeaderMap,
    Query(query): Query<OAuthCallbackQuery>,
    State(state): State<YandexState>,
) -> Result<Redirect, LMSError> {
    let (oauth_state, code_verifier) = OAuthService::parse_cookies(&cookies)?;

    if oauth_state != query.state {
        return Err(LMSError::Forbidden("Invalid `state` parameter".to_string()));
    }

    let user = state
        .yandex_provider
        .get_user(query.code, code_verifier)
        .await?;

    finish_login(
        &cookies,
        &headers,
        &state.account_service,
        &state.oauth_service,
        &state.refresh_token_service,
        user,
    )
    .await
}
