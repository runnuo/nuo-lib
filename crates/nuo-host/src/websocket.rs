//! Authenticated WebSocket endpoints. No application frames or scheduling.
use std::sync::OnceLock;
use std::time::Duration;
#[derive(Clone, PartialEq, Eq)]
pub struct RemoteServer {
    pub host: String,
    pub port: u16,
    pub token: String,
    pub secure: bool,
    /// An explicit reverse-proxy WebSocket path, without the initial slash.
    path: String,
}

impl std::fmt::Debug for RemoteServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteServer")
            .field("endpoint", &self.endpoint_display())
            .finish_non_exhaustive()
    }
}

impl RemoteServer {
    pub fn url(&self) -> String {
        let scheme = if self.secure { "wss" } else { "ws" };
        format!("{scheme}://{}:{}/{}", self.host, self.port, self.path)
    }

    pub fn endpoint_display(&self) -> String {
        let scheme = if self.secure { "wss" } else { "ws" };
        let mut endpoint = format!("{scheme}://{}", self.host);
        if self.port != if self.secure { 443 } else { 80 } {
            endpoint.push_str(&format!(":{}", self.port));
        }
        if !self.path.is_empty() {
            endpoint.push('/');
            endpoint.push_str(&self.path);
        }
        endpoint
    }

    pub fn parse(addr: &str, token: Option<String>) -> Result<Self, String> {
        let trimmed = addr.trim();
        if trimmed.is_empty() {
            return Err("empty remote address".to_string());
        }

        let (without_scheme, secure, scheme_default_port) =
            if let Some(rest) = trimmed.strip_prefix("wss://") {
                (rest, true, Some(443))
            } else if let Some(rest) = trimmed.strip_prefix("https://") {
                (rest, true, Some(443))
            } else if let Some(rest) = trimmed.strip_prefix("ws://") {
                (rest, false, Some(80))
            } else if let Some(rest) = trimmed.strip_prefix("http://") {
                (rest, false, Some(80))
            } else {
                (trimmed, false, None)
            };

        if without_scheme.contains(['@', '?', '#', '\\'])
            || without_scheme.contains(char::is_whitespace)
            || without_scheme.contains("://")
        {
            return Err(
                "invalid remote address: supply credentials separately via NUO_TOKEN".into(),
            );
        }
        let (authority, path) = without_scheme
            .split_once('/')
            .unwrap_or((without_scheme, ""));
        if authority.is_empty() {
            return Err(format!("invalid remote address '{addr}': missing host"));
        }

        let (host, port) = match split_authority(authority)? {
            (host, Some(port)) => (host, port),
            (Some(host), None) => {
                if let Some(def_port) = scheme_default_port {
                    (Some(host), def_port)
                } else {
                    return Err(format!(
                        "'{addr}' is not host:port (must specify port or explicit scheme like wss://)"
                    ));
                }
            }
            (None, None) => {
                return Err(format!("'{addr}' is missing host and port"));
            }
        };

        if port == 0 || (scheme_default_port.is_some() && host.is_none()) {
            return Err("remote URL needs a host and a nonzero port".into());
        }
        let host = host.unwrap_or_else(|| "127.0.0.1".to_string());

        let token = token.filter(|t| !t.trim().is_empty());
        let Some(token) = token else {
            return Err("remote connection requires a bearer token".to_string());
        };

        if !secure
            && !host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
        {
            return Err("remote connections require wss:// or https://; plaintext is restricted to loopback IP addresses".into());
        }
        Ok(Self {
            host,
            port,
            token,
            secure,
            path: path.to_owned(),
        })
    }
}
fn split_authority(s: &str) -> Result<(Option<String>, Option<u16>), String> {
    if s.is_empty() {
        return Ok((None, None));
    }
    if s.starts_with('[') {
        if let Some(close_idx) = s.find(']') {
            let host = &s[..=close_idx];
            let rest = &s[close_idx + 1..];
            if rest.is_empty() {
                return Ok((Some(host.to_string()), None));
            } else if let Some(p_str) = rest.strip_prefix(':') {
                let port: u16 = p_str
                    .parse()
                    .map_err(|_| format!("'{p_str}' is not a port number"))?;
                return Ok((Some(host.to_string()), Some(port)));
            } else {
                return Err(format!("invalid IPv6 authority '{s}'"));
            }
        } else {
            return Err(format!("unclosed IPv6 bracket in '{s}'"));
        }
    }
    match s.rsplit_once(':') {
        Some((host, port_str)) => {
            let port: u16 = port_str
                .parse()
                .map_err(|_| format!("'{port_str}' is not a port number"))?;
            let host_opt = (!host.is_empty()).then(|| host.to_string());
            Ok((host_opt, Some(port)))
        }
        None => Ok((Some(s.to_string()), None)),
    }
}
/// Connect timeout for client WebSocket links to local or remote Nuo servers
const WS_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// TCP keepalive idle interval for client WebSocket sockets.
#[cfg(unix)]
const WS_TCP_KEEPALIVE_IDLE: Duration = Duration::from_secs(30);

fn ws_client() -> &'static netune::Client {
    static CLIENT: OnceLock<netune::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        let socket = netune::SocketConfig::default();
        #[cfg(unix)]
        let socket = socket.with_keepalive(WS_TCP_KEEPALIVE_IDLE);
        netune::Client::builder()
            .connect_timeout(Some(WS_CONNECT_TIMEOUT))
            .socket_config(socket)
            .build()
    })
}

pub async fn dial(
    url: &str,
    token: Option<&str>,
    heartbeat: netune::WsSessionConfig,
) -> Result<netune::WsSession<netune::WsIo>, String> {
    let (target, path) =
        netune::Target::from_url(url).map_err(|e| format!("bad ws url {url}: {e}"))?;
    let mut handshake = netune::WsHandshake::default();
    if let Some(token) = token {
        handshake = handshake.with_extra_header("authorization", format!("Bearer {token}"));
    }
    let ws = ws_client()
        .connect_ws_with(&target, &path, handshake)
        .await
        .map_err(|e| format!("ws connect to {url}: {e}"))?;
    Ok(netune::WsSession::new(ws, heartbeat))
}
