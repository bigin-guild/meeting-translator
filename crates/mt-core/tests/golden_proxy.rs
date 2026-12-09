//! Parity tier 1: `mt_core::proxy` against what urllib.request, websockets and the anthropic SDK chose on Windows,
//! recorded in `tests/golden/proxy.json`.

use mt_core::proxy::{
    InternetSettings, ProxyError, RegValue, environ, fnmatch, getproxies, getproxies_environment,
    getproxies_registry, http_client_address, parse_proxy_urllib, proxy_bypass, sdk_mounts,
    sdk_proxy_for, urllib_request, urllib_route, ws_get_proxy, ws_parse_proxy,
};
use serde_json::{Value, json};

fn golden() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/proxy.json");
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/proxy.json is missing: run python tests/golden_test.py --write proxy <baseline label>",
    );
    serde_json::from_str(&raw).expect("tests/golden/proxy.json is not valid JSON")
}

fn cases<'a>(g: &'a Value, kind: &str) -> &'a [Value] {
    let list = g[kind]
        .as_array()
        .unwrap_or_else(|| panic!("no `{kind}` cases"));
    assert!(!list.is_empty(), "no `{kind}` cases");
    list
}

fn reg_value(v: &Value) -> Option<RegValue> {
    if v.is_null() {
        return None;
    }
    let raw = &v[1];
    Some(match v[0].as_str().expect("a registry type") {
        "dword" => RegValue::Dword(raw.as_u64().unwrap() as u32),
        "qword" => RegValue::Qword(raw.as_u64().unwrap()),
        "sz" | "expand_sz" => RegValue::Sz(raw.as_str().unwrap().into()),
        "multi_sz" => RegValue::MultiSz(
            raw.as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect(),
        ),
        "binary" => {
            let hex = raw.as_str().unwrap();
            RegValue::Binary(
                (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect(),
            )
        }
        other => panic!("unknown registry type {other}"),
    })
}

fn settings(case: &Value) -> Option<InternetSettings> {
    let reg = &case["reg"];
    if reg.is_null() {
        return None;
    }
    Some(InternetSettings {
        proxy_enable: reg_value(&reg["ProxyEnable"]),
        proxy_server: reg_value(&reg["ProxyServer"]),
        proxy_override: reg_value(&reg["ProxyOverride"]),
    })
}

fn env(case: &Value) -> Vec<(String, String)> {
    let pairs: Vec<(String, String)> = case["env"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p[0].as_str().unwrap().into(), p[1].as_str().unwrap().into()))
        .collect();
    environ(&pairs)
}

fn table(t: &[(String, String)]) -> Value {
    json!(t.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>())
}

fn error(e: &ProxyError) -> Value {
    let reason = match e.kind {
        "InvalidProxy" | "ValueError" | "ImportError" | "InvalidURL" => json!(e.message),
        _ => Value::Null,
    };
    json!({"error": e.kind, "reason": reason})
}

// The inputs of a recorded list of [input, output] pairs.
fn firsts(v: &Value) -> Vec<&str> {
    v.as_array()
        .expect("a recorded list")
        .iter()
        .map(|pair| pair[0].as_str().unwrap())
        .collect()
}

#[test]
fn urllib_matches_python() {
    let g = golden();
    let mut failures = Vec::new();
    for case in cases(&g, "cases") {
        let (id, out) = (&case["id"], &case["out"]);
        let (environ, reg) = (env(case), settings(case));
        let mut check = |what: &str, got: Value, want: &Value| {
            if got != *want {
                failures.push(format!("{id} {what}: rust {got} != python {want}"));
            }
        };
        check(
            "environment",
            table(&getproxies_environment(&environ)),
            &out["environment"],
        );
        check(
            "registry",
            table(&getproxies_registry(reg.as_ref())),
            &out["registry"],
        );
        let proxies = getproxies(&environ, reg.as_ref());
        check("getproxies", table(&proxies), &out["getproxies"]);
        let bypass: Vec<Value> = firsts(&out["bypass"])
            .into_iter()
            .map(|h| json!([h, proxy_bypass(h, &environ, reg.as_ref())]))
            .collect();
        check("bypass", json!(bypass), &out["bypass"]);
        let routes: Vec<Value> = firsts(&out["urllib"])
            .into_iter()
            .map(|u| {
                let (req_type, req_host) = urllib_request(u).expect("a URL with a scheme");
                let got = match urllib_route(&proxies, &req_type, &req_host, |h| {
                    proxy_bypass(h, &environ, reg.as_ref())
                }) {
                    Err(e) => error(&e),
                    Ok(None) => Value::Null,
                    Ok(Some(r)) => {
                        let https = req_type == "https";
                        let reopen = r.proxy_type != req_type && !https;
                        let connect = (!reopen)
                            .then(|| http_client_address(&r.hostport, if https { 443 } else { 80 }))
                            .flatten();
                        json!({
                            "connect": connect.map(|(h, p)| json!([h, p])),
                            "host": r.hostport,
                            "type": if https { "https" } else { r.proxy_type.as_str() },
                            "tunnel": if https { json!(req_host) } else { Value::Null },
                            "auth": r.basic,
                            "reopen": reopen,
                        })
                    }
                };
                json!([u, got])
            })
            .collect();
        check("urllib", json!(routes), &out["urllib"]);
    }
    for case in cases(&g, "parse") {
        let got = match parse_proxy_urllib(case["in"].as_str().unwrap()) {
            Ok(p) => {
                json!({"scheme": p.scheme, "user": p.user, "password": p.password, "hostport": p.hostport})
            }
            Err(e) => error(&e),
        };
        if got != case["urllib"] {
            failures.push(format!(
                "parse {}: rust {got} != python {}",
                case["id"], case["urllib"]
            ));
        }
    }
    for case in cases(&g, "fnmatch") {
        let got = fnmatch(
            case["in"][0].as_str().unwrap(),
            case["in"][1].as_str().unwrap(),
        );
        if json!(got) != case["out"] {
            failures.push(format!("fnmatch {}: rust {got}", case["id"]));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn ws_uri(url: &str) -> (String, u16, bool) {
    let secure = url.starts_with("wss://");
    let rest = url.split_once("://").unwrap().1;
    let authority = rest.split(['/', '?', '#']).next().unwrap();
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h.to_lowercase(), p.parse().expect("a port")),
        None => (authority.to_lowercase(), if secure { 443 } else { 80 }),
    };
    (host, port, secure)
}

#[test]
fn websockets_and_sdk_match_python() {
    let g = golden();
    let mut failures = Vec::new();
    for case in cases(&g, "cases") {
        let (id, out) = (&case["id"], &case["out"]);
        let (environ, reg) = (env(case), settings(case));
        let ws: Vec<Value> = firsts(&out["ws"])
            .into_iter()
            .map(|u| {
                let (host, port, secure) = ws_uri(u);
                let got = match ws_get_proxy(&host, port, secure, &environ, reg.as_ref()) {
                    None => json!({"proxy": null}),
                    Some(p) => {
                        let parsed = match ws_parse_proxy(&p) {
                            Ok(w) => json!({"scheme": w.scheme, "host": w.host, "port": w.port,
                                            "username": w.username, "password": w.password}),
                            Err(e) => error(&e),
                        };
                        json!({"proxy": p, "parsed": parsed})
                    }
                };
                json!([u, got])
            })
            .collect();
        if json!(ws) != out["ws"] {
            failures.push(format!(
                "{id} ws: rust {} != python {}",
                json!(ws),
                out["ws"]
            ));
        }
        let mounts = sdk_mounts(&getproxies(&environ, reg.as_ref()));
        let got_mounts = json!(
            mounts
                .iter()
                .map(|(k, v)| json!([k, v]))
                .collect::<Vec<_>>()
        );
        if got_mounts != out["sdk_mounts"] {
            failures.push(format!(
                "{id} sdk_mounts: rust {got_mounts} != python {}",
                out["sdk_mounts"]
            ));
        }
        let sdk: Vec<Value> = firsts(&out["sdk"])
            .into_iter()
            .map(|u| {
                let got = match sdk_proxy_for(&mounts, u) {
                    Err(e) => error(&e),
                    Ok(None) => Value::Null,
                    Ok(Some(p)) => {
                        json!({"scheme": p.scheme, "host": p.host, "port": p.port, "auth": p.basic})
                    }
                };
                json!([u, got])
            })
            .collect();
        if json!(sdk) != out["sdk"] {
            failures.push(format!(
                "{id} sdk: rust {} != python {}",
                json!(sdk),
                out["sdk"]
            ));
        }
    }
    for case in cases(&g, "parse") {
        let got = match ws_parse_proxy(case["in"].as_str().unwrap()) {
            Ok(w) => json!({"scheme": w.scheme, "host": w.host, "port": w.port,
                            "username": w.username, "password": w.password}),
            Err(e) => error(&e),
        };
        if got != case["ws"] {
            failures.push(format!(
                "parse {}: rust {got} != python {}",
                case["id"], case["ws"]
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
