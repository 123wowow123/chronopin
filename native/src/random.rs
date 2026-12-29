use axum::http::StatusCode;
use rand::{RngCore, rngs::OsRng};

pub(crate) fn bytes<const N: usize>() -> Result<[u8; N], StatusCode> {
    let mut buffer = [0; N];
    OsRng
        .try_fill_bytes(&mut buffer)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(buffer)
}

pub(crate) fn uuid() -> Result<String, StatusCode> {
    let mut bytes = bytes::<16>()?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let s = hex::encode(bytes);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_has_version_four_and_rfc_variant() {
        let id = uuid().unwrap();
        let parts: Vec<_> = id.split('-').collect();
        assert_eq!(
            parts.iter().map(|s| s.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(parts[2].starts_with('4'));
        assert!(matches!(parts[3].as_bytes()[0], b'8' | b'9' | b'a' | b'b'));
    }
}
