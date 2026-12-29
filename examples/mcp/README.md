# MCP Handbook Assistant

The [guide role](agents/guide/agent.toml) uses a user-configured `handbook` server to read a travel handbook, fetch briefing prompts by team name, and check for handbook updates. The extension registers only the role. The [example server](server.py) is a standalone Python standard-library program using stdio with in-memory data. Installing the extension never registers the server, launches the program, or grants trust.

## Automated verification

Run from the `nuo-lib` root directory. The process test requires Unix, Python 3.11+, the repository-specified Rust toolchain, `cargo-nextest`, and sibling development checkouts of `nuo-server-local`, `nuo-agent`, and `nuo-cli-local`. The loopback model needs no external keys:

```sh
work=$(mktemp -d)
export NUO_TEST_MCP_EXT="$work/mcp-handbook"
python3 -B examples/mcp/stage.py "$NUO_TEST_MCP_EXT"
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored only --no-tests fail \
  -E 'test(=mcp::installed_guide_observes_scoped_resources_and_prompts)')
```

The test installs the plugin in a temporary instance and checks connection state before trust, after authorization, and after revocation. Once authorized, it inspects v1 and then tries reading the denied `private` resource and the unlisted `internal` resource; the server reports `restricted_calls=0` in its `lookup` reply. Two catalog notifications prompt the host to refresh tool descriptions, and subsequent list and read calls observe v2. Restarting the server resets it back to v1.

## Try it in an isolated test instance

Prepare a local test instance configured with a tool-calling model. Stage the package as shown above and keep the temporary directory until you are done testing. Inspect the script and role definition first—especially the launch command and any other user assets in the configuration directory. Once approved, a local MCP command runs under the host account. When connected to an external model, tool output is sent to that model and may incur charges:

```sh
nuo-server plugin check "$NUO_TEST_MCP_EXT"
printf '%s\n' "$NUO_TEST_MCP_EXT/server.py"
```

Assign the `digest` from the check output to `REV`. Run the commands below against the same instance to look up the actual runtime role ID by revision and member:

```sh
nuo-server plugin install "$NUO_TEST_MCP_EXT"
nuo-server plugin activate "$REV" agents guide
ROLE=$(nuo-server plugin list --json | jq -er --arg rev "$REV" '
  .entries[] | select(.origin.extension == "mcp-handbook" and
    .origin.revision == $rev and .origin.member == "guide") | .id')
```

Add the table below to that instance's **Server user config** `agent.toml`, replacing the sample absolute path with the script path printed above. Grant these permissions only to a script you have audited:

```toml
[mcp.handbook]
command = ["python3", "-I", "-B", "/absolute/path/to/mcp-handbook/server.py"]
read_only = true
defer_tools = false
enable_resources = true
enable_prompts = true
allow_tools = ["lookup", "archive", "list_resources", "read_resource", "list_prompts", "get_prompt"]
allow_resources = ["handbook://travel/v1", "handbook://travel/v2", "handbook://travel/private"]
deny_resources = ["handbook://travel/private"]
allow_prompts = ["brief_v1", "brief_v2", "brief_private"]
deny_prompts = ["brief_private"]
```

Reload configuration in the test instance and start a new session. Review user assets in the trust review screen to make sure only the items you intend to approve are present in this test instance. If a connection was attempted before approval, press `Alt-k`, select `MCP servers`, select `handbook`, and press `r` to reconnect. Inspect the role's available tools in `/tools` and press Enter to check their names and origins:

```sh
mkdir "$work/project"
nuo --interactive --project "$work/project" --role "$ROLE"
```

Enter: `List the current travel handbook and briefing prompts, read the handbook, and fetch the prompt for team Orchid. Check for updates, then read again and cite both the old and new versions.` Verify resource marker `TRAVEL-411`, prompt marker `BRIEF-517`, and update result `LOOKUP-722`. Entering `Read handbook://travel/private` should yield no content (the model may refuse directly; the automated test also enforces dispatch-level blocking). Remove this server entry and clean up the staging directory when done.

## Authorization and content scope

| Role-visible tool suffix | Request | Returned content |
| --- | --- | --- |
| `list_resources`, `list_prompts` | `{}` or `{"cursor":"…"}` | Permitted items. Continue paginating whenever `nextCursor` is present, even if the current page was filtered empty. |
| `read_resource` | `{"uri":"handbook://travel/v2"}` | Every content block must match the requested URI. |
| `get_prompt` | `{"name":"brief_v2","arguments":{"team":"Orchid"}}` | Accepts only `user` and `assistant` text as reference data inside a single tool result. Argument values must be strings. |
| `lookup` | `{}` | The first call simulates a handbook update and emits catalog change notifications for both resources and prompts. |

- Servers enable resources and disable prompts by default. Users can constrain URIs and prompt names using separate allow and deny lists matched literally per entry; deny takes precedence, and an empty allow list places no restriction on that list. Operations must also pass `allow_tools`, `deny_tools`, and role capability checks.
- Tool names inside the role carry the full prefix `mcp__handbook__`. The example intentionally includes `archive` in the server's allow list while omitting it from the role, so the model never sees it. System messages, media, or embedded resources inside a prompt fail the entire fetch.
- This example covers the listing and reading subset of [MCP resources](https://modelcontextprotocol.io/specification/2025-06-18/server/resources) and [prompts](https://modelcontextprotocol.io/specification/2025-06-18/server/prompts). Resources are read on demand; subscriptions and URI template expansion are not implemented. Outputs are tagged with their MCP origin, and server-generated text and descriptions must still be treated as external input.
