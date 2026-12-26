pub mod github;
pub mod yandex;

use axum::{http::HeaderMap, response::Redirect};
use tower_cookies::Cookies;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::domain::account::service::AccountService;
use crate::{
    config::Config,
    domain::{
        oauth::{
            model::OAuth,
            providers::{github::GithubProvider, yandex::YandexProvider},
            service::OAuthService,
        },
        refresh_token::service::RefreshTokenService,
    },
    errors::LMSError,
    utils::{add_cookie, device_from_headers, remove_cookie},
};

#[derive(Clone)]
pub struct GithubState {
    pub account_service: AccountService,
    pub oauth_service: OAuthService,
    pub github_provider: GithubProvider,
    pub refresh_token_service: RefreshTokenService,
}

#[derive(Clone)]
pub struct YandexState {
    pub account_service: AccountService,
    pub oauth_service: OAuthService,
    pub yandex_provider: YandexProvider,
    pub refresh_token_service: RefreshTokenService,
}

/// Signs the user in after the provider vouched for them and sends the browser
/// back to the frontend.
///
/// Only the refresh cookie is set. The access token is not put into the URL,
/// where it would stay in the browser history and proxy logs; the frontend gets
/// one from `/auth/refresh`.
async fn finish_login(
    cookies: &Cookies,
    headers: &HeaderMap,
    account_service: &AccountService,
    oauth_service: &OAuthService,
    refresh_token_service: &RefreshTokenService,
    user: OAuth,
) -> Result<Redirect, LMSError> {
    remove_cookie(cookies, "oauth_state");
    remove_cookie(cookies, "code_verifier");

    let redirect_url = &account_service.redirect_url;
    let login = match oauth_service.save_user(user).await {
        // a machine-readable `error` instead of the API's raw JSON page
        Err(err @ LMSError::EmailMissing) => {
            return Ok(Redirect::to(&format!("{redirect_url}?error={err}")));
        }
        result => result?,
    };

    if login.claimed {
        refresh_token_service
            .logout_all_sessions(login.user_id)
            .await?;
        account_service.forget_cached(login.user_id).await?;
    }

    let (refresh_token, _) = refresh_token_service
        .create_refresh_token(login.user_id, device_from_headers(headers))
        .await?;
    add_cookie(cookies, ("refresh_token", refresh_token));

    Ok(Redirect::to(redirect_url))
}

pub fn configure(
    account_service: AccountService,
    client: reqwest::Client,
    oauth_service: OAuthService,
    refresh_token_service: RefreshTokenService,
    config: Config,
) -> OpenApiRouter {
    let github_provider = GithubProvider {
        client: client.clone(),
        client_id: config.github_client_id,
        client_secret: config.github_client_secret,
        callback_url: config.github_callback_url,
    };

    let github_state = GithubState {
        account_service: account_service.clone(),
        oauth_service: oauth_service.clone(),
        github_provider,
        refresh_token_service: refresh_token_service.clone(),
    };

    let github = OpenApiRouter::new()
        .routes(routes!(github::login))
        .routes(routes!(github::callback))
        .with_state(github_state);

    let yandex_provider = YandexProvider {
        client,
        client_id: config.yandex_client_id,
        client_secret: config.yandex_client_secret,
        callback_url: config.yandex_callback_url,
    };

    let yandex_state = YandexState {
        account_service,
        oauth_service,
        yandex_provider,
        refresh_token_service,
    };

    let yandex = OpenApiRouter::new()
        .routes(routes!(yandex::login))
        .routes(routes!(yandex::callback))
        .with_state(yandex_state);

    OpenApiRouter::new()
        .nest("/github", github)
        .nest("/yandex", yandex)
}
