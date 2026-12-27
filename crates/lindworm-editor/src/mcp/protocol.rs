use serde_json::{Value, json};

use super::{Home, tools};

/// Since this one, there is no handshake, and every request names its version.
const NEWEST: &str = "2026-07-28";
/// Those that start with `initialize`, from the newest to the oldest.
const WITH_HANDSHAKE: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";

const NOT_JSON: i32 = -32700;
const NOT_A_REQUEST: i32 = -32600;
const UNKNOWN_METHOD: i32 = -32601;
const WRONG_PARAMETERS: i32 = -32602;
const UNKNOWN_VERSION: i32 = -32022;

struct Failure {
    code: i32,
    message: String,
    data: Option<Value>,
}

/// Answers one message. Notifications have no answer.
pub fn answer(line: &str, home: &Home) -> Option<Value> {
    let failed = |id: &Value, failure: Failure| {
        let mut error = json!({ "code": failure.code, "message": failure.message });
        if let Some(data) = failure.data {
            error["data"] = data;
        }
        Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }))
    };
    let message: Value = match serde_json::from_str(line) {
        Ok(message) => message,
        Err(error) => return failed(&Value::Null, failure(NOT_JSON, error.to_string())),
    };
    let id = message.get("id")?;
    let Some(method) = message["method"].as_str() else {
        return failed(id, failure(NOT_A_REQUEST, "`method` is missing"));
    };
    home.calls.begin(id, &message["params"]["_meta"]["progressToken"]);
    // It may have been given up while it waited for its turn.
    if home.calls.is_given_up() {
        return None;
    }
    let result = result(method, &message["params"], home);
    // Who gave up a request does not want to hear of it again.
    if home.calls.is_given_up() {
        return None;
    }
    match result {
        Ok(result) => Some(json!({ "jsonrpc": "2.0", "id": id, "result": result })),
        Err(failure) => failed(id, failure),
    }
}

fn failure(code: i32, message: impl Into<String>) -> Failure {
    Failure { code, message: message.into(), data: None }
}

fn result(method: &str, params: &Value, home: &Home) -> Result<Value, Failure> {
    let version = params["_meta"][VERSION_KEY].as_str();
    if let Some(version) = version.filter(|version| *version != NEWEST) {
        let data = json!({ "supported": [NEWEST], "requested": version });
        let message = "Unsupported protocol version".to_owned();
        return Err(Failure { code: UNKNOWN_VERSION, message, data: Some(data) });
    }
    let server = json!({ "name": "lindworm", "version": env!("CARGO_PKG_VERSION") });
    let mut result = match method {
        "server/discover" => json!({
            "supportedVersions": [NEWEST],
            "capabilities": { "tools": {} },
            "instructions": tools::instructions(),
        }),
        "initialize" => {
            let wanted = params["protocolVersion"].as_str().unwrap_or_default();
            let known = WITH_HANDSHAKE.iter().find(|version| **version == wanted);
            return Ok(json!({
                "protocolVersion": known.unwrap_or(&WITH_HANDSHAKE[0]),
                "capabilities": { "tools": {} },
                "serverInfo": server,
                "instructions": tools::instructions(),
            }));
        }
        "ping" => return Ok(json!({})),
        "tools/list" => json!({ "tools": tools::list() }),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let (text, is_error) = match tools::call(name, &params["arguments"], home) {
                Some(Ok(text)) => (text, false),
                Some(Err(problem)) => (problem, true),
                None => {
                    return Err(failure(WRONG_PARAMETERS, format!("Unknown tool: {name}")));
                }
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
        }
        _ => return Err(failure(UNKNOWN_METHOD, format!("Unknown method: {method}"))),
    };
    if version.is_some() || method == "server/discover" {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({ SERVER_KEY: server });
        if method != "tools/call" {
            // A new version of the editor can have other tools, and an app that kept
            // the old list would never hear of them.
            result["ttlMs"] = json!(0);
            // The instructions name folders of this computer.
            result["cacheScope"] = json!("private");
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(message: &Value) -> Value {
        answer(&message.to_string(), &Home::new(None)).unwrap()
    }

    #[test]
    fn older_programs_can_say_hello() {
        for (wanted, given) in [("2025-06-18", "2025-06-18"), ("1999-01-01", "2025-11-25")] {
            let params = json!({ "protocolVersion": wanted, "capabilities": {} });
            let hello =
                json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params });
            assert_eq!(ask(&hello)["result"]["protocolVersion"], given);
        }
        let done = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert_eq!(answer(&done.to_string(), &Home::new(None)), None);
        let list = ask(&json!({ "jsonrpc": "2.0", "id": "a", "method": "tools/list" }));
        assert_eq!((&list["id"], &list["result"]["ttlMs"]), (&json!("a"), &Value::Null));
    }

    #[test]
    fn newer_programs_need_no_hello() {
        let ask_with = |version: &str, method: &str| {
            let params = json!({ "_meta": { VERSION_KEY: version } });
            ask(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
        };
        let found = ask_with(NEWEST, "server/discover");
        assert_eq!(found["result"]["supportedVersions"], json!([NEWEST]));
        assert_eq!(found["result"]["_meta"][SERVER_KEY]["name"], "lindworm");
        let tools = ask_with(NEWEST, "tools/list");
        assert_eq!(tools["result"]["resultType"], "complete");
        for answer in [&found, &tools] {
            let result = &answer["result"];
            assert_eq!((&result["ttlMs"], &result["cacheScope"]), (&json!(0), &json!("private")));
        }
        assert_eq!(ask_with("2030-01-01", "tools/list")["error"]["code"], UNKNOWN_VERSION);
    }

    #[test]
    fn mistakes_are_answered() {
        let code = |line: &str| answer(line, &Home::new(None)).unwrap()["error"]["code"].clone();
        assert_eq!(code("{"), NOT_JSON);
        assert_eq!(code(r#"{"id":1}"#), NOT_A_REQUEST);
        assert_eq!(code(r#"{"id":1,"method":"dance"}"#), UNKNOWN_METHOD);
        let unknown = r#"{"id":1,"method":"tools/call","params":{"name":"add_ball"}}"#;
        assert_eq!(code(unknown), WRONG_PARAMETERS);
    }
}
