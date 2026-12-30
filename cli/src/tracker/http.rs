//! The small JSON-over-HTTPS client every REST and GraphQL backend shares.

use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::time::Duration;

/// A base URL plus the headers every request carries (auth, API version…).
pub(crate) struct Http {
    /// Names the service in errors, e.g. "Kan".
    service: &'static str,
    base: String,
    headers: Vec<(&'static str, String)>,
    agent: ureq::Agent,
}

impl Http {
    pub(crate) fn new(service: &'static str, base: impl Into<String>, headers: Vec<(&'static str, String)>) -> Self {
        // A cloud session reaches the internet only through the proxy its environment names.
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).try_proxy_from_env(crate::cloud::in_cloud()).build();
        Self { service, base: base.into().trim_end_matches('/').to_owned(), headers, agent }
    }

    fn request(&self, method: &str, path: &str, query: &[(&str, &str)]) -> ureq::Request {
        let mut request = self.agent.request(method, &format!("{}{path}", self.base));
        for (name, value) in &self.headers {
            request = request.set(name, value);
        }
        for (name, value) in query {
            request = request.query(name, value);
        }
        request
    }

    /// `GET path?query`.
    pub(crate) fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.read(self.request("GET", path, query).call(), "GET", path)
    }

    /// `method path` with a JSON body, or none.
    pub(crate) fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
        let request = self.request(method, path, &[]);
        let response = match body {
            Some(body) => request.send_json(body.clone()),
            None => request.call(),
        };
        self.read(response, method, path)
    }

    /// The response's JSON; `null` for an empty body (e.g. 204). Errors keep the service's own
    /// message, cut to 300 characters.
    fn read(&self, response: Result<ureq::Response, ureq::Error>, method: &str, path: &str) -> Result<Value> {
        let service = self.service;
        match response {
            Ok(response) => {
                let text = response.into_string().with_context(|| format!("{service} sent an unreadable answer to {method} {path}"))?;
                if text.trim().is_empty() {
                    Ok(Value::Null)
                } else {
                    serde_json::from_str(&text).with_context(|| format!("{service} returned unreadable JSON for {method} {path}"))
                }
            }
            Err(ureq::Error::Status(code, response)) => {
                let body = response.into_string().unwrap_or_default();
                let message = serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|json| json["message"].as_str().map(ToOwned::to_owned))
                    .unwrap_or(body);
                let message = message.chars().take(300).collect();
                Err(StatusError { service, code, request: format!("{method} {path}"), message }.into())
            }
            Err(error) => bail!("can't reach {service} ({method} {path}): {error}"),
        }
    }
}

/// A request the service answered with an error status.
#[derive(Debug)]
pub(crate) struct StatusError {
    service: &'static str,
    pub(crate) code: u16,
    request: String,
    message: String,
}

impl std::fmt::Display for StatusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} answered {} for {}: {}", self.service, self.code, self.request, self.message)
    }
}

impl std::error::Error for StatusError {}

/// The HTTP status of a failed request, if the service answered one (e.g. to treat 404 as "absent").
pub(crate) fn status_of(error: &anyhow::Error) -> Option<u16> {
    error.downcast_ref::<StatusError>().map(|error| error.code)
}
