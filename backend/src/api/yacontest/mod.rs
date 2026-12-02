pub mod routes;
use routes::*;

use std::sync::Arc;

use axum_macros::FromRef;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{domain::yacontest::service::YaContestService, infrastructure::jwt::JWT};

#[derive(FromRef, Clone)]
pub struct YaContestState {
    pub yacontest_service: YaContestService,
    pub jwt: Arc<JWT>,
}

pub fn configure(yacontest_service: YaContestService, jwt: Arc<JWT>) -> OpenApiRouter {
    let state = YaContestState {
        yacontest_service,
        jwt,
    };

    OpenApiRouter::new()
        .routes(routes!(get_account))
        .routes(routes!(list_accounts))
        .routes(routes!(import_accounts))
        .routes(routes!(assign_account, unassign_account))
        .with_state(state)
}
