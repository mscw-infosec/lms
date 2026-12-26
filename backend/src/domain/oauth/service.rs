use std::sync::Arc;

use async_trait::async_trait;
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tower_cookies::Cookies;
use url::Url;

use super::{
    model::{OAuth, OAuthLogin, OAuthUser},
    repository::OAuthRepository,
};
use crate::{errors::LMSError, infrastructure::s3::S3, repo, utils::generate_random_string};

#[derive(Deserialize, Debug)]
pub struct AccessTokenResponse {
    pub access_token: String,
    pub scope: Option<String>,
    pub token_type: String,
}

#[async_trait]
pub trait OAuthProvider {
    fn url(&self, state: String, code_challenge: String) -> Url;
    async fn get_user(&self, code: String, code_verifier: String) -> Result<OAuth, LMSError>;
}

#[derive(Clone)]
pub struct OAuthService {
    repo: repo!(OAuthRepository),
    s3: repo!(S3),
}

impl OAuthService {
    pub const fn new(repo: repo!(OAuthRepository), s3: repo!(S3)) -> Self {
        Self { repo, s3 }
    }

    pub async fn save_user(&self, mut oauth_user: OAuth) -> Result<OAuthLogin, LMSError> {
        // Providers may answer without an email (Yandex accounts without one,
        // GitHub without a primary address). Email is what links an OAuth
        // identity to an account, so an empty one would merge every such user
        // into the same account - refuse instead.
        oauth_user.email = oauth_user.email.trim().to_string();
        if oauth_user.email.is_empty() {
            return Err(LMSError::EmailMissing);
        }

        if let Some(account) = self.repo.find_by_email(&oauth_user.email).await? {
            // Anyone can register with someone else's email and wait for the
            // owner to sign in through a provider. Without this the two would
            // end up sharing the account.
            let claimed = !account.email_verified;
            if claimed {
                self.repo.claim_unverified(account.id).await?;
            }
            self.repo.add_provider(account.id, oauth_user).await?;
            return Ok(OAuthLogin {
                user_id: account.id,
                claimed,
            });
        }

        let user: OAuthUser = oauth_user.into();
        let user_id = user.id;
        let avatar_url = user.avatar_url.clone();

        self.repo.create_user_with_provider(&user).await?;

        self.s3
            .save_from_url(&format!("avatars/{user_id}"), &avatar_url)
            .await?;

        Ok(OAuthLogin {
            user_id,
            claimed: false,
        })
    }

    pub fn generate() -> (String, String, String) {
        let state_str = generate_random_string(32);
        let code_verifier = generate_random_string(64);

        let code_challenge = {
            let hash = Sha256::digest(&code_verifier);
            BASE64_URL_SAFE_NO_PAD.encode(hash)
        };

        (state_str, code_verifier, code_challenge)
    }

    pub fn parse_cookies(cookies: &Cookies) -> Result<(String, String), LMSError> {
        let state = cookies
            .get("oauth_state")
            .map(|x| x.value().to_string())
            .ok_or(LMSError::Forbidden(
                "No `oauth_state` cookie was found".to_string(),
            ))?;

        let code_verifier = cookies
            .get("code_verifier")
            .map(|x| x.value().to_string())
            .ok_or(LMSError::Forbidden(
                "No `code_verifier` cookie was found".to_string(),
            ))?;

        Ok((state, code_verifier))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::oauth::model::{ExistingAccount, Providers},
        gen_openapi::DummyRepository,
    };

    fn oauth_user(email: &str) -> OAuth {
        OAuth {
            client_id: "42".to_string(),
            username: "someone".to_string(),
            email: email.to_string(),
            avatar_url: String::new(),
            provider: Providers::Yandex,
        }
    }

    #[tokio::test]
    async fn refuses_blank_email_before_touching_accounts() {
        // the dummy repository fails every call, so reaching it would not
        // yield `EmailMissing`: no lookup or linking may happen for these
        let service = OAuthService::new(Arc::new(DummyRepository), Arc::new(DummyRepository));

        for email in ["", "   ", "\t\n"] {
            assert!(matches!(
                service.save_user(oauth_user(email)).await,
                Err(LMSError::EmailMissing)
            ));
        }
    }

    /// An account registered with a password for `someone@example.com`.
    struct Registered {
        email_verified: bool,
        claimed: std::sync::atomic::AtomicBool,
    }

    #[async_trait]
    impl OAuthRepository for Registered {
        async fn find_by_email(&self, _: &str) -> Result<Option<ExistingAccount>, LMSError> {
            Ok(Some(ExistingAccount {
                id: uuid::Uuid::nil(),
                email_verified: self.email_verified,
            }))
        }
        async fn create_user_with_provider(&self, _: &OAuthUser) -> Result<(), LMSError> {
            Err(LMSError::ServerError("must not create a user".to_string()))
        }
        async fn add_provider(&self, _: uuid::Uuid, _: OAuth) -> Result<(), LMSError> {
            Ok(())
        }
        async fn claim_unverified(&self, _: uuid::Uuid) -> Result<(), LMSError> {
            self.claimed
                .store(true, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        }
    }

    #[tokio::test]
    async fn only_unverified_accounts_are_taken_from_their_registrant() {
        for email_verified in [false, true] {
            let repo = Arc::new(Registered {
                email_verified,
                claimed: false.into(),
            });
            let service = OAuthService::new(repo.clone(), Arc::new(DummyRepository));
            let login = service
                .save_user(oauth_user("someone@example.com"))
                .await
                .expect("login");

            assert_eq!(login.claimed, !email_verified);
            assert_eq!(
                repo.claimed.load(std::sync::atomic::Ordering::Relaxed),
                !email_verified
            );
        }
    }
}
