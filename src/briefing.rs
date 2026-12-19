use crate::{Account, inbox::ReadView};
use anyhow::{Context, Result};
use serde_json::{Value, json};

impl Account {
    pub fn conversation(&self, id: &str, mut remaining: usize) -> Result<Value> {
        let thread = self.thread(id, true)?;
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
            self.permit("read")?;
            let view = ReadView {
                max_chars: std::num::NonZeroUsize::new(remaining),
                clean: true,
                ..Default::default()
            };
            let message =
                self.read_view(header["id"].as_str().context("missing id")?, false, &view)?;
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
}
