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

// Properties supplied here are required. Add optional fields afterwards.
fn object(properties: Value) -> Value {
    let required: Vec<_> = properties.as_object().unwrap().keys().collect();
    json!({"type":"object", "additionalProperties":false,
           "required":required, "properties":properties})
}

fn strings() -> Value {
    json!({"type":"array", "items":{"type":"string"}})
}

fn header() -> Value {
    object(json!({
        "id":{"type":"string"}, "subject":{"type":"string"},
        "from":{"type":["string","null"]}, "date":{"type":["string","null"]},
        "unread":{"type":"boolean"}, "flagged":{"type":"boolean"}, "untrusted":{"const":true}
    }))
}

fn identifiers() -> Value {
    json!({"message_id":{"type":["string","null"]},
           "references":strings(), "in_reply_to":strings()})
}

fn full_header() -> Value {
    let mut fields = header()["properties"].take();
    fields
        .as_object_mut()
        .unwrap()
        .append(identifiers().as_object_mut().unwrap());
    object(fields)
}

fn page(item: Value) -> Value {
    let mut page = object(json!({
        "items":{"type":"array","items":item}, "profile":{"type":"string"},
        "folder":{"type":"string"}, "has_more":{"type":"boolean"}
    }));
    page["properties"]["next_before"] = json!({"type":"string"});
    page
}

pub(super) fn inbox() -> Schema {
    schema(page(full_header()))
}

pub(super) fn search() -> Schema {
    let mut page = page(full_header());
    page["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("query_fields"));
    let fields = &mut page["properties"];
    fields["query_fields"] = strings();
    fields["query_fields"]["const"] = json!(["from", "subject"]);
    fields["partial"] = json!({"type":"boolean"});
    fields["scanned"] = json!({"type":"integer","minimum":0});
    fields["skipped"] = json!({"type":"integer","minimum":0});
    schema(page)
}

fn add_body(fields: &mut Value) {
    fields["body"] = json!({"type":"string"});
    fields["truncated"] = json!({"type":"boolean"});
}

pub(super) fn read() -> Schema {
    let mut fields = full_header()["properties"].take();
    add_body(&mut fields);
    fields["attachments"] = json!({"type":"integer","minimum":0});
    let mut read = object(fields);
    let link = object(json!({"url":{"type":"string"}, "untrusted":{"const":true}}));
    read["properties"]["links"] = json!({"type":"array","maxItems":50,"items":link});
    schema(read)
}

pub(super) fn thread() -> Schema {
    // Compact pages omit identifiers; conversation bodies always use compact headers.
    let mut item = header();
    item["properties"]
        .as_object_mut()
        .unwrap()
        .append(identifiers().as_object_mut().unwrap());
    let mut headers = page(item.clone());
    headers["required"]
        .as_array_mut()
        .unwrap()
        .extend([json!("id"), json!("untrusted")]);
    headers["properties"]["id"] = json!({"type":"string"});
    headers["properties"]["untrusted"] = json!({"const":true});

    let mut body = header()["properties"].take();
    add_body(&mut body);
    let context = object(json!({
        "id":{"type":"string"}, "untrusted":{"const":true},
        "items":{"type":"array","maxItems":5,"items":object(body)},
        "matched":{"type":"integer"}, "returned":{"type":"integer"},
        "omitted":{"type":"integer"}, "truncated":{"type":"boolean"},
        "header_window":{"type":"integer","const":50}, "omitted_ids":strings(),
        "truncation_reason":{"enum":[null,"character_budget","message_limit","header_window"]}
    }));

    // Keep the union discoverable without requiring clients to interpret oneOf.
    let mut root = object(json!({"id":{"type":"string"}, "untrusted":{"const":true},
                                 "items":{"type":"array","items":item}}));
    for branch in [&headers, &context] {
        for (key, field) in branch["properties"].as_object().unwrap() {
            if key != "items" {
                root["properties"][key] = field.clone();
            }
        }
    }
    add_body(&mut root["properties"]["items"]["items"]["properties"]);
    root["oneOf"] = json!([headers, context]);
    schema(root)
}

pub(super) fn attachments() -> Schema {
    let part = object(json!({
        "index":{"type":"integer","minimum":1}, "filename":{"type":"string"},
        "size":{"type":"integer","minimum":0}, "content_type":{"type":"string"},
        "untrusted":{"const":true}
    }));
    schema(object(json!({
        "id":{"type":"string"}, "profile":{"type":"string"}, "untrusted":{"const":true},
        "items":{"type":"array","items":part}
    })))
}

fn summary() -> Value {
    let attachment = object(json!({
        "filename":{"type":"string"}, "size":{"type":"integer","minimum":0},
        "sha256":{"type":"string","pattern":"^[0-9a-f]{64}$"}
    }));
    let mut summary = object(json!({
        "revision":{"type":"integer","minimum":1}, "expires_at":{"type":["string","null"]},
        "id":{"type":"integer"}, "status":{"type":"string"}, "from":{"type":"string"},
        "to":{"type":"string"}, "subject":{"type":"string"}, "created":{"type":"string"},
        "untrusted":{"const":true}
    }));
    summary["properties"]["cc"] = strings();
    summary["properties"]["attachments"] = json!({"type":"array","items":attachment});
    summary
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
    schema(object(json!({
        "items":{"type":"array","items":summary(),"maxItems":50},
        "has_more":{"type":"boolean"},
        "next_before":{"type":["integer","null"],"minimum":1}
    })))
}
