//! Request validation shared by offline verification and live hosts.
use super::{ABI_V3, ABI_V4, Action, Event, MAX_STATE, Run, form};
use std::collections::HashSet;

const MAX_TOOL_ARGS_BYTES: usize = 16_384;

fn valid_human_text(value: &str, max_bytes: usize, allow_newlines: bool) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && value.len() <= max_bytes
        && value
            .chars()
            .all(|c| !c.is_control() || (allow_newlines && c == '\n'))
}

/// Validate the guest request against the declared agents and this event.
/// Supply the host's canonical tool-name policy. This does not grant access
/// to a tool or replace live admission, cancellation or resource accounting.
pub fn validate_action(
    action: &Action,
    roles: &[String],
    event: &Event,
    valid_tool_name: impl Fn(&str) -> bool,
) -> Result<(), &'static str> {
    match action {
        Action::Commit {
            state,
            report,
            success,
            findings,
            ..
        } => {
            if report.trim().is_empty()
                || report.len() > 16384
                || state.to_string().len() > MAX_STATE
                || (!success && !findings.is_empty())
            {
                return Err("Invalid app settlement");
            }
        }
        Action::Read { role, url } => {
            if !roles.contains(role) || !event.pages.contains(url) {
                return Err("Undeclared or repeated app read");
            }
        }
        Action::Tool {
            role,
            tool,
            arguments,
        } => {
            if !matches!(event.abi, ABI_V3 | ABI_V4) {
                return Err("Action requires application ABI 3");
            }
            if !roles.contains(role)
                || !valid_tool_name(tool)
                || !arguments.is_object()
                || arguments.to_string().len() > MAX_TOOL_ARGS_BYTES
            {
                return Err("Invalid or unauthorized workflow tool request");
            }
        }
        Action::AwaitHuman {
            prompt,
            header,
            options,
        } => {
            if !matches!(event.abi, ABI_V3 | ABI_V4) {
                return Err("Action requires application ABI 3");
            }
            if !valid_human_text(prompt, 1024, true)
                || header
                    .as_deref()
                    .is_some_and(|h| !valid_human_text(h, 64, false))
                || !(2..=4).contains(&options.len())
            {
                return Err("Invalid workflow human prompt");
            }
            let mut labels = HashSet::new();
            for opt in options {
                if !valid_human_text(&opt.label, 128, false)
                    || !labels.insert(opt.label.trim())
                    || opt
                        .description
                        .as_deref()
                        .is_some_and(|d| !valid_human_text(d, 256, false))
                {
                    return Err("Invalid workflow human prompt options");
                }
            }
        }
        Action::AwaitForm {
            prompt,
            header,
            fields,
        } => {
            if event.abi != ABI_V4 {
                return Err("Action requires application ABI 4");
            }
            if !valid_human_text(prompt, 1024, true)
                || prompt.chars().any(form::forbidden_format)
                || header.as_deref().is_some_and(|h| {
                    !valid_human_text(h, 64, false) || h.chars().any(form::forbidden_format)
                })
                || !form::valid_fields(fields)
            {
                return Err("Invalid workflow form");
            }
        }
        Action::Run { role, prompt } if event.remaining > 0 && valid_run(role, prompt, roles) => {}
        Action::Batch { runs } if valid_batch(runs, roles, event.remaining) => {}
        _ => return Err("Application request exceeds grant or task budget"),
    }
    Ok(())
}

fn valid_run(role: &str, prompt: &str, roles: &[String]) -> bool {
    roles.iter().any(|r| r == role) && !prompt.trim().is_empty() && prompt.len() <= 32768
}

fn valid_batch(runs: &[Run], roles: &[String], remaining: u32) -> bool {
    !runs.is_empty()
        && runs.len() <= remaining as usize
        && runs
            .iter()
            .all(|run| valid_run(&run.role, &run.prompt, roles))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn entire_batch_must_fit_before_admitting_any_child() {
        let roles = vec!["explore".to_owned()];
        let run = |role: &str| Run {
            role: role.into(),
            prompt: "prompt".into(),
        };
        assert!(!valid_batch(&[], &roles, 3));
        assert!(!valid_batch(&[run("explore"), run("debug")], &roles, 3));
        assert!(!valid_batch(&[run("explore"), run("explore")], &roles, 1));
        assert!(valid_batch(&[run("explore"), run("explore")], &roles, 2));
    }
}
