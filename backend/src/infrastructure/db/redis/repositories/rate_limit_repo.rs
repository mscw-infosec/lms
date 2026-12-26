use async_trait::async_trait;
use redis::Script;

use crate::{
    domain::rate_limit::repository::RateLimitRepository, errors::Result,
    infrastructure::db::redis::RepositoryRedis,
};

/// Increment and expiry have to be atomic: a counter left without a TTL would
/// lock its subject out forever.
const HIT_SCRIPT: &str = r"
local hits = redis.call('INCR', KEYS[1])
if hits == 1 then
    redis.call('EXPIRE', KEYS[1], ARGV[1])
end
return {hits, redis.call('TTL', KEYS[1])}
";

#[async_trait]
impl RateLimitRepository for RepositoryRedis {
    async fn hit(&self, key: &str, window_secs: u64) -> Result<(u64, u64)> {
        let mut conn = self.conn();
        let (hits, ttl): (u64, i64) = Script::new(HIT_SCRIPT)
            .key(key)
            .arg(window_secs)
            .invoke_async(&mut conn)
            .await?;

        Ok((hits, u64::try_from(ttl).unwrap_or(window_secs).max(1)))
    }
}
