//! Stdio v2 Tool Plugin process runtime (`nuo-tool-host-v2`).
//!
//! Behind the `plugin-runtime` feature so ordinary library consumers of
//! [`crate`] do not link a Tokio runtime. Only the reader owns the call table.
//! Each callback is removed on reply, cancellation, timeout or drop of the
//! calling future.
use crate::{
    InputHandler, InputPrompt, Tool, ToolContext, ToolInvocation, ToolStream, ToolStreamSink,
    VirtualFileResolver, plugin_protocol::*, validation::prepare_tool_arguments,
};
use futures::{FutureExt, StreamExt};
use std::{
    collections::HashMap,
    io::{self, Write},
    path::{Component, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use ToolHostFrame as Frame;
use ToolHostRequest as Req;
use ToolHostResponse as Res;
use tokio::{sync::oneshot, task::JoinSet, time::timeout};
use tokio_util::{
    codec::{FramedRead, LinesCodec, LinesCodecError},
    sync::CancellationToken,
};
type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Res>>>>;
type Factory = fn(
    PathBuf,
    &ToolInvocationMeta,
    Arc<dyn VirtualFileResolver>,
) -> Result<Vec<Arc<dyn Tool>>, String>;

fn send(frame: Frame) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(&frame)?;
    bytes.push(b'\n');
    let mut out = io::stdout().lock();
    out.write_all(&bytes)?;
    out.flush()
}
fn reply(id: u64, r: Result<Res, String>) -> io::Result<()> {
    let outcome = match r {
        Ok(result) => ToolHostOutcome::Ok { result },
        Err(message) => ToolHostOutcome::Err {
            error: ToolHostError {
                code: "tool_error".into(),
                message,
                retryable: false,
            },
        },
    };
    send(Frame::Response { id, outcome })
}
struct Registration(Pending, u64);
impl Drop for Registration {
    fn drop(&mut self) {
        if let Ok(mut map) = self.0.lock() {
            map.remove(&self.1);
        }
    }
}
struct Bridge {
    call_id: String,
    pending: Pending,
    token: CancellationToken,
}
impl Bridge {
    async fn ask(&self, method: Req) -> Option<Res> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().ok()?.insert(id, tx);
        let _registration = Registration(self.pending.clone(), id);
        send(Frame::Request { id, method }).ok()?;
        tokio::select! {
            _ = self.token.cancelled() => None,
            response = timeout(Duration::from_secs(300), rx) => response.ok()?.ok(),
        }
    }
}
#[async_trait::async_trait]
impl VirtualFileResolver for Bridge {
    async fn resolve_virtual(&self, path: &str) -> Option<String> {
        match self
            .ask(Req::ResolveVirtual {
                call_id: self.call_id.clone(),
                path: path.into(),
            })
            .await?
        {
            Res::ResolveVirtual { text } => text,
            _ => None,
        }
    }
}
#[async_trait::async_trait]
impl InputHandler for Bridge {
    async fn resolve(&self, prompt: InputPrompt) -> Option<String> {
        match self
            .ask(Req::from_input_prompt(&self.call_id, prompt))
            .await?
        {
            Res::RequestInput { reply } => reply,
            _ => None,
        }
    }
}
impl ToolStreamSink for Bridge {
    fn emit(&self, stream: ToolStream) {
        if send(Frame::Notification {
            method: ToolHostNotification::Stream {
                call_id: self.call_id.clone(),
                stream,
            },
        })
        .is_err()
        {
            self.token.cancel();
        }
    }
}

// Reject traversal and dangling links even when the final file is new.
// Command execution still needs authorization and OS isolation by the parent.
fn check_path(root: &std::path::Path, path: &str) -> Result<(), String> {
    let mut file = root.join(path);
    if file.components().any(|c| c == Component::ParentDir) {
        return Err("parent traversal denied".into());
    }
    loop {
        match file.symlink_metadata() {
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::NotFound && file.pop() => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    if file
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(root)
    {
        Ok(())
    } else {
        Err("outside workspace".into())
    }
}

async fn invoke(make: Factory, method: Req, bridge: Arc<Bridge>) -> Result<Res, String> {
    let (name, args, meta) = match &method {
        Req::Execute {
            tool,
            arguments,
            context,
            ..
        }
        | Req::Preview {
            tool,
            arguments,
            context,
        }
        | Req::PermissionSubmission {
            tool,
            arguments,
            context,
        } => (tool, arguments, context),
        _ => return Err("invalid direction".into()),
    };
    let root = meta
        .workspace_roots
        .first()
        .cloned()
        .map(Ok)
        .unwrap_or_else(std::env::current_dir)
        .and_then(|p| p.canonicalize())
        .map_err(|e| e.to_string())?;
    let tool = make(root.clone(), meta, bridge.clone())?
        .into_iter()
        .find(|t| {
            t.name() == name
                || t.aliases()
                    .iter()
                    .any(|alias| alias.as_str() == name.as_str())
        })
        .ok_or_else(|| format!("unknown tool: {name}"))?;
    let arguments = prepare_tool_arguments(&tool.parameters_schema(), &args.to_string())?.value;
    if meta.confined
        && let Some(path) = arguments["path"].as_str()
        && !(tool.name() == "read" && meta.has_vfs_host && crate::is_virtual_path(path))
    {
        check_path(&root, path)?;
        if path != path.trim() {
            check_path(&root, path.trim())?;
        }
    }
    match &method {
        Req::Preview { .. } => Ok(Res::Preview {
            preview: tool.preview(&arguments).await,
        }),
        Req::PermissionSubmission { .. } => Ok(Res::PermissionSubmission {
            submission: tool.permission_submission(&arguments),
        }),
        Req::Execute { input, .. } => {
            let mut ctx = ToolContext::new(&bridge.call_id)
                .with_workspace_roots(meta.workspace_roots.clone())
                .with_cancel_token(bridge.token.clone())
                .with_stream_sink(bridge.clone());
            if let Some(id) = &meta.session_id {
                ctx = ctx.with_session_id(id)
            }
            let invocation = ToolInvocation {
                call_id: &bridge.call_id,
                arguments: &arguments,
                input: input.clone(),
                input_handler: Some(bridge.as_ref()),
            };
            let output = tool
                .execute_streaming(&ctx, invocation, Box::new(|_| {}), &mut |s| bridge.emit(s))
                .await
                .map_err(|e| e.to_string())?;
            Ok(Res::Execute { output })
        }
        _ => Err("invalid operation".into()),
    }
}
pub fn run(metadata: &str, make: Factory) -> io::Result<()> {
    let tools: Vec<ToolDescriptor> = serde_json::from_str(metadata)?;
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()?
        .block_on(serve(tools, make))
}
async fn serve(tools: Vec<ToolDescriptor>, make: Factory) -> io::Result<()> {
    let probe = Arc::new(Bridge {
        call_id: String::new(),
        pending: Pending::default(),
        token: CancellationToken::new(),
    });
    let implementations = make(
        std::env::current_dir()?,
        &ToolInvocationMeta::default(),
        probe,
    )
    .map_err(io::Error::other)?;
    if tools.len() != implementations.len() {
        return Err(io::Error::other("descriptor count mismatch"));
    }
    for t in &implementations {
        let d = tools
            .iter()
            .find(|d| d.name == t.name())
            .ok_or_else(|| io::Error::other(format!("missing descriptor for {}", t.name())))?;
        if t.risk_profile() != d.risk_profile
            || t.effect_class() != d.effect_class
            || t.exposure() != d.exposure
            || t.aliases() != d.aliases
            || t.scopes() != d.scopes
            || t.requires_user() != d.requires_user
            || t.requires_vision() != d.requires_vision
            || t.spawns_subagent() != d.spawns_subagent
            || t.affects_control_flow() != d.affects_control_flow
            || t.supports_cooperative_cancel() != d.supports_cancel
            || t.output_schema() != d.output_schema
            || (!d.variant.is_empty() && t.variant() != d.variant)
        {
            return Err(io::Error::other(format!("policy mismatch for {}", d.name)));
        }
        if matches!(d.timeout_rule, ToolTimeoutRule::Fixed) && t.timeout() != d.timeout() {
            return Err(io::Error::other(format!("timeout mismatch for {}", d.name)));
        }
        if t.parameters_schema()["properties"] != d.parameters_schema["properties"] {
            let actual = t.parameters_schema();
            let keys = |v: &serde_json::Value| {
                v["properties"]
                    .as_object()
                    .map(|o| o.keys().cloned().collect::<std::collections::BTreeSet<_>>())
            };
            if keys(&actual) != keys(&d.parameters_schema) {
                return Err(io::Error::other(format!("schema mismatch for {}", d.name)));
            }
        }
    }
    let mut incoming = FramedRead::new(
        tokio::io::stdin(),
        LinesCodec::new_with_max_length(32 * 1024 * 1024),
    );
    let pending = Pending::default();
    let mut jobs = JoinSet::<(u64, Option<String>, Result<Res, String>)>::new();
    let mut calls = HashMap::<String, CancellationToken>::new();
    let mut ready = false;
    loop {
        let line = tokio::select! {
            Some(job) = jobs.join_next(), if !jobs.is_empty() => {
                let (id, key, result) = job.map_err(io::Error::other)?;
                if let Some(key) = key {
                    calls.remove(&key);
                }
                reply(id, result)?;
                continue;
            },
            item = incoming.next() => match item {
                Some(Ok(line)) => line,
                Some(Err(LinesCodecError::MaxLineLengthExceeded)) => continue,
                Some(Err(LinesCodecError::Io(error))) => return Err(error),
                None => break,
            }
        };
        // Reject a bad request without interrupting unrelated in-flight work.
        // Never echo the raw input because context can contain credentials.
        let frame = match serde_json::from_str::<Frame>(&line) {
            Ok(frame) => frame,
            Err(_) => {
                if let Ok(raw) = serde_json::from_str::<serde_json::Value>(&line)
                    && raw["kind"] == "request"
                    && let Some(id) = raw["id"].as_u64()
                {
                    reply(id, Err("invalid request".into()))?;
                }
                continue;
            }
        };
        match frame {
            Frame::Response { id, outcome } => {
                if let Some(tx) = pending
                    .lock()
                    .map_err(|_| io::Error::other("callback table poisoned"))?
                    .remove(&id)
                    && let ToolHostOutcome::Ok { result } = outcome
                {
                    let _ = tx.send(result);
                }
            }
            Frame::Request { id, method } => match method {
                Req::Initialize { protocol_version } => {
                    ready = protocol_version == TOOL_HOST_PROTOCOL_VERSION;
                    reply(
                        id,
                        if ready {
                            Ok(Res::Initialize {
                                protocol_version,
                                tools: tools.clone(),
                            })
                        } else {
                            Err("unsupported protocol version".into())
                        },
                    )?;
                }
                _ if !ready => reply(id, Err("initialize required".into()))?,
                Req::Cancel { call_id } => reply(
                    id,
                    Ok(Res::Cancel {
                        cancelled: calls.get(&call_id).map(CancellationToken::cancel).is_some(),
                    }),
                )?,
                _ if jobs.len() >= 64 => reply(id, Err("too many active calls".into()))?,
                _ => {
                    let token = CancellationToken::new();
                    let key = if let Req::Execute { call_id, .. } = &method {
                        if call_id.is_empty() || calls.contains_key(call_id) {
                            reply(id, Err("empty or duplicate call id".into()))?;
                            continue;
                        }
                        calls.insert(call_id.clone(), token.clone());
                        Some(call_id.clone())
                    } else {
                        None
                    };
                    let bridge = Arc::new(Bridge {
                        call_id: key.clone().unwrap_or_default(),
                        pending: pending.clone(),
                        token,
                    });
                    jobs.spawn(async move {
                        let result = std::panic::AssertUnwindSafe(invoke(make, method, bridge))
                            .catch_unwind()
                            .await
                            .unwrap_or_else(|_| Err("tool panicked".into()));
                        (id, key, result)
                    });
                }
            },
            Frame::Notification { .. } => {}
        }
    }
    for token in calls.values() {
        token.cancel();
    }
    let _ = timeout(Duration::from_secs(3), async {
        while jobs.join_next().await.is_some() {}
    })
    .await;
    Ok(())
}
