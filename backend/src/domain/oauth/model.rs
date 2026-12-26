use std::fmt::Display;

use uuid::Uuid;

use crate::domain::account::model::UserRole;

#[derive(Debug)]
pub enum Providers {
    Yandex,
    Github,
}

/// Account already registered with the email an OAuth provider returned.
#[derive(Debug, Clone, Copy)]
pub struct ExistingAccount {
    pub id: Uuid,
    pub email_verified: bool,
}

/// Outcome of an OAuth sign-in.
#[derive(Debug, Clone, Copy)]
pub struct OAuthLogin {
    pub user_id: Uuid,
    /// The account had been registered by someone who never confirmed the
    /// email; everything they had access to must be revoked.
    pub claimed: bool,
}

#[derive(Debug)]
pub struct OAuth {
    pub client_id: String,
    pub username: String,
    pub email: String,
    pub avatar_url: String,
    pub provider: Providers,
}

pub struct OAuthUser {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub role: UserRole,
    pub avatar_url: String,
    pub provider: Providers,
    pub provider_user_id: String,
}

impl From<OAuth> for OAuthUser {
    fn from(value: OAuth) -> Self {
        Self {
            id: Uuid::new_v4(),
            username: value.username,
            email: value.email,
            role: UserRole::Student,
            avatar_url: value.avatar_url,
            provider: value.provider,
            provider_user_id: value.client_id,
        }
    }
}

impl Display for Providers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Yandex => f.write_str("Yandex"),
            Self::Github => f.write_str("Github"),
        }
    }
}
