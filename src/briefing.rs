use crate::{Account, inbox::ReadView};
use anyhow::{Context, Result};
use serde_json::{Value, json};

impl Account {
    pub fn conversation(&self, id: &str, remaining: usize) -> Result<Value> {
        let thread = self.thread(id, true)?;
        conversation_page(&thread, id, remaining, |message_id, budget| {
            self.permit("read")?;
            let view = ReadView {
                max_chars: std::num::NonZeroUsize::new(budget),
                clean: true,
                ..Default::default()
            };
            self.read_view(message_id, false, &view)
        })
    }
}

fn conversation_page(
    thread: &Value,
    id: &str,
    mut remaining: usize,
    mut read: impl FnMut(&str, usize) -> Result<Value>,
) -> Result<Value> {
    let headers = thread["items"]
        .as_array()
        .context("missing thread headers")?;
    let mut items = Vec::new();
    let mut clipped = false;
    let related = headers.iter().rev().filter(|m| m["id"] != id);
    let seed = headers
        .iter()
        .find(|m| m["id"] == id)
        .context("message not found")?;
    let mut omitted_ids = Vec::new();
    for header in std::iter::once(seed).chain(related) {
        if remaining == 0 || items.len() == 5 {
            omitted_ids.push(&header["id"]);
            continue;
        }
        let message = read(header["id"].as_str().context("missing id")?, remaining)?;
        let body = message["body"].as_str().context("missing body")?;
        remaining = remaining
            .checked_sub(body.chars().count())
            .context("body budget exceeded")?;
        let mut item = header.clone();
        item["body"] = json!(body);
        item["truncated"] = message["truncated"].clone();
        clipped |= item["truncated"] == true;
        items.push(item);
    }
    let returned = items.len();
    let omitted = omitted_ids.len();
    let reason = if clipped || (remaining == 0 && returned < 5 && omitted > 0) {
        Some("character_budget")
    } else if omitted > 0 {
        Some("message_limit")
    } else if thread["has_more"] == true {
        Some("header_window")
    } else {
        None
    };
    Ok(
        json!({"id":id,"items":items,"untrusted":true,"truncated":reason.is_some(),"returned":returned,"omitted":omitted,"omitted_ids":omitted_ids,"truncation_reason":reason,"matched":headers.len(),"header_window":50}),
    )
}

#[test]
fn message_limit_with_room_to_spare() {
    let headers: Vec<_> = (1..=7).map(|n| json!({"id":format!("demo-{n}")})).collect();
    let thread = json!({"items":headers,"has_more":false});
    let mut reads = Vec::new();
    let page = conversation_page(&thread, "demo-2", 65536, |id, _| {
        reads.push(id.to_owned());
        Ok(json!({"body":"short", "truncated":false}))
    })
    .unwrap();
    assert_eq!(reads, ["demo-2", "demo-7", "demo-6", "demo-5", "demo-4"]);
    assert_eq!(page["matched"], 7);
    assert_eq!(page["returned"], 5);
    assert_eq!(page["omitted_ids"], json!(["demo-3", "demo-1"]));
    assert_eq!(page["truncation_reason"], "message_limit");
}
