use std::{collections::HashMap, hash::BuildHasher, net::IpAddr, sync::OnceLock};

use axum::extract::Query;
use axum::http::HeaderMap;
use axum::{
    Json,
    extract::{FromRequest, Request},
};
use rand::{Rng, distr::Alphanumeric};
use serde::{Serialize, de::DeserializeOwned};
use tower_cookies::{
    Cookie, Cookies,
    cookie::{SameSite, time::Duration},
};
use tracing::warn;
use validator::Validate;

use crate::domain::refresh_token::model::DeviceInfo;
use crate::errors::LMSError;

pub struct ValidatedJson<T>(pub T);

impl<S, T> FromRequest<S> for ValidatedJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Validate,
{
    type Rejection = LMSError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Json(value): Json<T> = Json::from_request(req, state)
            .await
            .map_err(|err| LMSError::ShitHappened(err.to_string()))?;

        value.validate()?;

        Ok(Self(value))
    }
}

pub struct ValidatedQuery<T>(pub T);

impl<S, T> FromRequest<S> for ValidatedQuery<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Validate,
{
    type Rejection = LMSError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Query(value): Query<T> = Query::from_request(req, state)
            .await
            .map_err(|err| LMSError::ShitHappened(err.to_string()))?;

        value.validate()?;

        Ok(Self(value))
    }
}

pub fn generate_random_string(len: usize) -> String {
    rand::rng()
        .sample_iter(Alphanumeric)
        .take(len)
        .map(char::from)
        .collect()
}

const COOKIE_MAX_AGE: Duration = Duration::days(30);
/// How long the user may spend on the OAuth provider's login page.
const OAUTH_COOKIE_MAX_AGE: Duration = Duration::minutes(15);

static SECURE_COOKIES: OnceLock<bool> = OnceLock::new();

/// Marks cookies `Secure` when the API is served over https. Kept off for plain
/// http, because not every browser accepts `Secure` cookies from localhost.
pub fn set_secure_cookies(public_api_url: &str) {
    let _ = SECURE_COOKIES.set(public_api_url.starts_with("https://"));
}

fn add_cookie_for(cookies: &Cookies, name: &'static str, value: String, max_age: Duration) {
    let cookie = Cookie::build((name, value))
        .path("/")
        .http_only(true)
        .secure(SECURE_COOKIES.get().copied().unwrap_or(true))
        .same_site(SameSite::Lax)
        .max_age(max_age)
        .build();

    cookies.add(cookie);
}

pub fn add_cookie(cookies: &Cookies, (name, value): (&'static str, String)) {
    add_cookie_for(cookies, name, value, COOKIE_MAX_AGE);
}

/// Cookie that only has to survive the round trip to an OAuth provider.
pub fn add_oauth_cookie(cookies: &Cookies, (name, value): (&'static str, String)) {
    add_cookie_for(cookies, name, value, OAUTH_COOKIE_MAX_AGE);
}

pub fn remove_cookie(cookies: &Cookies, name: &'static str) {
    // the path must match the one the cookie was set with, or it stays
    let cookie = Cookie::build((name, "")).path("/").removal().build();
    cookies.remove(cookie);
}

/// Client address as reported by the ingress.
///
/// `X-Real-IP` is overwritten by the proxy; in `X-Forwarded-For` only the last entry is added by it, everything
/// before that comes from the client and can be forged.
#[must_use]
pub fn client_ip(headers: &HeaderMap) -> Option<String> {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let parse = |raw: &str| raw.trim().parse::<IpAddr>().ok();

    header("x-real-ip")
        .and_then(parse)
        .or_else(|| {
            header("x-forwarded-for")
                .and_then(|xff| xff.rsplit(',').next())
                .and_then(parse)
        })
        .map(|ip| ip.to_string())
}

/// Builds a fresh [`DeviceInfo`] fingerprint from request headers.
#[must_use]
pub fn device_from_headers(headers: &HeaderMap) -> DeviceInfo {
    let header_str = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    };

    let user_agent = header_str("user-agent");

    DeviceInfo::new(user_agent, client_ip(headers))
}

pub async fn send_and_parse<T: serde::de::DeserializeOwned>(
    request: reqwest::RequestBuilder,
    context: &str,
) -> Result<T, LMSError> {
    request
        .send()
        .await
        .map_err(|err| {
            warn!("Failed to send request to {} - {:?}", context, err);
            LMSError::Unknown("Internal Server Error".into())
        })?
        .json::<T>()
        .await
        .map_err(|err| {
            warn!(
                "Failed to deserialize response from {} - {:?}",
                context, err
            );
            LMSError::Unknown("Internal Server Error".into())
        })
}

pub fn to_pairs<T: Serialize>(s: &T) -> Vec<(String, String)> {
    let json = serde_json::to_value(s).expect("s implement Serialize");
    match json {
        serde_json::Value::Object(map) => {
            map.into_iter().map(|(k, v)| (k, v.to_string())).collect()
        }
        _ => vec![],
    }
}

pub fn from_pairs<T, S>(map: HashMap<String, String, S>) -> serde_json::Result<T>
where
    T: DeserializeOwned,
    S: BuildHasher,
{
    let json_map = map
        .into_iter()
        .map(|(k, v)| {
            (
                k,
                serde_json::from_str(&v)
                    .unwrap_or_else(|_| panic!("Failed to parse Redis value as JSON: {v}")),
            )
        })
        .collect();

    let value = serde_json::Value::Object(json_map);
    serde_json::from_value(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        pairs
            .iter()
            .map(|(k, v)| {
                (
                    axum::http::HeaderName::from_static(k),
                    axum::http::HeaderValue::from_static(v),
                )
            })
            .collect()
    }

    #[test]
    fn client_cannot_forge_its_address() {
        let forged = headers(&[("x-forwarded-for", "1.1.1.1, 8.8.8.8")]);
        assert_eq!(client_ip(&forged).as_deref(), Some("8.8.8.8"));

        let real = headers(&[("x-forwarded-for", "1.1.1.1"), ("x-real-ip", "8.8.8.8")]);
        assert_eq!(client_ip(&real).as_deref(), Some("8.8.8.8"));

        assert_eq!(client_ip(&headers(&[("x-forwarded-for", "nope")])), None);
    }
}
