//! Projection from tool-specific semantic outputs to the declarative UI view schema.

use super::{PatchOp, ShellStream, ToolOutput};

impl ToolOutput {
    /// Project this output into a client-agnostic declarative [`nuo_ui_view::UiView`].
    ///
    /// Returns `None` for plain text / generic structured outputs so clients
    /// automatically render their universal fallback template.
    pub fn to_ui_view(&self) -> Option<nuo_ui_view::UiView> {
        use nuo_ui_view::{
            UiIntent, UiKeyValue, UiListItem, UiNode, UiTerminalLine, UiTone, UiView,
        };

        let projected = match self {
            ToolOutput::View { view, failed, .. } => Some(view.clone().with_failed(*failed)),
            ToolOutput::Patch {
                path,
                op,
                old,
                new,
                start_line,
                warnings,
            } => {
                let verb = match op {
                    PatchOp::Create => "created",
                    PatchOp::Edit => "edited",
                    PatchOp::Delete => "deleted",
                };
                Some(
                    UiView::new(
                        UiNode::Diff {
                            id: "diff".into(),
                            path: path.clone(),
                            op: op.clone(),
                            old: old.clone(),
                            new: new.clone(),
                            start_line: *start_line,
                            warnings: warnings.clone(),
                        },
                        self.to_text(),
                    )
                    .with_summary(format!("{path} ({verb})"))
                    .with_default_expanded(true),
                )
            }
            ToolOutput::Shell {
                command,
                stdout,
                stderr,
                lines,
                exit,
                truncated,
                truncated_note,
                termination,
                ..
            } => {
                let term_lines: Vec<UiTerminalLine> = if !lines.is_empty() {
                    lines
                        .iter()
                        .map(|l| UiTerminalLine {
                            stream: l.stream,
                            text: l.text.clone(),
                        })
                        .collect()
                } else {
                    let mut fallback_lines = Vec::new();
                    for line in stdout.lines() {
                        fallback_lines.push(UiTerminalLine {
                            stream: ShellStream::Out,
                            text: line.to_string(),
                        });
                    }
                    for line in stderr.lines() {
                        fallback_lines.push(UiTerminalLine {
                            stream: ShellStream::Err,
                            text: line.to_string(),
                        });
                    }
                    fallback_lines
                };
                let summary = match exit {
                    Some(0) => format!("exit 0 · {} lines", term_lines.len()),
                    Some(code) => format!("exit {code} · {} lines", term_lines.len()),
                    None => format!("{} lines", term_lines.len()),
                };
                Some(
                    UiView::new(
                        UiNode::Terminal {
                            id: "terminal".into(),
                            command: command.clone(),
                            lines: term_lines,
                            exit: *exit,
                            termination: *termination,
                            truncated: *truncated,
                            note: truncated_note.clone(),
                        },
                        self.to_text(),
                    )
                    .with_summary(summary)
                    .with_failed(!matches!(*exit, Some(0))),
                )
            }
            ToolOutput::Code {
                lang,
                text,
                start_line,
                prefix,
                ..
            } => {
                let line_count = text.lines().count();
                let summary = match lang {
                    Some(l) if !l.is_empty() => format!("{l} · {line_count} lines"),
                    _ => format!("{line_count} lines"),
                };
                let code_node = UiNode::Code {
                    id: "code".into(),
                    lang: lang.clone(),
                    content: text.clone(),
                    start_line: Some((*start_line).max(1)),
                    truncated: false,
                };
                let root = match prefix {
                    Some(pre) if !pre.trim().is_empty() => UiNode::column(
                        "code_root",
                        vec![
                            UiNode::Text {
                                id: "prefix".into(),
                                content: pre.clone(),
                                tone: UiTone::Muted,
                                mono: false,
                            },
                            code_node,
                        ],
                    ),
                    _ => code_node,
                };
                Some(UiView::new(root, self.to_text()).with_summary(summary))
            }
            ToolOutput::Listing {
                entries,
                total,
                truncated,
                hint,
            } => {
                let count = total.unwrap_or(entries.len());
                let items = entries
                    .iter()
                    .map(|entry| {
                        let trimmed = entry.trim();
                        let mut item = UiListItem::new(entry);
                        if !trimmed.is_empty() && !trimmed.ends_with('/') {
                            item = item.with_intent(UiIntent::OpenFile {
                                path: trimmed.to_string(),
                                line: None,
                            });
                        }
                        item
                    })
                    .collect();
                Some(
                    UiView::new(
                        UiNode::List {
                            id: "listing".into(),
                            items,
                            caption: hint.clone(),
                            truncated: *truncated,
                        },
                        self.to_text(),
                    )
                    .with_summary(format!("{count} entries")),
                )
            }
            ToolOutput::Matches { pattern, lines } => {
                let items = lines
                    .iter()
                    .map(|line| {
                        let mut item = UiListItem::new(line);
                        if let Some((path, rest)) = line.split_once(':')
                            && !path.is_empty()
                            && let Some((line_str, _)) = rest.split_once(':')
                            && let Ok(line_no) = line_str.parse::<usize>()
                        {
                            item = item.with_intent(UiIntent::OpenFile {
                                path: path.to_string(),
                                line: Some(line_no),
                            });
                        }
                        item
                    })
                    .collect();
                Some(
                    UiView::new(
                        UiNode::List {
                            id: "matches".into(),
                            items,
                            caption: Some(format!("Pattern: {pattern}")),
                            truncated: false,
                        },
                        self.to_text(),
                    )
                    .with_summary(format!("{} matches", lines.len())),
                )
            }
            ToolOutput::WebSearch {
                query,
                provider,
                results,
                truncated,
            } => {
                let items = results
                    .iter()
                    .map(|hit| {
                        let mut item = UiListItem::new(&hit.title)
                            .with_badge(&hit.domain)
                            .with_detail(format!("{}\n{}", hit.url, hit.snippet));
                        if !hit.url.is_empty() {
                            item = item.with_intent(UiIntent::OpenUrl {
                                url: hit.url.clone(),
                            });
                        }
                        item
                    })
                    .collect();
                Some(
                    UiView::new(
                        UiNode::List {
                            id: "web_search".into(),
                            items,
                            caption: Some(format!("Query: {query} ({provider})")),
                            truncated: *truncated,
                        },
                        self.to_text(),
                    )
                    .with_summary(format!("{} results · {provider}", results.len())),
                )
            }
            ToolOutput::WebArticle {
                url,
                title,
                domain,
                markdown,
                reader,
                tokens,
                truncated,
            } => {
                let heading = title.as_deref().unwrap_or(domain.as_str());
                let mut meta = vec![
                    UiKeyValue::new("URL", url).mono(),
                    UiKeyValue::new("Reader", reader),
                    UiKeyValue::new("Tokens", tokens.to_string()),
                ];
                if *truncated {
                    meta.push(UiKeyValue::new("Status", "Truncated").with_tone(UiTone::Warning));
                }
                let root = UiNode::column(
                    "web_article",
                    vec![
                        UiNode::key_value("meta", meta),
                        UiNode::markdown("body", markdown),
                    ],
                );
                Some(
                    UiView::new(root, self.to_text())
                        .with_summary(format!("{heading} ({tokens} tok)")),
                )
            }
            ToolOutput::Error { message, detail } => {
                let mut children = vec![UiNode::Text {
                    id: "err_msg".into(),
                    content: message.clone(),
                    tone: UiTone::Danger,
                    mono: false,
                }];
                if let Some(d) = detail
                    && !d.is_empty()
                {
                    children.push(UiNode::Text {
                        id: "err_detail".into(),
                        content: d.clone(),
                        tone: UiTone::Muted,
                        mono: true,
                    });
                }
                Some(
                    UiView::new(UiNode::column("error", children), self.to_text())
                        .with_summary(message.clone())
                        .with_failed(true),
                )
            }
            ToolOutput::PermissionDenied { tool } => Some(
                UiView::new(
                    UiNode::row(
                        "denied",
                        vec![
                            UiNode::badge("denied_badge", "Denied", UiTone::Warning),
                            UiNode::Text {
                                id: "denied_msg".into(),
                                content: format!("Permission denied for '{tool}'"),
                                tone: UiTone::Warning,
                                mono: false,
                            },
                        ],
                    ),
                    self.to_text(),
                )
                .with_summary("permission denied")
                .with_failed(true),
            ),
            ToolOutput::Image { mime, data } => {
                let bytes_len = (data.len() * 3) / 4;
                let include_data = data.len() <= nuo_ui_view::UI_VIEW_MAX_IMAGE_DATA_BYTES;
                Some(
                    UiView::new(
                        UiNode::Image {
                            id: "image".into(),
                            mime: mime.clone(),
                            alt: None,
                            bytes_len: Some(bytes_len),
                            data: include_data.then(|| data.clone()),
                        },
                        self.to_text(),
                    )
                    .with_summary(format!("{mime} ({bytes_len} B)")),
                )
            }
            ToolOutput::Text(_)
            | ToolOutput::Structured { .. }
            | ToolOutput::Media { .. }
            | ToolOutput::Subagent { .. } => None,
        };
        projected.map(nuo_ui_view::UiView::into_bounded)
    }
}
