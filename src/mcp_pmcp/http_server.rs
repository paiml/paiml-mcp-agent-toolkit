//! Streamable-HTTP MCP transport (EV-6, #999).
//!
//! Serves the same tool surface as the stdio server — `build_server` is shared,
//! so "which tools does pmat advertise" keeps one answer — over pmcp's
//! `StreamableHttpServer`.
//!
//! # Why streamable HTTP specifically
//!
//! The Google Antigravity Agent registers remote MCP servers as
//! `{"type": "mcp_server", "name": ..., "url": ...}` and supports **streamable
//! HTTP only** — SSE is explicitly unsupported — so stdio cannot reach it. Its
//! egress proxy also blocks loopback, so the endpoint has to be a reachable
//! allowlisted host rather than `localhost`.
//!
//! # It fails closed
//!
//! [`serve`] REFUSES TO START without a token. That is deliberate and it is the
//! whole point of the module: pmcp's HTTP layer calls
//! `server.get_auth_provider()` and, when there is none, falls through to
//! `extract_auth_from_proxy_headers` and returns `Ok(None)` — i.e. it serves
//! every request. A naive wiring would satisfy the sentence "unauthenticated
//! request → 401" in a ticket while doing the opposite in production, because
//! nothing would ever be unauthenticated. Requiring the token at construction
//! makes that state unreachable rather than merely discouraged.

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{bail, Result};
use pmcp::server::auth::{AuthContext, AuthProvider};

/// Environment variable carrying the bearer token.
///
/// A token belongs in the environment, not in a flag: an argument is visible in
/// `ps` and lands in shell history. On Antigravity the bearer is injected at the
/// egress proxy via `network.allowlist[].transform`, so it never sits inside the
/// sandbox at all — that is the sovereign-safe shape and this variable is the
/// server's half of it.
pub const TOKEN_ENV: &str = "PMAT_MCP_HTTP_TOKEN";

/// Shortest token this will accept.
///
/// Not security theatre: the failure mode being prevented is a deployment that
/// sets `PMAT_MCP_HTTP_TOKEN=x`, passes its smoke test, and is effectively open.
///
/// Public so the help text and the generated-token path state the SAME floor
/// this constructor enforces. `serve --help` used to describe the minimum in
/// prose, which is how a documented number drifts from an enforced one.
pub const MIN_TOKEN_LEN: usize = 16;

/// Bearer-token auth over a single shared secret.
#[derive(Clone)]
pub struct BearerToken {
    token: Arc<String>,
}

impl BearerToken {
    /// Reject a token too short to be worth having.
    pub fn new(token: impl Into<String>) -> Result<Self> {
        let token = token.into();
        if token.len() < MIN_TOKEN_LEN {
            bail!(
                "{TOKEN_ENV} must be at least {MIN_TOKEN_LEN} characters; got {}",
                token.len()
            );
        }
        Ok(Self {
            token: Arc::new(token),
        })
    }

    /// Read the token from the environment.
    pub fn from_env() -> Result<Self> {
        match std::env::var(TOKEN_ENV) {
            Ok(t) => Self::new(t),
            // Exit code DECLARED, not inferred. This message used to reach
            // `ExitCode::ConfigurationError` (4) because the substring "config"
            // appears in "no auth provider is configured" — a clause about
            // pmcp's behaviour, in a message about a missing token. The help at
            // commands_enum/definition.rs:933 documents exit 4 as a contract,
            // so the code is kept and now stated here, where it cannot be
            // changed by editing prose.
            Err(_) => Err(crate::cli_exit::configuration_error(anyhow::anyhow!(
                "{TOKEN_ENV} is not set. `pmat serve` will not start an unauthenticated MCP \
                 endpoint: pmcp serves every request when no auth provider is configured, so \
                 starting without a token would publish the full tool surface to anyone who \
                 can reach the port."
            ))),
        }
    }

    /// Constant-time comparison.
    ///
    /// `==` on `String` short-circuits at the first differing byte, which leaks
    /// a matching prefix to anyone who can time the response. The cost here is
    /// nil and the alternative is a real, if unglamorous, oracle.
    fn matches(&self, candidate: &str) -> bool {
        let expected = self.token.as_bytes();
        let got = candidate.as_bytes();
        if expected.len() != got.len() {
            return false;
        }
        let mut diff = 0u8;
        for (a, b) in expected.iter().zip(got.iter()) {
            diff |= a ^ b;
        }
        diff == 0
    }
}

/// Redacted on purpose. `#[derive(Debug)]` would print the shared secret into
/// any log line, panic message or `expect` that formats this value — and the
/// test below formats it.
impl std::fmt::Debug for BearerToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BearerToken")
            .field("token", &"<redacted>")
            .finish()
    }
}

#[async_trait::async_trait]
impl AuthProvider for BearerToken {
    async fn validate_request(
        &self,
        authorization_header: Option<&str>,
    ) -> pmcp::error::Result<Option<AuthContext>> {
        // `None` here means "no credentials", and pmcp turns a validation error
        // into 401. Returning Ok(None) instead would be a pass.
        let header = authorization_header.ok_or_else(|| {
            pmcp::error::Error::Internal("missing Authorization header".to_string())
        })?;
        let presented = header.strip_prefix("Bearer ").ok_or_else(|| {
            pmcp::error::Error::Internal("Authorization header is not a Bearer token".to_string())
        })?;
        if !self.matches(presented.trim()) {
            return Err(pmcp::error::Error::Internal(
                "invalid bearer token".to_string(),
            ));
        }
        Ok(Some(AuthContext {
            subject: "pmat-mcp-http".to_string(),
            scopes: vec![],
            ..AuthContext::default()
        }))
    }

    fn auth_scheme(&self) -> &'static str {
        "Bearer"
    }

    fn is_required(&self) -> bool {
        true
    }
}

/// Liveness path. Needs no token: a probe cannot hold the secret, and the
/// answer says only that the process is serving.
pub const HEALTH_PATH: &str = "/healthz";

/// How long shutdown waits for requests in flight before giving up on them.
pub const DRAIN_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// How a [`serve_until`] server ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shutdown {
    /// Every request finished.
    Drained,
    /// Requests were still running when the drain limit passed.
    DrainLimitReached,
}

/// Start the streamable-HTTP MCP endpoint and run it until the task is aborted.
/// Returns the bound address and the server task.
///
/// Stateless by construction (`session_id_generator: None`): MCP revision
/// 2026-07-28 removes the initialize/initialized handshake and
/// `Mcp-Session-Id` entirely, and server-held session state is the pattern it
/// dropped. Starting stateless means the transport does not have to be
/// re-architected when pmat moves to that revision.
#[cfg(feature = "mcp-http")]
pub async fn serve(
    addr: SocketAddr,
    auth: BearerToken,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let endpoint = Endpoint::bind(addr, auth).await?;
    let bound = endpoint.bound;
    let task = tokio::spawn(async move {
        endpoint.run(std::future::pending(), DRAIN_LIMIT).await;
    });
    Ok((bound, task))
}

/// [`serve`], but stop when `shutdown` resolves: refuse new connections, end
/// open streams, and give running requests `drain_limit` to finish.
#[cfg(feature = "mcp-http")]
pub async fn serve_until(
    addr: SocketAddr,
    auth: BearerToken,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    drain_limit: std::time::Duration,
) -> Result<(SocketAddr, tokio::task::JoinHandle<Shutdown>)> {
    let endpoint = Endpoint::bind(addr, auth).await?;
    let bound = endpoint.bound;
    Ok((bound, tokio::spawn(endpoint.run(shutdown, drain_limit))))
}

/// A bound listener and the router it will serve.
#[cfg(feature = "mcp-http")]
struct Endpoint {
    bound: SocketAddr,
    listener: tokio::net::TcpListener,
    server: Arc<pmcp::Server>,
    app: axum::Router,
}

#[cfg(feature = "mcp-http")]
impl Endpoint {
    async fn bind(addr: SocketAddr, auth: BearerToken) -> Result<Self> {
        use pmcp::server::axum_router::{concurrent_router_with_config, RouterConfig};
        use pmcp::server::streamable_http_server::StreamableHttpServerConfig;

        let provider: Arc<dyn AuthProvider> = Arc::new(auth);
        let server = crate::mcp_pmcp::simple_unified_server::SimpleUnifiedServer::build_server(
            Some(provider),
        )
        .map_err(|e| anyhow::anyhow!("building the MCP tool surface failed: {e}"))?;
        let server = Arc::new(server);

        let config = RouterConfig {
            server_config: StreamableHttpServerConfig {
                session_id_generator: None, // stateless
                enable_json_response: true,
                ..Default::default()
            },
            ..Default::default()
        };
        // Added after pmcp's layers, so the Host check does not apply to it: a
        // container probe addresses the pod by IP.
        let app = concurrent_router_with_config(server.clone(), config)
            .route(HEALTH_PATH, axum::routing::get(|| async { "ok" }));

        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| anyhow::anyhow!("binding {addr} failed: {e}"))?;
        Ok(Self {
            bound: listener.local_addr()?,
            listener,
            server,
            app,
        })
    }

    async fn run(
        self,
        shutdown: impl std::future::Future<Output = ()> + Send + 'static,
        drain_limit: std::time::Duration,
    ) -> Shutdown {
        use std::future::IntoFuture;

        let server = self.server;
        let (draining_tx, draining) = tokio::sync::oneshot::channel();
        let serving = axum::serve(self.listener, self.app)
            .with_graceful_shutdown(async move {
                shutdown.await;
                // An open stream would otherwise hold the drain until its
                // client leaves.
                server.close_session_streams();
                server.close_subscription_streams();
                let _ = draining_tx.send(());
            })
            .into_future();

        tokio::select! {
            result = serving => {
                if let Err(e) = result {
                    tracing::error!("the MCP HTTP server failed: {e}");
                }
                Shutdown::Drained
            }
            () = async {
                let _ = draining.await;
                tokio::time::sleep(drain_limit).await;
            } => Shutdown::DrainLimitReached,
        }
    }
}

/// Resolves on Ctrl-C, or on SIGTERM where the platform has it.
#[cfg(feature = "mcp-http")]
pub async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::error!("cannot listen for Ctrl-C: {e}");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sigterm) => {
                sigterm.recv().await;
            }
            Err(e) => {
                tracing::error!("cannot listen for SIGTERM: {e}");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}

/// The build without the feature: say so rather than pretend.
#[cfg(not(feature = "mcp-http"))]
const NOT_COMPILED_IN: &str = "this pmat was built without the `mcp-http` feature, so the \
     streamable-HTTP MCP transport is not compiled in. Rebuild with `--features mcp-http`.";

/// The build without the feature: say so rather than pretend.
#[cfg(not(feature = "mcp-http"))]
pub async fn serve(
    _addr: SocketAddr,
    _auth: BearerToken,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    bail!(NOT_COMPILED_IN)
}

/// The build without the feature: say so rather than pretend.
#[cfg(not(feature = "mcp-http"))]
pub async fn serve_until(
    _addr: SocketAddr,
    _auth: BearerToken,
    _shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    _drain_limit: std::time::Duration,
) -> Result<(SocketAddr, tokio::task::JoinHandle<Shutdown>)> {
    bail!(NOT_COMPILED_IN)
}

/// Never resolves: this build has no server to stop.
#[cfg(not(feature = "mcp-http"))]
pub async fn shutdown_signal() {
    std::future::pending().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_token_is_refused() {
        assert!(
            BearerToken::new("tooshort").is_err(),
            "a token short enough to guess must not be accepted"
        );
        assert!(BearerToken::new("0123456789abcdef").is_ok());
    }

    /// The invariant: no token, no server. Asserted because the failure mode is
    /// silent — pmcp serves every request when no auth provider is configured,
    /// so a `serve` that started without one would look healthy and be open.
    #[test]
    fn without_a_token_the_server_refuses_to_start() {
        let saved = std::env::var(TOKEN_ENV).ok();
        std::env::remove_var(TOKEN_ENV);
        let got = BearerToken::from_env();
        if let Some(v) = saved {
            std::env::set_var(TOKEN_ENV, v);
        }
        let err = got.expect_err("must refuse without a token").to_string();
        assert!(
            err.contains("will not start an unauthenticated MCP endpoint"),
            "the error must say why, got: {err}"
        );
    }

    #[tokio::test]
    async fn a_request_without_credentials_is_rejected() {
        let auth = BearerToken::new("0123456789abcdef0123").expect("token");
        assert!(
            auth.validate_request(None).await.is_err(),
            "no Authorization header must not authenticate"
        );
        assert!(
            auth.validate_request(Some("Basic 0123456789abcdef0123"))
                .await
                .is_err(),
            "a non-Bearer scheme must not authenticate"
        );
        assert!(
            auth.validate_request(Some("Bearer wrongwrongwrongwrong"))
                .await
                .is_err(),
            "a wrong token must not authenticate"
        );
        assert!(
            auth.validate_request(Some("Bearer 0123456789abcdef0123"))
                .await
                .expect("valid token")
                .is_some(),
            "the correct token must authenticate"
        );
    }

    /// A prefix match must not pass, and must not be distinguishable by length.
    #[test]
    fn comparison_is_length_checked_and_constant_time() {
        let auth = BearerToken::new("0123456789abcdef0123").expect("token");
        assert!(
            !auth.matches("0123456789abcdef012"),
            "prefix must not match"
        );
        assert!(
            !auth.matches("0123456789abcdef01234"),
            "suffix must not match"
        );
        assert!(auth.matches("0123456789abcdef0123"));
    }

    #[test]
    fn auth_is_required_and_advertises_bearer() {
        let auth = BearerToken::new("0123456789abcdef0123").expect("token");
        assert!(auth.is_required(), "optional auth is not auth");
        assert_eq!(auth.auth_scheme(), "Bearer");
    }
}

#[cfg(all(test, feature = "mcp-http"))]
mod http_e2e_tests {
    //! The invariant EV-6 exists for, asserted against a REAL bound socket
    //! rather than against the provider in isolation: pmcp only consults the
    //! auth provider if one is wired, and the whole hazard is a wiring that
    //! looks right and serves open.
    use super::*;

    async fn start() -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let auth = BearerToken::new("0123456789abcdef0123").expect("token");
        serve("127.0.0.1:0".parse().expect("addr"), auth)
            .await
            .expect("server starts")
    }

    #[tokio::test]
    async fn unauthenticated_request_is_401_and_a_valid_token_is_not() {
        let (addr, handle) = start().await;
        // pmcp mounts the MCP endpoint at the ROOT of the server it starts
        // (`build_mcp_router` routes POST/GET/DELETE on "/"), not at /mcp. An
        // earlier version of this test used /mcp, got 404, and would have
        // "passed" a 401 assertion against a path that does not exist.
        let url = format!("http://{addr}/");
        let client = reqwest::Client::new();
        // Streamable HTTP negotiates content before it authenticates: without
        // this the server answers 406 and the 401 assertion below would be
        // testing content negotiation, not auth.
        const ACCEPT: &str = "application/json, text/event-stream";
        let body = serde_json::json!({
            "jsonrpc":"2.0","id":1,"method":"tools/list","params":{}
        });

        let no_auth = client
            .post(&url)
            .header("Accept", ACCEPT)
            .json(&body)
            .send()
            .await
            .expect("request");
        assert_eq!(
            no_auth.status().as_u16(),
            401,
            "an unauthenticated request must be refused, not served"
        );

        let bad = client
            .post(&url)
            .header("Accept", ACCEPT)
            .header("Authorization", "Bearer wrongwrongwrongwrong")
            .json(&body)
            .send()
            .await
            .expect("request");
        assert_eq!(bad.status().as_u16(), 401, "a wrong token must be refused");

        let good = client
            .post(&url)
            .header("Accept", ACCEPT)
            .header("Authorization", "Bearer 0123456789abcdef0123")
            .json(&body)
            .send()
            .await
            .expect("request");
        assert!(
            good.status().is_success(),
            "the correct token must be served, got {}",
            good.status()
        );
        handle.abort();
    }

    #[tokio::test]
    async fn healthz_needs_no_token_and_ignores_the_host_header() {
        let (addr, handle) = start().await;
        let response = reqwest::Client::new()
            .get(format!("http://{addr}{HEALTH_PATH}"))
            .header("Host", "10.0.0.7:8765")
            .send()
            .await
            .expect("request");
        assert_eq!(response.status().as_u16(), 200);
        assert_eq!(response.text().await.expect("body"), "ok");
        handle.abort();
    }

    async fn start_stoppable(
        drain_limit: std::time::Duration,
    ) -> (
        std::net::SocketAddr,
        tokio::sync::oneshot::Sender<()>,
        tokio::task::JoinHandle<Shutdown>,
    ) {
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let auth = BearerToken::new("0123456789abcdef0123").expect("token");
        let (addr, task) = serve_until(
            "127.0.0.1:0".parse().expect("addr"),
            auth,
            async move {
                let _ = stopped.await;
            },
            drain_limit,
        )
        .await
        .expect("server starts");
        (addr, stop, task)
    }

    #[tokio::test]
    async fn shutdown_drains_and_then_refuses_connections() {
        let (addr, stop, task) = start_stoppable(std::time::Duration::from_secs(30)).await;
        assert!(reqwest::get(format!("http://{addr}{HEALTH_PATH}"))
            .await
            .expect("request")
            .status()
            .is_success());
        stop.send(()).expect("server is running");
        assert_eq!(task.await.expect("server task"), Shutdown::Drained);
        // Other tests start programs. Between fork and exec such a child still holds
        // a copy of the listening socket, so the first attempt can succeed.
        let mut attempts = 0;
        while tokio::net::TcpStream::connect(addr).await.is_ok() {
            attempts += 1;
            assert!(
                attempts < 100,
                "a stopped server must not accept connections"
            );
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    /// A request that never finishes (its body never arrives) must not hold
    /// shutdown past the limit.
    #[tokio::test]
    async fn shutdown_gives_up_on_a_stuck_request_at_the_limit() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let (addr, stop, task) = start_stoppable(std::time::Duration::from_millis(300)).await;
        let mut stuck = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stuck
            .write_all(
                b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\n\
                  Accept: application/json, text/event-stream\r\n\
                  Authorization: Bearer 0123456789abcdef0123\r\n\
                  Expect: 100-continue\r\nContent-Length: 100\r\n\r\n",
            )
            .await
            .expect("send headers");
        // `100 Continue` arrives once the server is waiting for the body.
        let mut interim = [0u8; 12];
        stuck.read_exact(&mut interim).await.expect("interim reply");
        assert_eq!(&interim, b"HTTP/1.1 100");

        stop.send(()).expect("server is running");
        assert_eq!(
            task.await.expect("server task"),
            Shutdown::DrainLimitReached
        );
    }
}
