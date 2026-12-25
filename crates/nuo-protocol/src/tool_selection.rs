//! Pure tool-capability scope and selection data types.

use std::collections::BTreeSet;

use crate::{BuiltinTool, VariantSelection};

/// Which tool capabilities a party admits. Deliberately blind to *which
/// variant* is used (that is the override axis).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CapabilityScope {
    /// Admit every capability in the pool.
    #[default]
    All,
    /// Admit only the named capabilities. An empty set admits nothing.
    Only(BTreeSet<String>),
}

impl CapabilityScope {
    /// Build an `Only` scope from a list of capability names.
    pub fn only<I, S>(names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        CapabilityScope::Only(names.into_iter().map(Into::into).collect())
    }

    /// Build a scope from an allowlist of capability names or patterns.
    pub fn from_allowlist<I, S>(patterns: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let set: BTreeSet<String> = patterns.into_iter().map(Into::into).collect();
        if set.contains("*") {
            CapabilityScope::All
        } else {
            CapabilityScope::Only(set)
        }
    }

    /// Whether this scope admits the capability `name`.
    pub fn admits(&self, name: &str) -> bool {
        match self {
            CapabilityScope::All => true,
            CapabilityScope::Only(set) => set.iter().any(|pat| {
                if pat == "*" {
                    true
                } else if let Some(prefix) = pat.strip_suffix('*') {
                    name.starts_with(prefix)
                } else {
                    pat == name
                }
            }),
        }
    }

    /// Build a scope from a strongly-typed set of built-in tools.
    pub fn from_builtin<I>(tools: I) -> Self
    where
        I: IntoIterator<Item = BuiltinTool>,
    {
        CapabilityScope::Only(tools.into_iter().map(|t| t.as_str().to_string()).collect())
    }

    /// Whether this scope admits a typed `BuiltinTool` (checking both canonical name and aliases).
    pub fn admits_builtin(&self, tool: BuiltinTool) -> bool {
        self.admits(tool.as_str()) || tool.aliases().iter().any(|alias| self.admits(alias))
    }

    /// The *meet* of two scopes — the set of capabilities **both** admit.
    pub fn intersect(&self, other: &CapabilityScope) -> CapabilityScope {
        match (self, other) {
            (CapabilityScope::All, other) => other.clone(),
            (this, CapabilityScope::All) => this.clone(),
            (CapabilityScope::Only(a), CapabilityScope::Only(b)) => {
                CapabilityScope::Only(a.intersection(b).cloned().collect())
            }
        }
    }
}

/// One party's ask of a toolset pool: a [`CapabilityScope`] (which capabilities)
/// plus a [`VariantSelection`] (which implementation of each).
#[derive(Debug, Clone, Default)]
pub struct ToolSelection {
    /// Which capabilities this party admits.
    pub scope: CapabilityScope,
    /// This party's variant preference per capability.
    pub variants: VariantSelection,
    /// Hard package constraints are independent of model variant preferences.
    pub bindings: crate::extension_contract::Bindings,
}

impl ToolSelection {
    /// An unrestricted selection: every capability, default variants.
    pub fn unrestricted() -> Self {
        Self::default()
    }

    /// A selection that admits only capabilities matching the given allowlist patterns.
    pub fn from_allowlist<I, S>(patterns: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            scope: CapabilityScope::from_allowlist(patterns),
            variants: VariantSelection::new(),
            bindings: Default::default(),
        }
    }

    /// A selection that admits only the named capabilities (default variants).
    pub fn only<I, S>(names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            scope: CapabilityScope::only(names),
            variants: VariantSelection::new(),
            bindings: Default::default(),
        }
    }

    /// A selection that admits only the strongly-typed built-in tools (default variants).
    pub fn only_builtin<I>(tools: I) -> Self
    where
        I: IntoIterator<Item = BuiltinTool>,
    {
        Self {
            scope: CapabilityScope::from_builtin(tools),
            variants: VariantSelection::new(),
            bindings: Default::default(),
        }
    }

    pub fn with_bindings(mut self, bindings: crate::extension_contract::Bindings) -> Self {
        self.bindings = bindings;
        self
    }

    /// Attach a variant preference (override axis) to this selection.
    pub fn with_variants(mut self, variants: VariantSelection) -> Self {
        self.variants = variants;
        self
    }
}
