use futures::{StreamExt, TryStreamExt, stream};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde::de::DeserializeOwned;

use crate::{
    domain::task::model::{CtfdUserDetailsResponse, CtfdUsersReponse},
    errors::Result,
    utils::send_and_parse,
};

/// How many user cards are requested from `CTFd` at once.
const CONCURRENT_LOOKUPS: usize = 8;

/// Finds the `CTFd` user registered with exactly this email.
///
/// `CTFd` can only search by substring, so for `van@example.com` it also returns
/// `ivan@example.com`. The search results carry no emails, hence each candidate
/// is checked by its own card: taking a wrong one would credit somebody else's
/// solves.
pub async fn find_user_id(
    client: &reqwest::Client,
    api_url: &str,
    token: &str,
    email: &str,
) -> Result<Option<i32>> {
    let wanted = email.trim().to_lowercase();
    if wanted.is_empty() {
        return Ok(None);
    }

    let mut page = Some(1);
    while let Some(current) = page {
        let found: CtfdUsersReponse = get(
            client
                .get(format!("{api_url}/users"))
                .query(&[("view", "admin"), ("field", "email"), ("q", &wanted)])
                .query(&[("page", current)]),
            token,
            "CTFd user search",
        )
        .await?;

        let mut cards = stream::iter(found.data)
            .map(|user| {
                get::<CtfdUserDetailsResponse>(
                    client.get(format!("{api_url}/users/{}", user.id)),
                    token,
                    "CTFd user card",
                )
            })
            .buffer_unordered(CONCURRENT_LOOKUPS);

        while let Some(card) = cards.try_next().await? {
            if card.data.email.trim().to_lowercase() == wanted {
                return Ok(Some(card.data.id));
            }
        }

        page = found.meta.pagination.next.filter(|next| *next > current);
    }

    Ok(None)
}

async fn get<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    token: &str,
    context: &str,
) -> Result<T> {
    send_and_parse(
        request
            .header(CONTENT_TYPE, "application/json")
            .header(AUTHORIZATION, format!("Token {token}")),
        context,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        extract::{Path, Query},
        routing::get,
    };
    use serde_json::{Value, json};
    use std::collections::HashMap;

    const USERS: [(usize, &str); 4] = [
        (1, "ivan@example.com"),
        (2, "stepvan@example.com"),
        (3, "Van@Example.com"),
        (4, "a&field=name@example.com"),
    ];

    /// Same contract as `CTFd`: substring search without emails in the results,
    /// one user per page to exercise pagination.
    async fn search(Query(query): Query<HashMap<String, String>>) -> Json<Value> {
        assert_eq!(query["field"], "email");
        let page: usize = query["page"].parse().expect("page");
        let ids: Vec<usize> = USERS
            .iter()
            .filter(|(_, email)| email.to_lowercase().contains(&query["q"]))
            .map(|(id, _)| *id)
            .collect();
        let data: Vec<Value> = ids
            .get(page - 1)
            .map(|id| json!({ "id": id, "name": "user" }))
            .into_iter()
            .collect();
        let next = (page < ids.len()).then_some(page + 1);
        Json(json!({
            "success": true,
            "meta": { "pagination": { "total": ids.len(), "next": next } },
            "data": data,
        }))
    }

    async fn card(Path(id): Path<usize>) -> Json<Value> {
        let (_, email) = USERS[id - 1];
        Json(json!({ "success": true, "data": { "id": id, "email": email } }))
    }

    #[tokio::test]
    async fn only_the_exact_email_matches() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("addr"));
        let router = Router::new()
            .route("/users", get(search))
            .route("/users/{id}", get(card));
        tokio::spawn(async move { axum::serve(listener, router).await });

        let client = reqwest::Client::new();
        for (email, expected) in [
            ("van@example.com", Some(3)),
            ("ivan@example.com", Some(1)),
            ("n@example.com", None),
            ("nobody@example.com", None),
            ("a&field=name@example.com", Some(4)),
            ("", None),
        ] {
            let found = find_user_id(&client, &url, "token", email)
                .await
                .expect("lookup");
            assert_eq!(found, expected, "{email}");
        }
    }

    /// Run by hand against a real `CTFd`: set `CTFD_TEST_URL`,
    /// `CTFD_TEST_TOKEN`, `CTFD_TEST_EMAIL` and `CTFD_TEST_ID` (empty = absent).
    #[tokio::test]
    #[ignore = "needs a running CTFd"]
    async fn matches_on_a_real_ctfd() {
        let var = |name: &str| std::env::var(name).expect("variable");
        let found = find_user_id(
            &reqwest::Client::new(),
            &var("CTFD_TEST_URL"),
            &var("CTFD_TEST_TOKEN"),
            &var("CTFD_TEST_EMAIL"),
        )
        .await
        .expect("lookup");
        assert_eq!(found, var("CTFD_TEST_ID").parse().ok());
    }
}
