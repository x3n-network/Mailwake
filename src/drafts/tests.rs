use super::*;
#[test]
fn envelope_and_mime_match_review() -> Result<()> {
    let a = Account::load("demo".into())?;
    let dir = tempfile::tempdir()?;
    let p = dir.path().join("blob.bin");
    let bytes = [0, 255, 1, 10, 13];
    std::fs::write(&p, bytes)?;
    let d = Draft {
        to: "one@example.org".into(),
        cc: vec!["two@example.org".into()],
        subject: "s".into(),
        body: "ok".into(),
        parent: None,
        attachments: Snapshot::capture(vec![p.clone()])?,
    };
    std::fs::write(p, "changed")?;
    let msg = d.message(&a)?;
    assert_eq!(
        msg.envelope()
            .to()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        [d.to, d.cc[0].clone()]
    );
    let wire = msg.formatted();
    let parsed = mail_parser::MessageParser::default().parse(&wire).unwrap();
    assert_eq!(
        parsed
            .attachments()
            .next()
            .unwrap()
            .decoded_checked()
            .0
            .as_ref(),
        bytes
    );
    Ok(())
}
