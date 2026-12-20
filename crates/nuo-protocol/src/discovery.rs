//! Discovery definitions: how clients find a live session server's endpoint.

/// The discovery record, written once the bound port is known.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Discovery {
    /// The serving process's id (staleness probe for readers).
    pub pid: u32,
    /// OS process creation token paired with `pid`, preventing a stale record
    /// from targeting an unrelated process after PID reuse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_birth_token: Option<u64>,
    /// The bound TCP port the WebSocket listener serves.
    pub port: u16,
    /// The bearer token clients must present, when auth is active.
    pub token: Option<String>,
    /// Unix seconds at startup.
    pub started_at: u64,
    /// Native local control endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_endpoint: Option<crate::endpoint::LocalEndpoint>,
    /// The server build's version string.
    pub version: String,
    /// The server's configured graceful-drain budget, seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grace_secs: Option<u64>,
    /// The wire protocol number this server speaks.
    pub protocol: u32,
}

impl std::fmt::Debug for Discovery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Discovery")
            .field("pid", &self.pid)
            .field("port", &self.port)
            .field("protocol", &self.protocol)
            .field("local_endpoint", &self.local_endpoint)
            .finish_non_exhaustive()
    }
}

impl Discovery {
    pub fn check_protocol(&self) -> Result<(), String> {
        if crate::protocol_accepts(self.protocol) {
            Ok(())
        } else {
            Err(format!(
                "protocol mismatch: server PID {} speaks {}, expected {}",
                self.pid,
                self.protocol,
                crate::PROTOCOL_VERSION
            ))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_discovery() {
        let record = Discovery {
            protocol: crate::PROTOCOL_VERSION,
            version: "other-build".into(),
            token: Some("test-secret".into()),
            ..Default::default()
        };
        assert!(record.check_protocol().is_ok());
        assert!(!format!("{record:?}").contains("test-secret"));
        let mut json = serde_json::to_value(&record).unwrap();
        json["uds_path"] = "/old".into();
        assert!(serde_json::from_value::<Discovery>(json.clone()).is_err());
        json.as_object_mut().unwrap().remove("uds_path");
        json.as_object_mut().unwrap().remove("protocol");
        assert!(serde_json::from_value::<Discovery>(json).is_err());
        assert!(
            Discovery {
                protocol: 48,
                ..record
            }
            .check_protocol()
            .is_err()
        );
    }
}
