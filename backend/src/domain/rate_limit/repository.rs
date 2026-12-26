use async_trait::async_trait;
use impl_unimplemented::impl_unimplemented;

use crate::{errors::Result, gen_openapi::DummyRepository};

#[impl_unimplemented(DummyRepository)]
#[async_trait]
pub trait RateLimitRepository {
    /// Counts one more hit on `key` and returns the number of hits in the
    /// current window along with the seconds left until the window resets.
    async fn hit(&self, key: &str, window_secs: u64) -> Result<(u64, u64)>;
}
