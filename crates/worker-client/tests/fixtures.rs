//! The Rust side of protocol v1 against the shared fixtures in
//! `runtime/protocol/fixtures/`, which the JavaScript side reads too.

use std::fs;
use std::path::{Path, PathBuf};
use worker_client::protocol::{
    DecodeError, FromWorker, Outcome, ToWorker, decode_from_worker, decode_from_worker_with,
    decode_to_worker, encode,
};

fn fixtures(sub: &str) -> Vec<(String, String)> {
    let dir: PathBuf =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime/protocol/fixtures").join(sub);
    let mut out: Vec<(String, String)> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("directory entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| {
            let name = format!("{sub}/{}", p.file_name().expect("file name").to_string_lossy());
            (name, fs::read_to_string(&p).expect("fixture"))
        })
        .collect();
    out.sort();
    assert!(!out.is_empty(), "no fixtures in {sub}");
    out
}

// A null optional field means absent, and encoding leaves absent fields out.
fn without_nulls(v: &mut serde_json::Value) {
    if let Some(o) = v.as_object_mut() {
        o.retain(|_, x| !x.is_null());
        o.values_mut().for_each(without_nulls);
    }
}

fn with_default_options(mut v: serde_json::Value) -> serde_json::Value {
    without_nulls(&mut v);
    if let Some(o) = v.as_object_mut()
        && o.get("type") == Some(&serde_json::json!("run"))
    {
        o.entry("options").or_insert_with(|| serde_json::json!({}));
    }
    v
}

fn same_json(a: &str, b: &serde_json::Value, name: &str) {
    let a: serde_json::Value = serde_json::from_str(a).expect("json");
    assert_eq!(&a, b, "{name}: round trip changed the message");
}

#[test]
fn messages_to_the_worker_decode_and_round_trip() {
    for (name, json) in fixtures("to-worker") {
        let msg: ToWorker = decode_to_worker(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
        let again = encode(&msg);
        assert_eq!(decode_to_worker(&again).as_ref(), Ok(&msg), "{name}");
        // Encoding keeps every field the fixture has; a run without
        // `options` gets the default, empty ones.
        let want = with_default_options(serde_json::from_str(&json).expect("json"));
        let got = with_default_options(serde_json::from_str(&again).expect("json"));
        same_json(&got.to_string(), &want, &name);
    }
}

#[test]
fn messages_from_the_worker_decode() {
    for (name, json) in fixtures("from-worker") {
        let msg: FromWorker = decode_from_worker(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
        // Round trip through serde: the message decodes to itself.
        let mut value = serde_json::to_value(&msg).expect("encode");
        value.as_object_mut().expect("object").insert("protocol".into(), 1.into());
        assert_eq!(decode_from_worker(&value.to_string()).as_ref(), Ok(&msg), "{name}");
    }
}

#[test]
fn a_trace_passed_apart_decodes_the_same_and_is_not_copied() {
    for (name, json) in fixtures("from-worker") {
        let mut value: serde_json::Value = serde_json::from_str(&json).expect("json");
        let trace = value.as_object_mut().and_then(|o| o.remove("json")).map(|v| match v {
            serde_json::Value::String(s) => s,
            v => panic!("{name}: json is {v}"),
        });
        let at = trace.as_ref().map(|s| s.as_ptr());
        let msg =
            decode_from_worker_with(&value.to_string(), trace).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(Ok(&msg), decode_from_worker(&json).as_ref(), "{name}");
        // The trace is moved into the message, not copied: a copy of a
        // trace of megabytes is what passing it apart saves.
        if let FromWorker::Result { outcome: Outcome::Run { json }, .. } = &msg {
            assert_eq!(Some(json.as_ptr()), at, "{name}: the trace was copied");
        }
    }
    // A trace passed apart still goes through the checks.
    let bad = r#"{"protocol":1,"type":"result","runId":-1,"phase":"run","timings":{}}"#;
    assert!(matches!(decode_from_worker_with(bad, Some("{}".into())), Err(DecodeError::Invalid(_))));
    let other = r#"{"protocol":2,"type":"result","runId":1,"phase":"run","timings":{}}"#;
    assert_eq!(decode_from_worker_with(other, Some("{}".into())), Err(DecodeError::Version(2)));
}

#[test]
fn invalid_messages_are_refused_as_invalid() {
    for (name, json) in fixtures("invalid") {
        let r = if name.starts_with("invalid/to-worker-") {
            decode_to_worker(&json).map(|_| ())
        } else {
            decode_from_worker(&json).map(|_| ())
        };
        assert!(matches!(r, Err(DecodeError::Invalid(_))), "{name}: {r:?}");
    }
}

#[test]
fn another_protocol_is_a_version_mismatch() {
    for (name, json) in fixtures("version") {
        let r = if name.starts_with("version/to-worker-") {
            decode_to_worker(&json).map(|_| ())
        } else {
            decode_from_worker(&json).map(|_| ())
        };
        assert_eq!(r, Err(DecodeError::Version(2)), "{name}");
    }
}

#[test]
fn each_direction_refuses_the_other() {
    for (name, json) in fixtures("to-worker") {
        assert!(decode_from_worker(&json).is_err(), "{name}");
    }
    for (name, json) in fixtures("from-worker") {
        assert!(decode_to_worker(&json).is_err(), "{name}");
    }
}
