use std::{
    net::{IpAddr, Ipv6Addr},
    sync::Arc,
};

use sha2::{Digest, Sha256};
use tracing::warn;

use super::repository::RateLimitRepository;
use crate::{
    errors::{LMSError, Result},
    repo,
};

/// At most `max` hits per `window_secs`, counted separately for every subject.
pub struct Limit {
    pub name: &'static str,
    pub max: u64,
    pub window_secs: u64,
}

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;

// Per-IP limits are deliberately loose: a whole class often shares one address.
// The strict limits are the ones tied to a mailbox or an account.

/// Everything under the auth-related routers.
pub const AUTH_PER_IP: Limit = Limit {
    name: "auth:ip",
    max: 600,
    window_secs: MINUTE,
};
pub const LOGIN_PER_IP: Limit = Limit {
    name: "login:ip",
    max: 200,
    window_secs: 15 * MINUTE,
};
pub const LOGIN_PER_EMAIL: Limit = Limit {
    name: "login:email",
    max: 20,
    window_secs: 15 * MINUTE,
};
pub const REGISTER_PER_IP: Limit = Limit {
    name: "register:ip",
    max: 100,
    window_secs: HOUR,
};
pub const PASSWORD_RESET_PER_IP: Limit = Limit {
    name: "password-reset:ip",
    max: 50,
    window_secs: HOUR,
};
pub const PASSWORD_RESET_PER_EMAIL: Limit = Limit {
    name: "password-reset:email",
    max: 3,
    window_secs: HOUR,
};
pub const VERIFICATION_EMAIL_PER_USER: Limit = Limit {
    name: "verification-email:user",
    max: 5,
    window_secs: HOUR,
};

#[derive(Clone)]
pub struct RateLimiter {
    repo: repo!(RateLimitRepository),
    by_ip: bool,
}

impl RateLimiter {
    pub fn new(repo: repo!(RateLimitRepository), by_ip: bool) -> Self {
        Self { repo, by_ip }
    }

    pub async fn check(&self, limit: &Limit, subject: &str) -> Result<()> {
        // hashed so that emails don't end up in Redis keys and length is bounded
        let key = format!(
            "ratelimit:{}:{:x}",
            limit.name,
            Sha256::digest(subject.as_bytes())
        );
        let (hits, retry_after) = self.repo.hit(&key, limit.window_secs).await?;

        if hits > limit.max {
            warn!(limit = limit.name, hits, "rate limit exceeded");
            return Err(LMSError::TooManyRequests { retry_after });
        }
        Ok(())
    }

    /// Per-address limit. Skipped when the address is unknown or internal: the
    /// latter means the proxy hides the real client, and counting it would
    /// make all users share a single limit.
    pub async fn check_ip(&self, limit: &Limit, ip: Option<&str>) -> Result<()> {
        if !self.by_ip {
            return Ok(());
        }
        let Some(subject) = ip.and_then(ip_subject) else {
            return Ok(());
        };
        self.check(limit, &subject).await
    }
}

/// What a client is counted by: the address itself for IPv4, the /64 network
/// for IPv6 (a single client usually owns all of it).
fn ip_subject(raw: &str) -> Option<String> {
    let ip = raw.trim().parse::<IpAddr>().ok()?.to_canonical();
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            let shared_nat = a == 100 && (64..128).contains(&b);
            let internal = v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || shared_nat;
            (!internal).then(|| v4.to_string())
        }
        IpAddr::V6(v6) => {
            let internal = v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_unique_local()
                || v6.is_unicast_link_local();
            let network = Ipv6Addr::from_bits(v6.to_bits() & !u128::from(u64::MAX));
            (!internal).then(|| format!("{network}/64"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::{collections::HashMap, sync::Mutex};

    #[derive(Default)]
    struct InMemory(Mutex<HashMap<String, u64>>);

    #[async_trait]
    impl RateLimitRepository for InMemory {
        async fn hit(&self, key: &str, window_secs: u64) -> Result<(u64, u64)> {
            let mut hits = self.0.lock().expect("lock");
            let count = hits.entry(key.to_string()).or_default();
            *count += 1;
            Ok((*count, window_secs))
        }
    }

    const LIMIT: Limit = Limit {
        name: "test",
        max: 2,
        window_secs: 60,
    };

    #[tokio::test]
    async fn blocks_only_the_subject_over_the_limit() {
        let limiter = RateLimiter::new(Arc::new(InMemory::default()), true);

        assert!(limiter.check(&LIMIT, "a").await.is_ok());
        assert!(limiter.check(&LIMIT, "a").await.is_ok());
        assert!(matches!(
            limiter.check(&LIMIT, "a").await,
            Err(LMSError::TooManyRequests { retry_after: 60 })
        ));
        assert!(limiter.check(&LIMIT, "b").await.is_ok());
    }

    #[test]
    fn internal_addresses_are_not_counted() {
        for ip in [
            "10.0.0.1",
            "192.168.1.1",
            "127.0.0.1",
            "100.64.0.1",
            "::1",
            "fd00::1",
            "x",
        ] {
            assert_eq!(ip_subject(ip), None, "{ip}");
        }
        assert_eq!(ip_subject("8.8.8.8").as_deref(), Some("8.8.8.8"));
        assert_eq!(ip_subject("::ffff:8.8.8.8").as_deref(), Some("8.8.8.8"));
        assert_eq!(ip_subject("2a02:6b8::1:2:3:4"), ip_subject("2a02:6b8::9"));
    }
}
