// Also compiled into the operator client. A fresh challenge distinguishes the
// answering build and replica even through a cache. This is not authentication.
pub(crate) const HEADER: &str = "x-chronopin-release";
pub(crate) const QUERY: &str = "rollout_check";
pub(crate) fn marker(revision: &str, slot: &str, nonce: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    if revision.len() != 40
        || !revision.bytes().all(|b| b.is_ascii_hexdigit())
        || !matches!(slot, "primary" | "standby")
        || nonce.len() != 32
        || !nonce.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    Some(hex::encode(Sha256::digest(format!(
        "{revision}/{slot}/{nonce}"
    ))))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn challenge_requires_identified_build_and_replica() {
        let rev = "a".repeat(40);
        let n = "b".repeat(32);
        assert!(marker("", "primary", &n).is_none());
        assert!(marker(&rev, "", &n).is_none());
        assert!(marker(&rev, "primary", "bad").is_none());
        let m = marker(&rev, "primary", &n).unwrap();
        assert_ne!(m, marker(&rev, "standby", &n).unwrap());
        assert_ne!(m, marker(&rev, "primary", &"c".repeat(32)).unwrap());
    }
}
