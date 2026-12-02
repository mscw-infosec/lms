use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};

use crate::{
    api::yacontest::YaContestState,
    domain::account::model::UserRole,
    dto::yacontest::{
        AssignYaContestAccountRequestDTO, ImportYaContestAccountsRequestDTO,
        ImportYaContestAccountsResponseDTO, YaContestAccountDTO, YaContestAccountsPageDTO,
        YaContestAccountsQuery,
    },
    errors::LMSError,
    infrastructure::jwt::AccessTokenClaim,
    utils::{ValidatedJson, ValidatedQuery},
};

fn require_admin(role: UserRole) -> Result<(), LMSError> {
    if role == UserRole::Admin {
        return Ok(());
    }

    Err(LMSError::Forbidden(
        "Only admins can manage Yandex Contest accounts".to_string(),
    ))
}

/// Get the caller's Yandex Contest account, handing out a free one from the pool on first request.
#[utoipa::path(
    get,
    tag = "Yandex Contest",
    path = "/account",
    responses(
        (status = 200, body = YaContestAccountDTO, description = "Assigned Yandex Contest account"),
        (status = 401, description = "No auth data found"),
        (status = 404, description = "No free Yandex Contest accounts left")
    ),
    security(("BearerAuth" = []))
)]
pub async fn get_account(
    claims: AccessTokenClaim,
    State(state): State<YaContestState>,
) -> Result<Json<YaContestAccountDTO>, LMSError> {
    let account = state
        .yacontest_service
        .get_or_assign_account(claims.sub)
        .await?;
    Ok(Json(account.into()))
}

/// List the pool of Yandex Contest accounts. Admin only.
#[utoipa::path(
    get,
    tag = "Yandex Contest",
    path = "/accounts",
    params(
        ("limit" = i64, Query, description = "Page size (1..=500)"),
        ("offset" = i64, Query),
        ("assigned" = Option<bool>, Query, description = "true - only assigned, false - only free"),
        ("search" = Option<String>, Query, description = "Substring match on login, user email or name")
    ),
    responses(
        (status = 200, body = YaContestAccountsPageDTO, description = "Page of accounts"),
        (status = 400, description = "Invalid query"),
        (status = 401, description = "No auth data found"),
        (status = 403, description = "Only admins can manage Yandex Contest accounts")
    ),
    security(("BearerAuth" = []))
)]
pub async fn list_accounts(
    claims: AccessTokenClaim,
    State(state): State<YaContestState>,
    ValidatedQuery(query): ValidatedQuery<YaContestAccountsQuery>,
) -> Result<Json<YaContestAccountsPageDTO>, LMSError> {
    require_admin(claims.role)?;
    let (rows, matched) = state
        .yacontest_service
        .list_accounts(query.limit, query.offset, query.assigned, query.search)
        .await?;
    let pool = state.yacontest_service.accounts_stats().await?;
    Ok(Json(YaContestAccountsPageDTO {
        total: pool.total,
        free: pool.free,
        matched,
        items: rows.into_iter().map(Into::into).collect(),
    }))
}

/// Import the logins/passwords file exported from Yandex Contest. Existing logins get their
/// passwords updated. Admin only.
#[utoipa::path(
    post,
    tag = "Yandex Contest",
    path = "/accounts/import",
    request_body = ImportYaContestAccountsRequestDTO,
    responses(
        (status = 200, body = ImportYaContestAccountsResponseDTO, description = "Accounts imported"),
        (status = 400, description = "Malformed file"),
        (status = 401, description = "No auth data found"),
        (status = 403, description = "Only admins can manage Yandex Contest accounts")
    ),
    security(("BearerAuth" = []))
)]
pub async fn import_accounts(
    claims: AccessTokenClaim,
    State(state): State<YaContestState>,
    ValidatedJson(payload): ValidatedJson<ImportYaContestAccountsRequestDTO>,
) -> Result<Json<ImportYaContestAccountsResponseDTO>, LMSError> {
    require_admin(claims.role)?;
    let import = state
        .yacontest_service
        .import_accounts(&payload.content)
        .await?;
    let pool = state.yacontest_service.accounts_stats().await?;
    Ok(Json(ImportYaContestAccountsResponseDTO {
        imported: import.inserted,
        updated: import.updated,
        total: pool.total,
        free: pool.free,
    }))
}

/// Assign an account to a user manually. Admin only.
#[utoipa::path(
    put,
    tag = "Yandex Contest",
    path = "/accounts/{login}/assignment",
    params(("login" = String, Path)),
    request_body = AssignYaContestAccountRequestDTO,
    responses(
        (status = 204, description = "Account assigned"),
        (status = 401, description = "No auth data found"),
        (status = 403, description = "Only admins can manage Yandex Contest accounts"),
        (status = 404, description = "Account or user not found"),
        (status = 409, description = "Account is taken or the user already has another account")
    ),
    security(("BearerAuth" = []))
)]
pub async fn assign_account(
    claims: AccessTokenClaim,
    Path(login): Path<String>,
    State(state): State<YaContestState>,
    ValidatedJson(payload): ValidatedJson<AssignYaContestAccountRequestDTO>,
) -> Result<StatusCode, LMSError> {
    require_admin(claims.role)?;
    state
        .yacontest_service
        .assign_account(&login, payload.user_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Release an account back to the pool. Admin only.
#[utoipa::path(
    delete,
    tag = "Yandex Contest",
    path = "/accounts/{login}/assignment",
    params(("login" = String, Path)),
    responses(
        (status = 204, description = "Account released"),
        (status = 401, description = "No auth data found"),
        (status = 403, description = "Only admins can manage Yandex Contest accounts"),
        (status = 404, description = "Account not found")
    ),
    security(("BearerAuth" = []))
)]
pub async fn unassign_account(
    claims: AccessTokenClaim,
    Path(login): Path<String>,
    State(state): State<YaContestState>,
) -> Result<StatusCode, LMSError> {
    require_admin(claims.role)?;
    state.yacontest_service.unassign_account(&login).await?;
    Ok(StatusCode::NO_CONTENT)
}
