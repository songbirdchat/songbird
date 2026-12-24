//! Synthetic requests replayed against the pinned Photon 1.3.0 jar with OpenJDK 21.
//! Deliberately keep client-facing validation failures free of engine internals.
use serde_json::json;
use songbird_places::query::{Config, Mode, parse_http};

#[test]
fn empty_parameters_and_unicode_whitespace() {
    let conf = Config::default();
    for raw in ["&q=London", "q=London&", "q=London&&limit=2"] {
        let err = parse_http(Mode::Forward, raw, None, &conf).unwrap_err();
        assert!(
            err["message"]
                .as_str()
                .unwrap()
                .starts_with("Unknown query parameter ''.")
        );
    }
    for raw in ["q=%1C", "q=%20", "q=%E3%80%80"] {
        assert!(parse_http(Mode::Forward, raw, None, &conf).is_err());
    }
    for raw in ["q=%C2%A0", "q=%E2%80%87", "q=%E2%80%AF"] {
        assert!(
            !parse_http(Mode::Forward, raw, None, &conf)
                .unwrap()
                .q
                .is_empty()
        );
    }
}

#[test]
fn reverse_coordinates_are_required_without_echoing_internal_failures() {
    for (raw, field) in [("", "lat"), ("lon=26.1025", "lat"), ("lat=44", "lon")] {
        assert_eq!(
            parse_http(Mode::Reverse, raw, None, &Config::default()).unwrap_err(),
            json!({"message": format!("Missing parameter '{field}'.")})
        );
    }
    for value in [
        "inf",
        "-INF",
        "infinity",
        "nan",
        "NaN",
        "-NaN",
        "1ff",
        "Infinityf",
        "%C2%A01",
    ] {
        let err = parse_http(
            Mode::Reverse,
            &format!("lat={value}&lon=1"),
            None,
            &Config::default(),
        )
        .unwrap_err();
        assert_eq!(
            err["lat"][0]["message"], "TYPE_CONVERSION_FAILED",
            "{value}"
        );
    }
}

#[test]
fn parse_java_numeric_fields() {
    let conf = Config::default();
    let raw = "q=London&lat=51.5D&lon=-1.5e-1f&bbox=-1d,40,1.0F,52&limit=%D9%A1&zoom=%EF%BC%99&location_bias_scale=0.25f";
    let query = parse_http(Mode::Forward, raw, None, &conf).unwrap();
    assert_eq!((query.lat, query.lon), (Some(51.5), Some(-0.15)));
    assert_eq!(query.bbox, Some([-1., 40., 1., 52.]));
    assert_eq!(query.location_bias_scale, 0.25);
    assert_eq!((query.limit, query.zoom), (1, 9));
    for raw in ["lat=+0+&lon=-0.00&radius=1.5f", "lat=+0&lon=2&radius=1.5D"] {
        assert_eq!(
            parse_http(Mode::Reverse, raw, None, &conf).unwrap().radius,
            1.5
        );
    }
    for invalid in [
        "+1",
        "++1",
        "-",
        "2147483648",
        "%D9%A1%20",
        "%F0%9D%9F%99",
        "%C2%B2",
    ] {
        assert!(
            parse_http(
                Mode::Forward,
                &format!("q=London&limit={invalid}"),
                None,
                &conf
            )
            .is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn negotiate_regions_exclusions_and_repeated_languages() {
    let conf = Config {
        languages: vec!["en".into(), "de".into(), "fr".into()],
        ..Config::default()
    };
    for (header, want) in [
        ("en;q=0,en;q=1", "default"),
        ("en;q=0.1,fr;q=0.2,en;q=0.9", "fr"),
        ("en,", "en"),
        ("en,,de", "default"),
        ("en;q=0,en-US", "default"),
        ("en-GB;q=0,en,fr;q=0.1", "fr"),
        ("accept-language: en", "en"),
        ("en;q=0.8, de;q=0.8", "en"),
        ("en;Q=0.2,de;q=0.8", "de"),
        ("en-x-uk,fr", "en"),
        ("*-US,en", "de"),
        ("fr, *;q=0", "fr"),
        ("*,de;q=0.4", "de"),
        ("en;q=1.5,de", "default"),
    ] {
        let q = parse_http(Mode::Forward, "q=London", Some(header), &conf).unwrap();
        assert_eq!(q.lang, want, "{header}");
    }
    let err = parse_http(Mode::Forward, "q=London&lang=bad", None, &conf).unwrap_err();
    assert_eq!(
        err["lang"][0]["message"],
        "Language is not supported. Supported are: default, de, en, fr"
    );
}

#[test]
fn broken_percent_encoding_is_not_a_literal_search_token() {
    let conf = Config::default();
    let parse = |raw| parse_http(Mode::Forward, raw, None, &conf);
    for raw in ["q=%", "q=%2", "q=%XY", "q=Bucur%"] {
        assert_eq!(
            parse(raw).unwrap_err(),
            json!({"message":"q parameter is required when no include categories are specified"})
        );
    }
    assert_eq!(parse("q=Bucur%25").unwrap().q, "Bucur%");
    assert_eq!(parse("q=%&q=Bucur").unwrap().q, "Bucur");
    assert_eq!(parse("%ZZ=1&q=Bucur").unwrap().q, "Bucur");
    assert_eq!(parse("q=Bucur&limit=%").unwrap().limit, 15);
    assert_eq!(
        parse("q=Bucur&lat=33&lon=%").unwrap_err()["lat"][0]["message"],
        "Missing parameter 'lon'."
    );
    assert!(parse("q=Bucur&unknown=%").is_err());
}
