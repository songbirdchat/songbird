#[test]
fn java_document_ids() {
    let mut cases = 0;
    for row in include_str!("uid.jsonl").lines() {
        let v: serde_json::Value = serde_json::from_str(row).unwrap();
        let args = &v["args"];
        let id = songbird_places::uid::make_uid(
            args[0].as_str().unwrap().into(),
            args[1].as_i64().unwrap(),
        )
        .unwrap();
        assert_eq!(v["ok"], id);
        cases += 1;
    }
    assert_eq!(cases, 248);
}
