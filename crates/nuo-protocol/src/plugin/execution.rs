//! Declared workflow capabilities for catalog and review views. These describe
//! the execution contract, independently of live grants and dependency checks.
use super::bundle::{Orchestration, Strategy};
use serde::{Deserialize, Serialize};

/// The two public manifest fields needed by owner reviews that omit the bundle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowExecution {
    pub abi: u32,
    pub strategy: Strategy,
}

impl Orchestration {
    pub fn execution(&self) -> WorkflowExecution {
        WorkflowExecution {
            abi: self.abi,
            strategy: self.strategy,
        }
    }
}

impl WorkflowExecution {
    /// Compact catalog label. A new ABI must explicitly opt in to its own label.
    pub fn summary(self) -> String {
        let mode = match (self.strategy, self.abi) {
            (Strategy::Pipeline, 2) => "Pipeline · sequential read-only agents",
            (Strategy::Parallel, 2) => "Parallel · concurrent read-only agents",
            (Strategy::Wasm, 2) => "Wasm · read-only agents and URL checks",
            (Strategy::Wasm, 3) => "Wasm · read-only tools · live questions · text results",
            (Strategy::Wasm, 4) => "Wasm · read-only tools · live questions · JSON up to 16 KiB",
            _ => "Unknown execution capabilities",
        };
        format!("ABI {} · {mode}", self.abi)
    }

    /// Keep permission checks and unattended behavior visible before a run.
    pub fn lines(self) -> Vec<String> {
        let mut lines = vec![self.summary()];
        match (self.strategy, self.abi) {
            (_, 2) => lines.push(
                "Agents require permission. No direct tool calls or interactive questions.".into(),
            ),
            (Strategy::Wasm, 3 | 4) => {
                lines.push(
                    "Agents and tools require permission. Answers grant no write access.".into(),
                );
                lines.push("Background runs return no choice unless an owner response window is configured.".into());
                if self.abi == 4 {
                    lines.push(
                        "JSON is optional on success. Oversized values are omitted and flagged."
                            .into(),
                    );
                }
            }
            _ => {}
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_and_review_distinguish_strategy_and_receipt_support() {
        let mut orchestration: Orchestration = serde_json::from_value(serde_json::json!({
            "abi": 2, "state_version": 1, "roles": ["reviewer"]
        }))
        .unwrap();
        for (strategy, label) in [
            (Strategy::Pipeline, "sequential"),
            (Strategy::Parallel, "concurrent"),
            (Strategy::Wasm, "URL checks"),
        ] {
            orchestration.strategy = strategy;
            let lines = orchestration.execution().lines();
            assert!(lines[0].contains(label));
            assert!(lines[1].contains("No direct tool calls"));
        }
        for abi in [3, 4] {
            orchestration.abi = abi;
            let execution = orchestration.execution();
            let text = execution.lines().join("\n");
            assert!(text.starts_with(&execution.summary()));
            assert!(text.contains("read-only tools"));
            assert!(text.contains("live questions"));
            assert!(text.contains("require permission"));
            assert!(text.contains("no write access"));
            assert!(text.contains("Background runs return no choice"));
            assert_eq!(text.contains("text results"), abi == 3);
            assert_eq!(text.contains("JSON"), abi == 4);
            assert_eq!(text.contains("16 KiB"), abi == 4);
            assert_eq!(text.contains("omitted and flagged"), abi == 4);
        }
        orchestration.abi = 99;
        assert_eq!(
            orchestration.execution().lines(),
            ["ABI 99 · Unknown execution capabilities"]
        );
    }
}
