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
        let mut truncated = thread["has_more"] == true;
        let related = headers.iter().rev().filter(|m| m["id"] != id);
        let seed = headers
            .iter()
            .find(|m| m["id"] == id)
            .context("message not found")?;
        for header in std::iter::once(seed).chain(related).take(5) {
            if remaining == 0 {
                break;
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
            truncated |= item["truncated"] == true;
            items.push(item);
        }
        truncated |= items.len() < headers.len();
        Ok(
            json!({"id":id,"items":items,"untrusted":true,"truncated":truncated,"matched":headers.len(),"header_window":50}),
        )
    }
}
