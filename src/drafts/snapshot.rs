use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::PathBuf};
const LIMIT: usize = 5 * 1024 * 1024;
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Snapshot {
    name: String,
    encoded: String,
    sha256: String,
    size: usize,
}
fn check(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 150
            && name.trim() == name
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" ._-()".contains(&b)),
        "unsafe attachment name"
    );
    Ok(())
}
pub(super) fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
impl Snapshot {
    pub(super) fn capture(paths: Vec<PathBuf>) -> Result<Vec<Self>> {
        ensure!(paths.len() <= 10, "too many attachments");
        let mut remaining = LIMIT;
        paths
            .into_iter()
            .map(|p| {
                let name = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .context("invalid filename")?
                    .to_owned();
                check(&name)?;
                ensure!(fs::symlink_metadata(&p)?.is_file(), "expected regular file");
                let file = fs::File::open(p)?;
                ensure!(file.metadata()?.is_file(), "expected regular file");
                let mut bytes = vec![];
                file.take(remaining as u64 + 1).read_to_end(&mut bytes)?;
                remaining = remaining
                    .checked_sub(bytes.len())
                    .context("attachments exceed 5 MiB")?;
                Ok(Self {
                    name,
                    encoded: STANDARD.encode(&bytes),
                    sha256: digest(&bytes),
                    size: bytes.len(),
                })
            })
            .collect()
    }
    pub(super) fn summary(&self) -> Value {
        json!({"filename":self.name,"sha256":self.sha256,"size":self.size})
    }
    pub(super) fn build(body: &str, files: &[Self]) -> Result<lettre::message::MultiPart> {
        use lettre::message::{Attachment, MultiPart, SinglePart};
        let mut parts = MultiPart::mixed().singlepart(SinglePart::plain(body.to_owned()));
        let mut remaining = LIMIT;
        ensure!(files.len() <= 10, "too many attachments");
        for f in files {
            check(&f.name)?;
            remaining = remaining
                .checked_sub(f.size)
                .context("attachments exceed 5 MiB")?;
            let bytes = STANDARD.decode(&f.encoded)?;
            ensure!(
                bytes.len() == f.size && digest(&bytes) == f.sha256,
                "attachment snapshot mismatch"
            );
            parts = parts.singlepart(
                Attachment::new(f.name.clone()).body(bytes, "application/octet-stream".parse()?),
            );
        }
        Ok(parts)
    }
}
