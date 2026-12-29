use super::*;
use std::time::Duration;
use url::Url;
pub(crate) struct Admin {
    base: Url,
    client: reqwest::Client,
    token: String,
}
pub(crate) fn origin(base: &str) -> Result<Url> {
    let u = Url::parse(base)?;
    let local = matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !(u.scheme() == "https" || u.scheme() == "http" && local)
        || !u.username().is_empty()
        || u.password().is_some()
        || u.path() != "/"
        || u.fragment().is_some()
        || u.query().is_some()
    {
        return Err("Expected HTTPS API origin or a local development server".into());
    }
    Ok(u)
}
impl Admin {
    pub(crate) fn new(base: &str, token: Option<String>) -> Result<Self> {
        let token = token
            .or_else(|| env::var("CHRONOPIN_ADMIN_TOKEN").ok())
            .ok_or("Provide --token-file or CHRONOPIN_ADMIN_TOKEN")?;
        let token = token.trim();
        if token.is_empty() || token.contains(char::is_whitespace) {
            return Err("Invalid token".into());
        }
        Ok(Self {
            base: origin(base)?,
            token: token.into(),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(45))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        })
    }
    fn target(&self, path: &str) -> Result<Url> {
        if !path.starts_with("/api/") || path.contains('\\') {
            return Err("Invalid API path".into());
        }
        let u = self.base.join(path)?;
        if u.origin() != self.base.origin()
            || !u.path().starts_with("/api/")
            || u.fragment().is_some()
        {
            return Err("Unexpected API target".into());
        }
        Ok(u)
    }
    pub(crate) async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value> {
        if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("Network disabled".into());
        }
        let target = self.target(path)?;
        let mut request = self
            .client
            .request(method.parse()?, target)
            .bearer_auth(&self.token);
        if let Some(data) = body {
            request = request.json(data)
        }
        let mut result = request.send().await?;
        if !result.status().is_success() {
            return Err(format!(
                "{method} {} returned {}",
                result.url().path(),
                result.status()
            )
            .into());
        }
        let mut bytes = vec![];
        while let Some(chunk) = result.chunk().await? {
            if bytes.len() + chunk.len() > 32 * 1024 * 1024 {
                return Err("Oversized API response".into());
            }
            bytes.extend_from_slice(&chunk)
        }
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_slice(&bytes)?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_targets() {
        for invalid in [
            "http://example.org",
            "https://me@example.org",
            "https://example.org/api",
            "https://example.org?q=1",
        ] {
            assert!(origin(invalid).is_err())
        }
        let api = Admin::new("http://localhost:3000", Some("test".into())).unwrap();
        assert!(api.target("/api/pins/123").is_ok());
        for bad in [
            "//example.org",
            "/api/../token",
            "/api/%2e%2e/token",
            "/x",
            "/api/x#fragment",
        ] {
            assert!(api.target(bad).is_err())
        }
    }
}
