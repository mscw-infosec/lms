use crate::{errors::LMSError, utils::generate_random_string};

pub struct Argon;

impl Argon {
    pub fn hash_password(password: &[u8]) -> Result<String, LMSError> {
        let config = argon2::Config::owasp2();
        let salt = generate_random_string(16);

        argon2::hash_encoded(password, salt.as_bytes(), &config).map_err(LMSError::HashingError)
    }

    /// Whether the hash was made with the old, much weaker Argon2i settings.
    #[must_use]
    pub fn needs_rehash(hash: &str) -> bool {
        !hash.starts_with("$argon2id$")
    }

    pub fn verify(password: &[u8], hash: &str) -> Result<bool, LMSError> {
        argon2::verify_encoded(hash, password).map_err(LMSError::HashingError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_hashes_still_verify_and_are_upgraded() {
        let old = argon2::hash_encoded(b"password", b"somesalt", &argon2::Config::original())
            .expect("hash");
        assert!(Argon::verify(b"password", &old).expect("verify"));
        assert!(Argon::needs_rehash(&old));

        let new = Argon::hash_password(b"password").expect("hash");
        assert!(Argon::verify(b"password", &new).expect("verify"));
        assert!(!Argon::verify(b"other", &new).expect("verify"));
        assert!(!Argon::needs_rehash(&new));
    }
}
