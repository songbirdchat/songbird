use songbird_places::{
    Builder, Index,
    import::{Settings, load},
};
const HEADER: &str = r#"{"type":"NominatimDumpFile","content":{"version":"0.1.0","data_timestamp":"2026-01-06T15:53:42+00:00","features":{"has_addresslines":true}}}"#;
const CITY: &str = r#"{"type":"Place","content":{"place_id":1,"rank_address":16,"name":{"name":"Köln","name:en":"Cologne"},"centroid":[6.96,50.94],"categories":["osm.place.city"],"object_type":"N","object_id":41,"country_code":"de"}}"#;
#[test]
fn dump_to_disk_and_lookup() {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Builder::create(dir.path(), 32_000_000).unwrap();
    let body = format!(
        "{HEADER}\n{CITY}\n{}\n{}",
        r#"{"type":"sample:skip","content":null}"#,
        r#"{"type":"Place","content":[{"place_id":"a","name":{"name":"Neumarkt"},"addresslines":[{"place_id":"1","isaddress":true}],"address":{"city:en":"Override"},"centroid":[6.95,50.93],"rank_address":26}]}"#
    );
    let report = load(body.as_bytes(), &mut writer, &Settings::default(), false).unwrap();
    assert_eq!(report.indexed, 2);
    writer.finish().unwrap();
    let idx = Index::open(dir.path()).unwrap();
    let search = |s: &str| {
        idx.search(&songbird_places::Query {
            q: s.to_owned(),
            ..Default::default()
        })
        .unwrap()
        .remove(0)
    };
    let city = search("Cologne");
    assert_eq!(city.osm_value, "city");
    assert_eq!(city.uid, "1");
    let street = search("Neumarkt");
    assert_eq!(street.address["city"]["name"], "Köln");
    assert_eq!(street.address["city"]["en"], "Override");
}
#[test]
fn invalid_or_incomplete_imports_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Builder::create(dir.path(), 32_000_000).unwrap();
    for body in [
        "".into(),
        CITY.into(),
        format!("{HEADER}\n{HEADER}"),
        format!("{HEADER}\n{CITY}\n{{"),
        format!("{HEADER}\n{}", CITY.replace("6.96", "190.1")),
        format!("{HEADER}\n{}", CITY.replace("1,", r#""a.b","#)),
    ] {
        assert!(load(body.as_bytes(), &mut w, &Settings::default(), false).is_err());
    }
}
