//! Pure Wire rules. Each connection starts with a fresh generation table.
use super::*;
use std::collections::HashMap;
/// Server metadata and initial lifecycle phase returned by `Wire::ServerHello`
/// ( `[INV-SRVPHASE-02]`).
#[derive(Debug, Clone)]
pub struct ServerHelloInfo {
    pub server_id: String,
    pub protocol: u32,
    pub version: String,
    pub started_at: u64,
    pub phase: ServerPhase,
    pub persistence_health: Option<PersistenceHealth>,
    pub monitor: Option<crate::MonitorSnapshot>,
}

impl Wire {
    pub fn hello(
        version: &str,
        posture: human_request::HumanChannelPosture,
        monitor: Option<MonitorAction>,
    ) -> Self {
        Self::Hello {
            protocol: PROTOCOL_VERSION,
            version: Some(version.into()),
            posture,
            monitor,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum HelloError {
    Refused {
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl ServerHelloInfo {
    pub fn decode(frame: WireFrame) -> Result<Self, HelloError> {
        match frame {
            WireFrame::Wire(Wire::ServerHello {
                server_id,
                protocol,
                version,
                started_at,
                phase,
                persistence_health,
                monitor,
            }) => {
                if !version::protocol_accepts(protocol) {
                    return Err(HelloError::Refused {
                        code: Some(version::ERR_PROTOCOL_MISMATCH.into()),
                        message: format!(
                            "expected protocol {PROTOCOL_VERSION}, received {protocol}"
                        ),
                    });
                }
                Ok(Self {
                    server_id,
                    protocol,
                    version,
                    started_at,
                    phase,
                    persistence_health,
                    monitor,
                })
            }
            WireFrame::Wire(Wire::Error { message, code, .. }) => {
                Err(HelloError::Refused { code, message })
            }
            WireFrame::Undecodable { envelope, detail } => Err(HelloError::Invalid(format!(
                "server sent a frame this client cannot decode{}: {detail}",
                envelope
                    .map(|tag| format!(" (envelope `{tag}`)"))
                    .unwrap_or_default()
            ))),
            _ => Err(HelloError::Invalid(
                "unexpected frame before ServerHello".into(),
            )),
        }
    }
}

#[derive(Default)]
pub struct Generations {
    routes: HashMap<String, u64>,
    latest: u64,
}
impl Generations {
    /// Acknowledgements are ordered and unique across this connection.
    pub fn accept(&mut self, id: &str, generation: u64) -> bool {
        if generation <= self.latest || id.is_empty() {
            return false;
        }
        self.latest = generation;
        self.routes.insert(id.to_owned(), generation);
        true
    }
    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }
    /// Resolve local single-thread intent only when the route is unambiguous.
    pub fn sole_thread(&self) -> Option<String> {
        if self.routes.len() == 1 {
            self.routes.keys().next().cloned()
        } else {
            None
        }
    }
    pub fn retire(&mut self, id: &str) {
        self.routes.remove(id);
    }
    pub fn accept_response(&mut self, id: &str, generation: u64, response: &AgentResponse) -> bool {
        // Only a subscription acknowledgement or an authoritative re-key can
        // establish a route. Never infer ownership from the event payload.
        if let AgentResponse::ConversationCleared {
            previous_id,
            thread_id,
        }
        | AgentResponse::ConversationReplaced {
            previous_id,
            thread_id,
            ..
        } = response
            && previous_id != thread_id
        {
            if thread_id != id || self.routes.get(previous_id) != Some(&generation) {
                return false;
            }
            self.retire(previous_id);
            self.routes.insert(id.to_owned(), generation);
            return true;
        }
        self.routes.get(id) == Some(&generation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generations_are_per_thread_and_per_connection() {
        let mut g = Generations::default();
        assert!(g.accept("a", 4));
        assert!(!g.accept("a", 0));
        assert!(g.accept("b", 5));
        assert!(!g.accept("a", 3));
        assert!(!g.accept("a", 4));
        assert!(g.accept_response(
            "b",
            4,
            &AgentResponse::ConversationCleared {
                previous_id: "a".into(),
                thread_id: "b".into()
            }
        ));
        assert!(!g.accept_response("b", 5, &AgentResponse::Exit));
        assert_eq!(g.sole_thread().as_deref(), Some("b"));
        g.retire("b");
        assert!(!g.accept("b", 5));
        assert!(!g.accept_response("b", 4, &AgentResponse::Exit));
        assert!(Generations::default().accept("a", 1));
    }
    #[test]
    fn reject_incomplete_or_unscoped_frames() {
        use serde_json::json;
        for frame in [
            json!({"type":"Hello","protocol":PROTOCOL_VERSION}),
            json!({"type":"Request","request":"EndThread"}),
            json!({"type":"Request","thread_id":" ","request":"EndThread"}),
            json!({"type":"Request","thread_id":"a","request":"ReloadRuntime"}),
            json!({"type":"Request","thread_id":"a","request":{"ToggleServerPort":{"enable":true}}}),
            json!({"type":"Control","request_id":1,"request":{"verb":"shutdown"}}),
            json!({"type":"Control","request_id":1,"request":{"verb":"reload"}}),
            json!({"type":"Control","request_id":1,"request":{"verb":"open_tcp_listener"}}),
            json!({"type":"Control","request_id":1,"request":{"verb":"close_tcp_listener"}}),
            json!({"type":"Request","thread_id":"a","request":{"Chat":{"text":"x","images":[]}}}),
            json!({"type":"Request","thread_id":"a","request":{"CompleteInput":{"request_id":1,"input":"x","cursor":1}}}),
            json!({"type":"Response","thread_id":"a","generation":1,"response":{"InputCompletions":{"request_id":1,"text":"x","cursor":1,"items":[]}}}),
            json!({"type":"Response","response":"Exit","generation":1}),
            json!({"type":"Response","response":"Exit","thread_id":"a"}),
            json!({"type":"Response","response":"Exit","thread_id":"a","generation":0}),
        ] {
            assert!(
                serde_json::from_value::<Wire>(frame.clone()).is_err(),
                "{frame}"
            );
        }
    }

    #[test]
    fn reject_incompatible_ack() {
        let frame = Wire::ServerHello {
            server_id: "s".into(),
            protocol: PROTOCOL_VERSION + 1,
            version: "1".into(),
            started_at: 0,
            phase: ServerPhase::Ready,
            persistence_health: None,
            monitor: None,
        };
        assert!(
            matches!(ServerHelloInfo::decode(WireFrame::Wire(frame)),Err(HelloError::Refused{code:Some(c),..}) if c==version::ERR_PROTOCOL_MISMATCH)
        );
    }
}
