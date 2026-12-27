use super::*;
use async_trait::async_trait;

/// A configurable test tool used to exercise every admission branch. The
/// admission axis is now *name* (no capability ladder), so each Stub is
/// parameterized by the tool name it claims.
struct Stub {
    name: &'static str,
    package: Option<(&'static str, Option<&'static str>)>,
    admitted: bool,
    alias: bool,
    risk: nuo_protocol::RiskProfile,
    effect: nuo_protocol::EffectClass,
    requires_user: bool,
    spawns_subagent: bool,
    affects_control_flow: bool,
}

#[async_trait]
impl Tool for Stub {
    fn name(&self) -> &str {
        self.name
    }
    fn package(&self) -> Option<(&str, Option<&str>)> {
        self.package
    }
    fn allows_delegated_read(&self) -> bool {
        self.admitted
    }
    fn risk_profile(&self) -> nuo_protocol::RiskProfile {
        self.risk
    }
    fn effect_class(&self) -> nuo_protocol::EffectClass {
        self.effect
    }
    fn aliases(&self) -> Vec<String> {
        if self.alias || self.name == "alias_only" {
            vec!["search_web".to_string()]
        } else {
            vec![]
        }
    }
    fn description(&self) -> &str {
        "stub"
    }
    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({"type": "object"})
    }
    fn requires_user(&self) -> bool {
        self.requires_user
    }
    fn spawns_subagent(&self) -> bool {
        self.spawns_subagent
    }
    fn affects_control_flow(&self) -> bool {
        self.affects_control_flow
    }
    async fn execute(
        &self,
        _ctx: &nuo_tool_sdk::ToolContext,
        _arguments: serde_json::Value,
    ) -> Result<nuo_tool_sdk::ToolOutput, nuo_tool_sdk::ToolError> {
        Ok(nuo_tool_sdk::ToolOutput::text("stub".to_string()))
    }
}

/// Build a plain tool named `name`. The flags default to "harmless" — the
/// admission axis is the name itself.
fn make(name: &'static str) -> Stub {
    Stub {
        name,
        package: None,
        admitted: false,
        alias: false,
        risk: nuo_protocol::RiskProfile::ReadOnly,
        effect: nuo_protocol::EffectClass::None,
        requires_user: false,
        spawns_subagent: false,
        affects_control_flow: false,
    }
}

fn with_user(mut t: Stub) -> Stub {
    t.requires_user = true;
    t
}

fn with_spawn(mut t: Stub) -> Stub {
    t.spawns_subagent = true;
    t
}

/// A control-flow tool shape. Used to prove profiles exclude control
/// tools by the control-flow flag, regardless of name.
fn make_control() -> Stub {
    Stub {
        affects_control_flow: true,
        ..make("control-stub")
    }
}

#[test]
fn explore_admits_a_whitelisted_read_tool() {
    assert!(SubAgentProfile::EXPLORE.tool_policy.admits(&make("read")));
    assert!(
        SubAgentProfile::EXPLORE
            .tool_policy
            .admits(&make("search_text"))
    );
}

#[test]
fn explore_rejects_a_non_whitelisted_tool() {
    // write_file is not in READ_ONLY_TOOLS — a research explorer must not
    // mutate files.
    assert!(
        !SubAgentProfile::EXPLORE
            .tool_policy
            .admits(&make("write_file"))
    );
    // Command execution is also not whitelisted.
    assert!(
        !SubAgentProfile::EXPLORE
            .tool_policy
            .admits(&make("execute_command"))
    );
}

#[test]
fn explore_rejects_a_whitelisted_tool_that_requires_user() {
    assert!(
        !SubAgentProfile::EXPLORE
            .tool_policy
            .admits(&with_user(make("read")))
    );
}

#[test]
fn explore_rejects_dispatch_tool_even_if_named_like_a_read() {
    assert!(
        !SubAgentProfile::EXPLORE
            .tool_policy
            .admits(&with_spawn(make("read")))
    );
}

#[test]
fn explore_rejects_control_flow_tool() {
    assert!(!SubAgentProfile::EXPLORE.tool_policy.admits(&make_control()));
}

#[test]
fn recursion_is_rejected_even_by_a_permissive_policy() {
    let permissive = ToolPolicy {
        allowed_tools: None,
        allow_user_interaction: true,
    };
    assert!(!permissive.admits(&with_spawn(make("read"))));
    assert!(permissive.admits(&make("execute_command")));
}

#[test]
fn control_flow_is_rejected_even_by_a_permissive_policy() {
    let permissive = ToolPolicy {
        allowed_tools: None,
        allow_user_interaction: true,
    };
    assert!(!permissive.admits(&make_control()));
}

fn test_model() -> Model {
    Model {
        id: "test",
        family: "test",
        context_window: 100_000,
        thinking: nuo_protocol::reasoning::ReasoningSupport::None,
        tool_call: true,
        vision: Some(true),
        effort_levels: &[],
        wire_entities: None,
    }
}

#[test]
fn resolve_tools_applies_scope_and_runtime_rules() {
    let toolset = ToolSet::from_tools(vec![
        Arc::new(make("search_text")) as Arc<dyn Tool>,
        Arc::new(make("execute_command")) as Arc<dyn Tool>,
        Arc::new(with_spawn(make("read"))) as Arc<dyn Tool>,
    ]);
    let selected = SubAgentProfile::EXPLORE.resolve_tools(
        &toolset,
        &test_model(),
        &ToolSelection::unrestricted(),
    );
    let names: Vec<&str> = selected.iter().map(|t| t.name()).collect();
    assert_eq!(names, vec!["search_text"]);
}

#[test]
fn none_allowed_tools_admits_everything_named() {
    let open = ToolPolicy {
        allowed_tools: None,
        allow_user_interaction: false,
    };
    assert!(open.admits(&make("read")));
    assert!(open.admits(&make("execute_command")));
    assert!(open.admits(&make("write_file")));
}

#[test]
fn explore_profile_excludes_unlisted_tools() {
    assert!(
        !SubAgentProfile::EXPLORE
            .tool_policy
            .admits(&make("market_data"))
    );
    assert!(
        !SubAgentProfile::EXPLORE
            .tool_policy
            .admits(&make("backtest"))
    );
    assert!(
        !SubAgentProfile::EXPLORE
            .tool_policy
            .admits(&make("place_order"))
    );
    assert!(
        !SubAgentProfile::EXPLORE
            .tool_policy
            .admits(&make("cancel_order"))
    );
    assert!(
        !SubAgentProfile::EXPLORE
            .tool_policy
            .admits(&make("list_positions"))
    );
}

#[test]
fn debug_profile_admits_read_and_command_but_excludes_writes_and_recursion() {
    assert!(SubAgentProfile::DEBUG.tool_policy.admits(&make("read")));
    assert!(
        SubAgentProfile::DEBUG
            .tool_policy
            .admits(&make("search_text"))
    );
    assert!(
        SubAgentProfile::DEBUG
            .tool_policy
            .admits(&make("code_query"))
    );
    assert!(
        SubAgentProfile::DEBUG
            .tool_policy
            .admits(&make("execute_command"))
    );
    assert!(
        !SubAgentProfile::DEBUG
            .tool_policy
            .admits(&make("run_command"))
    );

    assert!(
        !SubAgentProfile::DEBUG
            .tool_policy
            .admits(&make("edit_text"))
    );
    assert!(
        !SubAgentProfile::DEBUG
            .tool_policy
            .admits(&make("write_file"))
    );
    assert!(!SubAgentProfile::DEBUG.tool_policy.admits(&make("todo")));

    assert!(
        !SubAgentProfile::DEBUG
            .tool_policy
            .admits(&make("some_new_tool"))
    );
    assert!(
        !SubAgentProfile::DEBUG
            .tool_policy
            .admits(&make("market_data"))
    );

    assert!(
        !SubAgentProfile::DEBUG
            .tool_policy
            .admits(&with_spawn(make("execute_command")))
    );
    assert!(!SubAgentProfile::DEBUG.tool_policy.admits(&make_control()));

    assert!(
        !SubAgentProfile::DEBUG
            .tool_policy
            .admits(&with_user(make("ask_user")))
    );
}

#[allow(clippy::assertions_on_constants)]
#[test]
fn debug_profile_runs_unattended() {
    assert!(SubAgentProfile::DEBUG.unattended);
    assert!(!SubAgentProfile::DEBUG.allow_model_stdin);
}

#[test]
fn subagent_profile_catalog() {
    assert_eq!(SubAgentProfile::ALL.len(), 4);
    assert_eq!(
        SubAgentProfile::find("explore").map(|p| p.name),
        Some("explore")
    );
    assert_eq!(
        SubAgentProfile::find("debug").map(|p| p.name),
        Some("debug")
    );
    assert_eq!(
        SubAgentProfile::find("skill").map(|p| p.name),
        Some("skill")
    );
    assert_eq!(SubAgentProfile::find("nonexistent"), None);
}

#[test]
fn role_task_intersects_model_role_host_and_runtime_grants() {
    let pool = ToolSet::from_tools(vec![
        Arc::new(make("search_web")) as Arc<dyn Tool>,
        Arc::new(make("search_text")),
        Arc::new(make("read")),
        Arc::new(make("alias_only")),
        Arc::new(with_user(make("read_url"))),
        Arc::new(with_spawn(make("find_files"))),
        Arc::new(make("execute_command")),
        Arc::new(make("todo")),
    ]);
    let role = nuo_protocol::AgentDefinition::with_identity("scout", Default::default())
        .with_tools(ToolSelection::from_allowlist([
            "search_*",
            "read_url",
            "find_files",
            "execute_command",
            "todo",
            "code_query",
        ]));
    let template = SpawnTemplate::from_definition(role);
    let selected = template.resolve_tools(
        &pool,
        &test_model(),
        &ToolSelection::only([
            "search_web",
            "read",
            "alias_only",
            "read_url",
            "find_files",
            "execute_command",
            "todo",
            "code_query",
        ]),
    );
    assert_eq!(
        selected.iter().map(|tool| tool.name()).collect::<Vec<_>>(),
        ["search_web"]
    );
}

#[test]
fn aliases_cannot_grant_a_different_capability() {
    let tool = make("alias_only");
    let role = nuo_protocol::AgentDefinition::with_identity("scout", Default::default());
    let template = SpawnTemplate::from_definition(role);
    assert_eq!(tool.aliases(), ["search_web"]);
    assert!(template.definition.tools.scope.admits("search_web"));
    assert!(!template.tool_policy.admits(&tool));
    let pool = ToolSet::from_tools(vec![Arc::new(tool) as Arc<dyn Tool>]);
    assert!(
        template
            .resolve_tools(&pool, &test_model(), &ToolSelection::unrestricted())
            .is_empty()
    );
}

#[test]
fn delegation_requires_the_versioned_package_and_read_only_runtime_contract() {
    let mut role = nuo_protocol::AgentDefinition::with_identity("reader", Default::default())
        .with_tools(ToolSelection::only(["lookup"]));
    role.tools.bindings.tools.insert(
        "lookup".into(),
        nuo_protocol::extension_contract::ToolBinding {
            package: "catalog".into(),
            version: Some("^1".into()),
        },
    );
    role.delegation.tools.push("lookup".into());
    let mut catalog = nuo_protocol::SpawnCatalog::default();
    catalog
        .insert(SpawnTemplate::from_definition(role))
        .unwrap();
    let valid = || Stub {
        package: Some(("catalog", Some("1.2.3"))),
        admitted: true,
        ..make("lookup")
    };
    let admitted = |catalog: &nuo_protocol::SpawnCatalog, tool: Stub| {
        let pool = ToolSet::from_tools([Arc::new(tool) as Arc<dyn Tool>]);
        !catalog
            .get("reader")
            .unwrap()
            .resolve_tools(&pool, &test_model(), &ToolSelection::unrestricted())
            .is_empty()
    };
    assert!(!admitted(&catalog, valid()));
    for wrong in [
        "reader/other/lookup",
        "another/catalog/lookup",
        "reader/catalog/lookup_other",
    ] {
        catalog.apply_delegated_tools(&[wrong.to_owned().try_into().unwrap()]);
        assert!(!admitted(&catalog, valid()));
    }
    catalog.apply_delegated_tools(&["reader/catalog/lookup".to_owned().try_into().unwrap()]);
    assert!(admitted(&catalog, valid()));
    let pinned = catalog.get("reader").unwrap();
    let mut refreshed = nuo_protocol::SpawnCatalog::default();
    refreshed.insert(pinned.clone()).unwrap();
    refreshed.apply_delegated_tools(&[
        "reader/catalog/lookup".to_owned().try_into().unwrap(),
        "another/catalog/lookup".to_owned().try_into().unwrap(),
    ]);
    assert!(Arc::ptr_eq(&pinned, &refreshed.get("reader").unwrap()));
    for invalid in [
        Stub {
            package: None,
            ..valid()
        },
        Stub {
            package: Some(("another", Some("1.2.3"))),
            ..valid()
        },
        Stub {
            package: Some(("catalog", None)),
            ..valid()
        },
        Stub {
            package: Some(("catalog", Some("2.0.0"))),
            ..valid()
        },
        Stub {
            admitted: false,
            ..valid()
        },
        Stub {
            alias: true,
            ..valid()
        },
        Stub {
            risk: nuo_protocol::RiskProfile::Destructive,
            ..valid()
        },
        Stub {
            effect: nuo_protocol::EffectClass::FileBytes,
            ..valid()
        },
        Stub {
            affects_control_flow: true,
            ..valid()
        },
        with_user(valid()),
        with_spawn(valid()),
    ] {
        assert!(!admitted(&catalog, invalid));
    }
    catalog.apply_delegated_tools(&[]);
    assert!(!Arc::ptr_eq(&pinned, &catalog.get("reader").unwrap()));
    assert!(!admitted(&catalog, valid()));
}
