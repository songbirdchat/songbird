//! PhotonDocAddressSet and JsonReader semantics through the real disk index.
use serde_json::{Value, json};
use songbird_places::{
    Builder, Document, Index, Query,
    import::{Settings, load},
    query::Mode,
};

fn place(id: u32, address: Value) -> Value {
    json!({"place_id":id, "object_type":"N", "object_id": id, "rank_address":30,
           "address":address, "country_code":"cz", "centroid":[14.42,50.08]})
}

fn write(path: &std::path::Path, records: Vec<Value>, update: bool) -> u64 {
    let mut writer = if update {
        Builder::append(path, 32_000_000)
    } else {
        Builder::create(path, 32_000_000)
    }
    .unwrap();
    let mut data = String::from(r#"{"type":"NominatimDumpFile","content":{"version":"0.1.0"}}"#);
    for content in records {
        data.push('\n');
        data.push_str(&json!({"type":"Place","content":content}).to_string());
    }
    let report = load(data.as_bytes(), &mut writer, &Settings::default(), update).unwrap();
    writer.finish().unwrap();
    report.indexed
}

fn read(path: &std::path::Path) -> Vec<Document> {
    let idx = Index::open(path).unwrap();
    let mut docs = idx
        .search(&Query {
            mode: Mode::Reverse,
            lat: Some(50.08),
            lon: Some(14.42),
            radius: 1.,
            dedupe: false,
            limit: 50,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(docs.len() as u64, idx.len());
    docs.sort_by(|a, b| a.uid.cmp(&b.uid));
    docs
}

#[test]
fn conscription_precedes_combined_number_without_losing_street_translation() {
    let dir = tempfile::tempdir().unwrap();
    let record = place(
        72,
        json!({
            "city":"Praha", "place":"Old Town", "street":"Malá", "street:en":"Small",
            "conscriptionnumber":"100", "streetnumber":"9", "housenumber":"100/9; 101/10"
        }),
    );
    assert_eq!(write(dir.path(), vec![record], false), 3);
    let docs = read(dir.path());
    for (doc, (id, number, street)) in docs.iter().zip([
        ("72", "100", "Old Town"),
        ("72.1", "100/9", "Malá"),
        ("72.2", "101/10", "Malá"),
    ]) {
        assert_eq!(doc.uid, id);
        assert_eq!(doc.osm_id, 72);
        assert_eq!(doc.housenumber, number);
        assert_eq!(doc.address["street"]["name"], street);
        assert_eq!(doc.address["city"]["name"], "Praha");
        assert!(!doc.address.contains_key("housenumber"));
    }
    assert_eq!(docs[0].address["street"].len(), 1);
    assert_eq!(docs[1].address["street"]["en"], "Small");
    let changed = place(72, json!({"street":"Replacement","streetnumber":"11"}));
    assert_eq!(write(dir.path(), vec![changed], true), 1);
    let remaining = read(dir.path());
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].uid, "72");
    assert_eq!(remaining[0].housenumber, "11");
}

#[test]
fn first_address_value_splits_and_place_block_and_street_resolve_in_java_order() {
    let dir = tempfile::tempdir().unwrap();
    let records = vec![
        place(
            1,
            json!({"place":"Village","street":[null, 8],"housenumber":[false,"34;; 50 b; , 6","88"]}),
        ),
        place(
            2,
            json!({"place":"Village","block_number":"12","housenumber":"4"}),
        ),
        place(
            3,
            json!({"place":"Village","street":"Road","housenumber":"7"}),
        ),
        place(
            4,
            json!({"place":"Village","conscriptionnumber":"8","housenumber":"8/9"}),
        ),
        place(
            5,
            json!({"street":"Hill","streetnumber":"10","housenumber":"bad"}),
        ),
    ];
    assert_eq!(write(dir.path(), records, false), 7);
    let docs = read(dir.path());
    let pairs: Vec<_> = docs
        .iter()
        .map(|d| (d.housenumber.as_str(), d.address["street"]["name"].as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("34", "Village"),
            ("50 b", "Village"),
            ("6", "Village"),
            ("4", "12"),
            ("7", "Road"),
            ("8", "Village"),
            ("10", "Hill")
        ]
    );
}

#[test]
fn invalid_nested_numbers_use_only_an_independently_useful_base() {
    let dir = tempfile::tempdir().unwrap();
    let mut named = place(6, json!({"street":"Road","housenumber":"14, portsmith"}));
    named["name"] = json!({"name":"The Inn"});
    let records = vec![
        place(1, json!({"street":"Road","housenumber":"14, portsmith"})),
        place(2, json!({"housenumber":"something bad"})),
        place(3, json!({"housenumber":"12345678901234567890"})),
        place(4, json!({"housenumber":"123456789012345678🌍"})),
        place(5, json!({"streetnumber":"8"})),
        named,
        place(7, json!({"housenumber":"1234567890123456789"})),
    ];
    assert_eq!(write(dir.path(), records, false), 2);
    let docs = read(dir.path());
    assert_eq!(docs[0].names["name"], "The Inn");
    assert!(docs[0].housenumber.is_empty());
    assert_eq!(docs[1].housenumber, "1234567890123456789");
}

#[test]
fn arrays_are_already_expanded_and_top_level_numbers_are_literal() {
    let dir = tempfile::tempdir().unwrap();
    let mut simple = place(8, json!({"street":"Road","housenumber":"3;4"}));
    simple["housenumber"] = json!("1;2");
    let mut standalone = place(9, json!({"street":"Road"}));
    standalone["housenumber"] = json!("5;6");
    let records = vec![
        json!([simple, place(8, json!({"housenumber":"unused 7"}))]),
        standalone,
    ];
    assert_eq!(write(dir.path(), records, false), 2);
    let docs = read(dir.path());
    assert_eq!(docs[0].housenumber, "1;2");
    assert_eq!(docs[1].housenumber, "5;6");
}

#[test]
fn excessive_expansion_fails_before_emitting_the_first_variant() {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Builder::create(dir.path(), 32_000_000).unwrap();
    let record = place(
        11,
        json!({"place":"Village","conscriptionnumber":"1", "street":"Road", "housenumber":"2;".repeat(4096)}),
    );
    let data = format!(
        "{}\n{}",
        json!({"type":"NominatimDumpFile","content":{"version":"0.1.0"}}),
        json!({"type":"Place", "content":record})
    );
    let error = load(data.as_bytes(), &mut writer, &Settings::default(), false).unwrap_err();
    assert!(error.contains("too many house numbers"));
    writer.finish().unwrap();
    assert!(Index::open(dir.path()).unwrap().is_empty());
}
