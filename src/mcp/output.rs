//! Schemas describe structuredContent; legacy text may use a bare array for drafts.
use serde_json::{Value, json};
use std::sync::Arc;
type Schema = Arc<rmcp::model::JsonObject>;
fn schema(value: Value) -> Schema {
    match value {
        Value::Object(map) => Arc::new(map),
        _ => unreachable!("output schema must be an object"),
    }
}
fn header() -> Value {
    json!({"type":"object","required":["id","subject","from","date","unread","flagged","untrusted"],
 "properties":{
 "id":{"type":"string"},"subject":{"type":"string"},"from":{"type":["string","null"]},"date":{"type":["string","null"]},
 "unread":{"type":"boolean"},"flagged":{"type":"boolean"},"untrusted":{"const":true},
 "message_id":{"type":["string","null"]},"body":{"type":"string"},"truncated":{"type":"boolean"},"attachments":{"type":"integer"}}})
}
fn page() -> Value {
    json!({"type":"object","required":["profile","folder","items","has_more"],"properties":{
 "items":{"type":"array","items":header()},"profile":{"type":"string"},"folder":{"type":"string"},"has_more":{"type":"boolean"},"next_before":{"type":"string"}}})
}
pub(super) fn inbox() -> Schema {
    schema(page())
}
pub(super) fn search() -> Schema {
    let mut v = page();
    v["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("query_fields"));
    v["properties"]["query_fields"] = json!({"const":["from","subject"]});
    schema(v)
}
pub(super) fn read() -> Schema {
    let mut v = header();
    v["required"]
        .as_array_mut()
        .unwrap()
        .extend([json!("body"), json!("truncated")]);
    schema(v)
}
pub(super) fn thread() -> Schema {
    let mut bodies = header();
    bodies["required"]
        .as_array_mut()
        .unwrap()
        .extend([json!("body"), json!("truncated")]);
    schema(
        json!({"type":"object","required":["id","items","untrusted"],
 "properties":{"id":{"type":"string"},"untrusted":{"const":true},"items":{"type":"array","items":header()},
 "matched":{"type":"integer"},"returned":{"type":"integer"},"omitted":{"type":"integer"},"truncated":{"type":"boolean"},
 "header_window":{"type":"integer","const":50},"omitted_ids":{"type":"array","items":{"type":"string"}},
 "truncation_reason":{"enum":[null,"character_budget","message_limit","header_window"]}},
 "oneOf":[page(),{"required":["matched","returned","omitted","omitted_ids","header_window","truncated","truncation_reason"],"properties":{"items":{"type":"array","maxItems":5,"items":bodies}}}]}),
    )
}
pub(super) fn attachments() -> Schema {
    schema(
        json!({"type":"object","required":["id","profile","items","untrusted"],"properties":{
 "id":{"type":"string"},"profile":{"type":"string"},"untrusted":{"const":true},"items":{"type":"array","items":{
 "type":"object","required":["index","filename","size","content_type","untrusted"],"properties":{
 "index":{"type":"integer","minimum":1},"filename":{"type":"string"},"size":{"type":"integer","minimum":0},"content_type":{"type":"string"},"untrusted":{"const":true}}}}}}),
    )
}
fn summary() -> Value {
    json!({"type":"object","required":["id","status","from","to","subject","created","untrusted","revision","expires_at"],"properties":{
 "revision":{"type":"integer","minimum":1},"expires_at":{"type":["string","null"]},
 "id":{"type":"integer"},"status":{"type":"string"},"from":{"type":"string"},"to":{"type":"string"},"subject":{"type":"string"},"created":{"type":"string"},"untrusted":{"const":true}}})
}
pub(super) fn saved() -> Schema {
    let mut v = summary();
    v["required"]
        .as_array_mut()
        .unwrap()
        .extend([json!("body"), json!("parent")]);
    v["properties"]["body"] = json!({"type":"string"});
    v["properties"]["parent"] = json!({"type":["string","null"]});
    schema(v)
}
pub(super) fn drafts() -> Schema {
    schema(
        json!({"type":"object","required":["items"],"properties":{"items":{"type":"array","items":summary(),"maxItems":25}}}),
    )
}
