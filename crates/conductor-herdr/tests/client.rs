//! Runs the client against a socket that plays the Herdr server.

use std::path::Path;
use std::thread;
use std::time::Duration;

use conductor_core::id::{HerdrWorkspaceId, PaneId};
use conductor_fixtures::herdr::{MockSocket, serve};
use conductor_herdr::{Client, Error, SocketClient};
use serde_json::json;

/// Herdr 0.9.5 `agent.list` reply: a full agent, a minimal one, an extra field.
const AGENT_LIST: &str = concat!(
    r#"{"id":"conductor","result":{"type":"agent_list","agents":["#,
    r#"{"pane_id":"w1:p1","terminal_id":"term_661edeaedc5261","workspace_id":"w1","#,
    r#""tab_id":"w1:t1","focused":true,"agent":"claude","agent_status":"working","#,
    r#""revision":7,"cwd":"/repo","field_from_a_newer_herdr":1,"#,
    r#""terminal_title":"◐ parser-rewrite","terminal_title_stripped":"parser-rewrite","#,
    r#""agent_session":{"source":"herdr:claude","agent":"claude","kind":"id","#,
    r#""value":"dd9b1ec0-63ca-4d14-b5c9-1a6f9802d466"}},"#,
    r#"{"pane_id":"w2:p3","terminal_id":"term_661edeaedc5262","workspace_id":"w2","#,
    r#""tab_id":"w2:t1","focused":false,"agent_status":"unknown","revision":1}"#,
    r#"]}}"#,
    "\n"
);

#[test]
fn agent_list_returns_the_agents() {
    let (socket, requests) = serve(&[AGENT_LIST]).unwrap();

    let agents = SocketClient::new(socket.path()).agent_list().unwrap();

    let request: serde_json::Value =
        serde_json::from_str(&requests.join().unwrap().unwrap()[0]).unwrap();
    assert_eq!(
        request,
        json!({"id": "conductor", "method": "agent.list", "params": {}})
    );

    assert_eq!(agents.len(), 2);
    let claude = &agents[0];
    assert_eq!(claude.pane_id.as_str(), "w1:p1");
    assert_eq!(claude.terminal_id.as_str(), "term_661edeaedc5261");
    assert_eq!(claude.workspace_id.as_str(), "w1");
    assert_eq!(claude.kind.as_deref(), Some("claude"));
    assert_eq!(claude.status, "working");
    assert_eq!(
        claude.session_id.as_ref().map(|id| id.as_str()),
        Some("dd9b1ec0-63ca-4d14-b5c9-1a6f9802d466")
    );
    // Herdr has removed the status mark of the agent from the title.
    assert_eq!(claude.title.as_deref(), Some("parser-rewrite"));

    let unknown = &agents[1];
    assert_eq!(unknown.pane_id.as_str(), "w2:p3");
    assert_eq!(unknown.kind.as_deref(), None);
    assert_eq!(unknown.session_id.as_ref(), None);
    assert_eq!(unknown.title.as_deref(), None);
}

#[test]
fn each_call_opens_a_new_connection() {
    let (socket, requests) = serve(&[AGENT_LIST, AGENT_LIST]).unwrap();
    let client = SocketClient::new(socket.path());

    assert_eq!(client.agent_list().unwrap().len(), 2);
    assert_eq!(client.agent_list().unwrap().len(), 2);
    assert_eq!(requests.join().unwrap().unwrap().len(), 2);
}

#[test]
fn error_reply_is_returned_as_api_error() {
    let (socket, _requests) = serve(&[concat!(
        r#"{"id":"conductor","error":{"code":"invalid_request","message":"bad"}}"#,
        "\n"
    )])
    .unwrap();

    let error = SocketClient::new(socket.path()).agent_list().unwrap_err();

    assert!(
        matches!(&error, Error::Api { code, message, .. }
            if code == "invalid_request" && message == "bad"),
        "{error:?}"
    );
}

#[test]
fn silent_server_gives_a_timeout() {
    let (socket, listener) = MockSocket::bind().unwrap();
    let server = thread::spawn(move || {
        let _connection = listener.accept().unwrap();
        thread::sleep(Duration::from_millis(400));
    });

    let error = SocketClient::new(socket.path())
        .with_timeout(Duration::from_millis(50))
        .agent_list()
        .unwrap_err();

    assert!(matches!(error, Error::Timeout), "{error:?}");
    server.join().unwrap();
}

#[test]
fn missing_socket_is_a_connect_error() {
    let (socket, listener) = MockSocket::bind().unwrap();
    drop(listener);
    std::fs::remove_file(socket.path()).unwrap();

    let error = SocketClient::new(socket.path()).agent_list().unwrap_err();

    assert!(
        matches!(&error, Error::Connect { socket: tried, .. } if tried == socket.path()),
        "{error:?}"
    );
}

#[test]
fn reply_that_is_not_json_is_invalid() {
    let (socket, _requests) = serve(&["not json\n"]).unwrap();

    let error = SocketClient::new(socket.path()).agent_list().unwrap_err();

    assert!(matches!(error, Error::InvalidReply(_)), "{error:?}");
}

#[test]
fn reply_with_an_empty_id_is_invalid() {
    let (socket, _requests) = serve(&[concat!(
        r#"{"id":"conductor","result":{"type":"agent_list","agents":["#,
        r#"{"pane_id":"","terminal_id":"term_1","workspace_id":"w1","agent_status":"idle"}"#,
        r#"]}}"#,
        "\n"
    )])
    .unwrap();

    let error = SocketClient::new(socket.path()).agent_list().unwrap_err();

    assert!(matches!(error, Error::InvalidReply(_)), "{error:?}");
}

#[test]
fn pane_list_asks_for_one_workspace() {
    let (socket, requests) = serve(&[concat!(
        r#"{"id":"conductor","result":{"type":"pane_list","panes":["#,
        r#"{"pane_id":"w1:p1","terminal_id":"term_1","workspace_id":"w1","tab_id":"w1:t1","#,
        r#""focused":true,"agent_status":"unknown","revision":0},"#,
        r#"{"pane_id":"w1:p2","terminal_id":"term_2","workspace_id":"w1","tab_id":"w1:t1","#,
        r#""focused":false,"label":"notes","terminal_title":"herdr-conductor-tui","#,
        r#""agent_status":"unknown","revision":0}"#,
        r#"]}}"#,
        "\n"
    )])
    .unwrap();
    let workspace = HerdrWorkspaceId::new("w1").unwrap();

    let panes = SocketClient::new(socket.path())
        .pane_list(Some(&workspace))
        .unwrap();

    let request: serde_json::Value =
        serde_json::from_str(&requests.join().unwrap().unwrap()[0]).unwrap();
    assert_eq!(
        request,
        json!({"id": "conductor", "method": "pane.list", "params": {"workspace_id": "w1"}})
    );
    assert_eq!(panes.len(), 2);
    assert_eq!(panes[0].pane_id.as_str(), "w1:p1");
    assert_eq!(panes[0].terminal_title.as_deref(), None);
    assert_eq!(panes[0].agent_session.as_ref(), None);
    assert_eq!(panes[1].pane_id.as_str(), "w1:p2");
    assert_eq!(
        panes[1].terminal_title.as_deref(),
        Some("herdr-conductor-tui")
    );
}

#[test]
fn pane_get_returns_the_current_ids() {
    // Herdr answers a request for the old ID of a moved pane with its new IDs.
    let (socket, requests) = serve(&[concat!(
        r#"{"id":"conductor","result":{"type":"pane_info","pane":"#,
        r#"{"pane_id":"w2:p1","terminal_id":"term_1","workspace_id":"w2","tab_id":"w2:t1","#,
        r#""focused":true,"agent":"claude","agent_status":"idle","revision":3,"#,
        r#""agent_session":{"source":"herdr:claude","agent":"claude","kind":"id","#,
        r#""value":"session-1"}}}}"#,
        "\n"
    )])
    .unwrap();

    let pane = SocketClient::new(socket.path())
        .pane_get(&PaneId::new("w1:p1").unwrap())
        .unwrap();

    let request: serde_json::Value =
        serde_json::from_str(&requests.join().unwrap().unwrap()[0]).unwrap();
    assert_eq!(
        request,
        json!({"id": "conductor", "method": "pane.get", "params": {"pane_id": "w1:p1"}})
    );
    assert_eq!(pane.pane_id.as_str(), "w2:p1");
    assert_eq!(pane.terminal_id.as_str(), "term_1");
    assert_eq!(pane.workspace_id.as_str(), "w2");
    assert_eq!(
        pane.agent_session.as_ref().map(|session| session.as_str()),
        Some("session-1")
    );
}

#[test]
fn workspace_get_returns_the_worktree_folder() {
    let (socket, _requests) = serve(&[concat!(
        r#"{"id":"conductor","result":{"type":"workspace_info","workspace":"#,
        r#"{"workspace_id":"w1","number":1,"label":"fix-login","focused":true,"#,
        r#""pane_count":1,"tab_count":1,"active_tab_id":"w1:t1","agent_status":"idle","#,
        r#""worktree":{"repo_key":"k","repo_name":"app","repo_root":"/repo","#,
        r#""checkout_path":"/repo/.worktrees/fix-login","is_linked_worktree":true}}}}"#,
        "\n"
    )])
    .unwrap();
    let id = HerdrWorkspaceId::new("w1").unwrap();

    let workspace = SocketClient::new(socket.path()).workspace_get(&id).unwrap();

    assert_eq!(
        workspace.worktree_path.as_deref(),
        Some(Path::new("/repo/.worktrees/fix-login"))
    );
}

#[test]
fn workspace_get_returns_the_name() {
    let (socket, requests) = serve(&[concat!(
        r#"{"id":"conductor","result":{"type":"workspace_info","workspace":"#,
        r#"{"workspace_id":"w1","number":1,"label":"PersonalProjects","focused":true,"#,
        r#""pane_count":2,"tab_count":1,"active_tab_id":"w1:t1","agent_status":"idle"}}}"#,
        "\n"
    )])
    .unwrap();
    let id = HerdrWorkspaceId::new("w1").unwrap();

    let workspace = SocketClient::new(socket.path()).workspace_get(&id).unwrap();

    let request: serde_json::Value =
        serde_json::from_str(&requests.join().unwrap().unwrap()[0]).unwrap();
    assert_eq!(
        request,
        json!({"id": "conductor", "method": "workspace.get", "params": {"workspace_id": "w1"}})
    );
    assert_eq!(workspace.workspace_id, id);
    assert_eq!(workspace.label, "PersonalProjects");
    assert_eq!(workspace.worktree_path.as_deref(), None);
}

#[test]
fn plugin_pane_open_and_close_send_the_ids() {
    let (socket, requests) = serve(&[
        concat!(
            r#"{"id":"conductor","result":{"type":"plugin_pane_opened","plugin_pane":"#,
            r#"{"plugin_id":"example.board","entrypoint":"board","pane":{"pane_id":"w1:p2"}}}}"#,
            "\n"
        ),
        concat!(
            r#"{"id":"conductor","result":{"type":"plugin_pane_closed","pane_id":"w1:p2"}}"#,
            "\n"
        ),
    ])
    .unwrap();
    let client = SocketClient::new(socket.path());

    client
        .plugin_pane_open("example.board", "board", &PaneId::new("w1:p1").unwrap())
        .unwrap();
    client
        .plugin_pane_close(&PaneId::new("w1:p2").unwrap())
        .unwrap();

    let requests: Vec<serde_json::Value> = requests
        .join()
        .unwrap()
        .unwrap()
        .iter()
        .map(|request| serde_json::from_str(request).unwrap())
        .collect();
    assert_eq!(
        requests,
        [
            json!({"id": "conductor", "method": "plugin.pane.open", "params": {
                "plugin_id": "example.board", "entrypoint": "board", "target_pane_id": "w1:p1"
            }}),
            json!({"id": "conductor", "method": "plugin.pane.close", "params": {
                "pane_id": "w1:p2"
            }}),
        ]
    );
}

/// Run: `cargo test -p conductor-herdr --test client -- --ignored --nocapture`
#[test]
#[ignore = "needs a running Herdr server; run inside a Herdr pane"]
fn live_agent_list() {
    let socket = std::env::var_os("HERDR_SOCKET_PATH").expect("HERDR_SOCKET_PATH is not set");

    let agents = SocketClient::new(socket).agent_list().unwrap();

    for agent in &agents {
        println!(
            "{} {} {} kind={:?} status={} session={:?}",
            agent.workspace_id,
            agent.pane_id,
            agent.terminal_id,
            agent.kind.as_deref(),
            agent.status,
            agent.session_id.as_ref().map(|id| id.as_str()),
        );
    }
}

#[test]
fn pane_list_without_a_workspace_asks_for_the_panes_of_every_workspace() {
    let (socket, requests) = serve(&[concat!(
        r#"{"id":"conductor","result":{"type":"pane_list","panes":["#,
        r#"{"pane_id":"w1:p1","terminal_id":"term_1","workspace_id":"w1"},"#,
        r#"{"pane_id":"w2:p1","terminal_id":"term_2","workspace_id":"w2"}]}}"#,
        "\n"
    )])
    .unwrap();

    let panes = SocketClient::new(socket.path()).pane_list(None).unwrap();

    let request: serde_json::Value =
        serde_json::from_str(&requests.join().unwrap().unwrap()[0]).unwrap();
    assert_eq!(
        request,
        json!({"id": "conductor", "method": "pane.list", "params": {}})
    );
    let ids: Vec<&str> = panes.iter().map(|pane| pane.pane_id.as_str()).collect();
    assert_eq!(ids, ["w1:p1", "w2:p1"]);
}

#[test]
fn workspace_list_returns_every_workspace() {
    let (socket, requests) = serve(&[concat!(
        r#"{"id":"conductor","result":{"type":"workspace_list","workspaces":["#,
        r#"{"workspace_id":"w1","number":1,"label":"one","focused":true},"#,
        r#"{"workspace_id":"w2","number":2,"label":"two","focused":false}]}}"#,
        "\n"
    )])
    .unwrap();

    let workspaces = SocketClient::new(socket.path()).workspace_list().unwrap();

    let request: serde_json::Value =
        serde_json::from_str(&requests.join().unwrap().unwrap()[0]).unwrap();
    assert_eq!(
        request,
        json!({"id": "conductor", "method": "workspace.list", "params": {}})
    );
    let labels: Vec<&str> = workspaces
        .iter()
        .map(|workspace| workspace.label.as_str())
        .collect();
    assert_eq!(labels, ["one", "two"]);
}
