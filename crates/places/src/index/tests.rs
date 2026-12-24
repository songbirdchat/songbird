use super::*;
use std::collections::BTreeMap;

fn place(uid: &str, name: &str, lon: f64) -> Document {
    Document {
        uid: uid.into(),
        osm_id: uid.parse().unwrap(),
        osm_type: "N".into(),
        names: BTreeMap::from([("name".into(), name.into())]),
        lat: 45.0,
        lon,
        country_code: "ro".into(),
        layer: "city".into(),
        ..Document::default()
    }
}

fn lookup(q: &str) -> Query {
    Query {
        q: q.into(),
        limit: 10,
        ..Query::default()
    }
}

#[test]
fn forward_reverse_update_and_snapshot() -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let mut builder = Builder::create(dir.path(), 30_000_000)?;
    let mut a = place("1", "Brașov", 25.6);
    a.names.insert("name:de".into(), "Kronstadt".into());
    a.categories.push("osm.place.city".into());
    builder.add(&a)?;
    let mut b = place("2", "Brașov", 3.0);
    b.country_code = "fr".into();
    b.importance = 0.2;
    builder.add(&b)?;
    let mut street = place("3", "Strada Lungă", 25.61);
    street.layer = "street".into();
    street.osm_key = "highway".into();
    street.osm_value = "residential".into();
    street.address.insert("city".into(), a.names.clone());
    builder.add(&street)?;
    street.uid = "4".into();
    builder.add(&street)?;
    builder.finish()?;
    let old = Index::open(dir.path())?;
    assert_eq!(old.len(), 4);
    assert_eq!(old.search(&lookup("kronst"))?, [a.clone()]);
    assert_eq!(old.search(&lookup("brasvo"))?.len(), 2);
    assert_eq!(old.search(&lookup("b"))?.first(), Some(&b));
    let biased = Query {
        lon: Some(25.6),
        lat: Some(45.),
        zoom: 12,
        location_bias_scale: 0.4,
        ..lookup("brasov")
    };
    assert_eq!(old.search(&biased)?.first(), Some(&a));
    let filtered = Query {
        countrycodes: vec!["RO".into()],
        include: vec!["osm.place.city".into()],
        ..lookup("")
    };
    assert_eq!(old.search(&filtered)?, [a.clone()]);
    let structured = Query {
        mode: Mode::Structured,
        street: "Lunga".into(),
        city: "brasov".into(),
        dedupe: true,
        ..lookup("")
    };
    assert_eq!(old.search(&structured)?.len(), 1);
    let nearby = Query {
        mode: Mode::Reverse,
        lon: Some(25.6),
        lat: Some(45.),
        radius: 0.1,
        distance_sort: true,
        ..lookup("")
    };
    assert_eq!(old.search(&nearby)?, [a.clone()]);
    let mut update = Builder::append(dir.path(), 30_000_000)?;
    update.remove("1")?;
    update.finish()?;
    assert_eq!(Index::open(dir.path())?.len(), 3);
    assert_eq!(old.search(&nearby)?, [a]);
    Ok(())
}

#[test]
fn dateline_boundaries_and_limits() -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let mut b = Builder::create(dir.path(), 30_000_000)?;
    assert!(b.add(&place("0", "Invalid", f64::NAN)).is_err());
    b.add(&place("1", "Far", 170.))?;
    b.add(&place("2", "Close", -179.999))?;
    b.finish()?;
    let index = Index::open(dir.path())?;
    let q = Query {
        mode: Mode::Reverse,
        lon: Some(179.999),
        lat: Some(45.),
        radius: 1.0,
        distance_sort: true,
        ..lookup("")
    };
    assert_eq!(index.search(&q)?.first().map(|d| d.uid.as_str()), Some("2"));
    assert!(
        index
            .search(&Query {
                limit: usize::MAX,
                ..lookup("close")
            })
            .is_err()
    );
    assert!(index.search(&lookup(&"x".repeat(8192))).is_err());
    Ok(())
}

#[test]
fn observed_photon_autocomplete_and_structured_fallback() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut b = Builder::create(dir.path(), 30_000_000)?;
    let mut city = place("1", "Cluj-Napoca", 23.59);
    city.osm_key = "place".into();
    city.osm_value = "city".into();
    b.add(&city)?;
    let mut road = place("2", "Bulevardul Eroilor", 23.6);
    road.layer = "street".into();
    road.address.insert("city".into(), city.names.clone());
    b.add(&road)?;
    b.finish()?;
    let index = Index::open(dir.path())?;
    for q in ["cl", "clujnap", "napoc", "cluj na", "cluj ro"] {
        assert_eq!(index.search(&lookup(q))?.first(), Some(&city), "{q}");
    }
    assert!(index.search(&lookup("nap"))?.is_empty());
    let structured = Query {
        mode: Mode::Structured,
        city: "Cluj-Napoca".into(),
        street: "missing".into(),
        ..lookup("")
    };
    assert_eq!(index.search(&structured)?, [city.clone()]);
    assert!(
        index
            .search(&Query {
                mode: Mode::Structured,
                countrycodes: vec!["ro".into()],
                ..lookup("")
            })?
            .is_empty()
    );
    let filter = Query {
        osm_tags: vec!["place:!city".into(), ":city".into()],
        ..lookup("cluj")
    };
    assert_eq!(index.search(&filter)?, [city]);
    Ok(())
}

#[test]
fn reverse_grid_contains_boundary_points() -> Result<()> {
    for center in [
        (0., 0.),
        (180., 0.),
        (-180., -75.),
        (45., 89.9999),
        (0., -90.),
        (-30., -30.),
    ] {
        for radius in [0.01, 1., 10., 55., 100.] {
            let cells: Vec<_> = geo::around(center.0, center.1, radius)?.cells().collect();
            assert!((1..=256).contains(&cells.len()));
            for x in [-180., -179.99999, -30., 0., 0.00001, 45., 179.99999, 180.] {
                for y in [-90., -89.99999, -75., -30., 0., 0.00001, 89.99999, 90.] {
                    if geo::distance(center, x, y) <= radius {
                        assert!(GRID.iter().any(|&g| cells.contains(&geo::cell(g, x, y))));
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn exact_filters_debug_scores_and_street_deduplication() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut b = Builder::create(dir.path(), 30_000_000)?;
    let mut a = place("1", "High Street", 0.);
    a.layer = "street".into();
    a.osm_key = "highway".into();
    a.osm_value = "residential".into();
    a.country_code = "gb".into();
    a.postcode = "SW1A 1AA".into();
    a.categories = vec!["osm.highway.residential".into(), "a.b".into()];
    b.add(&a)?;
    a.uid = "2".into();
    a.lon = 1.;
    a.postcode = "SW1A 1ZZ".into();
    b.add(&a)?;
    a.uid = "3".into();
    a.lon = 2.;
    a.postcode = "SW1A 2ZZ".into();
    b.add(&a)?;
    a.uid = "4".into();
    a.lon = 3.;
    a.country_code = "nl".into();
    a.postcode = "1012 AB".into();
    b.add(&a)?;
    a.uid = "5".into();
    a.lon = 4.;
    a.postcode = "1012 DZ".into();
    b.add(&a)?;
    b.finish()?;
    let idx = Index::open(dir.path())?;
    let mut q = Query {
        dedupe: true,
        debug: true,
        exclude: vec!["a.b,a.c".into()],
        ..lookup("high")
    };
    let results = idx.search(&q)?;
    assert_eq!(results.len(), 3);
    assert!(results.iter().all(|d| d.score > 0.));
    q.bbox = Some([0.75, 44., 1.5, 46.]);
    let results = idx.search(&q)?;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].uid, "2");
    q.exclude = vec!["a.b,osm.highway.residential".into()];
    assert!(idx.search(&q)?.is_empty());
    Ok(())
}

// Reproducible, synthetic local measurement. Excludes import and file-open time.
#[test]
#[ignore = "run on demand with cargo test --release --lib index::tests::profile -- --ignored --nocapture"]
fn profile() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut builder = Builder::create(dir.path(), 50_000_000)?;
    for i in 0..5000 {
        let mut d = place(
            &i.to_string(),
            &format!("Cafe Test {i}"),
            24. + (i % 100) as f64 / 100.,
        );
        d.lat = 46. + (i / 100) as f64 / 100.;
        d.importance = 0.01 + (i % 73) as f64 * 0.001;
        builder.add(&d)?;
    }
    builder.finish()?;
    let idx = Index::open(dir.path())?;
    let cases = [
        ("autocomplete", lookup("ca")),
        ("exact", lookup("Cafe Test 1983")),
        ("typo", lookup("cfae")),
        (
            "reverse",
            Query {
                mode: Mode::Reverse,
                lon: Some(24.2),
                lat: Some(46.1),
                radius: 3.,
                distance_sort: true,
                ..lookup("")
            },
        ),
    ];
    for (label, q) in cases {
        let mut elapsed = Vec::with_capacity(500);
        for i in 0..550 {
            let start = std::time::Instant::now();
            let results = std::hint::black_box(idx.search(&q)?);
            let time = start.elapsed();
            assert!(!results.is_empty());
            if i >= 50 {
                elapsed.push(time);
            }
        }
        elapsed.sort_unstable();
        eprintln!(
            "{label} warm p50 {:?} p95 {:?} p99 {:?}",
            elapsed[249], elapsed[474], elapsed[494]
        );
    }
    Ok(())
}

#[test]
fn shared_snapshot_and_parallel_import() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    assert!(Builder::create_with_threads(dir.path(), 50_000_000, 0).is_err());
    let mut builder = Builder::create_with_threads(dir.path(), 50_000_000, 2)?;
    for i in 0..512 {
        let mut d = place(&i.to_string(), &format!("Alpha {i}"), i as f64 / 100.);
        d.importance = i as f64 / 500.;
        builder.add(&d)?;
    }
    builder.finish()?;
    let index = Index::open(dir.path())?;
    assert_eq!(index.len(), 512);
    std::thread::scope(|scope| {
        for i in 0..8 {
            let idx = &index;
            scope.spawn(move || {
                for j in 0..8 {
                    let id = 100 + 8 * i + j;
                    let result = idx.search(&lookup(&format!("alpha {id}"))).unwrap();
                    assert_eq!(result[0].osm_id, id);
                    assert_eq!(idx.search(&lookup("Alpha")).unwrap()[0].osm_id, 511);
                }
            });
        }
    });
    Ok(())
}

#[test]
fn replace_group_removes_old_suffixes_only_after_commit() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut builder = Builder::create(dir.path(), 30_000_000)?;
    let address = |uid: &str, name: &str| {
        let mut d = place("1", name, 0.);
        d.uid = uid.to_owned();
        d
    };
    for uid in ["42", "42.1", "42.12", "420.1"] {
        builder.add(&address(uid, "Original"))?;
    }
    builder.finish()?;
    let pinned = Index::open(dir.path())?;
    let mut replacement = Builder::append(dir.path(), 30_000_000)?;
    assert!(replacement.remove_group("").is_err());
    assert!(replacement.remove_group("42.1").is_err());
    replacement.remove_group("42")?;
    replacement.add(&address("42.1", "Updated"))?;
    assert_eq!(
        Index::open(dir.path())?.search(&lookup("original"))?.len(),
        4
    );
    replacement.finish()?;
    let current = Index::open(dir.path())?;
    assert_eq!(current.len(), 2);
    assert_eq!(
        current.search(&lookup("original"))?,
        [address("420.1", "Original")]
    );
    assert_eq!(
        current.search(&lookup("updated"))?,
        [address("42.1", "Updated")]
    );
    assert_eq!(pinned.search(&lookup("original"))?.len(), 4);
    assert!(pinned.search(&lookup("updated"))?.is_empty());
    let mut delete = Builder::append(dir.path(), 30_000_000)?;
    delete.remove_group("42")?;
    delete.finish()?;
    assert_eq!(Index::open(dir.path())?.len(), 1);
    assert_eq!(current.len(), 2);
    Ok(())
}

#[test]
fn incomplete_tokens_in_any_position() -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Builder::create(dir.path(), 32_000_000)?;
    for (uid, name) in [
        ("1", "Cluj-Napoca"),
        ("2", "Cafe Test 123"),
        ("3", "Cafe Test 1234"),
    ] {
        writer.add(&place(uid, name, 23.5))?;
    }
    writer.finish()?;
    let index = Index::open(dir.path())?;
    assert_eq!(index.search(&lookup("Clu Napoca"))?[0].uid, "1");
    for q in ["123 Cafe Test", "Caf Test", "Tes Cafe", "Cafe Tes 123"] {
        let hits = index.search(&lookup(q))?;
        assert_eq!(hits.len(), 2, "{q}");
        assert_eq!(hits[0].uid, "2", "{q}");
    }
    Ok(())
}

#[test]
fn recover_address_boundaries_without_fuzzing_house_numbers() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Builder::create(dir.path(), 30_000_000)?;
    let mut house = place("10", "Orchard Lane", 0.);
    house.layer = "house".into();
    house
        .address
        .insert("city".into(), place("20", "New Town", 0.).names);
    house.postcode = "AA1 2BC".into();
    house.housenumber = "35b".into();
    house.address.insert("street".into(), house.names.clone());
    writer.add(&house)?;
    let mut other = house.clone();
    other.uid = "11".into();
    other.housenumber = "35".into();
    writer.add(&other)?;
    writer.add(&place("30", "Blue Garden Café", 0.))?;
    writer.add(&place("31", "Wasserstraße", 0.))?;
    writer.add(&place("32", "Place de l’Église", 0.))?;
    writer.finish()?;
    let idx = Index::open(dir.path())?;
    for (query, expected) in [
        ("orchard lane 35 b new town", "10"),
        ("orchard ln 35b new town", "10"),
        ("orchard lane 35b tow", "10"),
        ("orchard lane nr. 35b", "10"),
        ("orchard lane35 new town", "11"),
        ("orchard lane 35 AA12BC", "11"),
        ("orchard lane 35 newtown", "11"),
        ("bluegarden cafe", "30"),
        ("wasser strasse", "31"),
        ("place eglise", "32"),
    ] {
        let docs = idx.search(&lookup(query))?;
        assert_eq!(
            docs.first().map(|d| d.uid.as_str()),
            Some(expected),
            "{query}"
        );
    }
    assert!(idx.search(&lookup("orchard lane 35c"))?.is_empty());
    assert!(
        idx.search(&Query {
            countrycodes: vec!["gb".into()],
            ..lookup("bluegarden cafe")
        })?
        .is_empty()
    );
    let structured = Query {
        mode: Mode::Structured,
        street: "Orchard Lane".into(),
        housenumber: "35b".into(),
        postcode: "aa12bc".into(),
        ..lookup("")
    };
    assert_eq!(idx.search(&structured)?, [house]);
    Ok(())
}

#[test]
fn exact_name_and_ranged_proximity_win_over_minor_popularity_differences() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Builder::create(dir.path(), 30_000_000)?;
    let mut station = place("1", "River Station", 2.);
    station.importance = 0.25;
    writer.add(&station)?;
    let mut suffix = place("2", "River Station Plaza", 2.);
    suffix.importance = 0.57;
    writer.add(&suffix)?;
    for i in 3..=40 {
        let mut branch = place(&i.to_string(), "Park Cafe", 2. + (40 - i) as f64 * 0.00002);
        branch.importance = if i == 40 { 0.1 } else { 0.14 };
        writer.add(&branch)?;
    }
    writer.finish()?;
    let idx = Index::open(dir.path())?;
    assert_eq!(
        idx.search(&lookup("river station"))?.first(),
        Some(&station)
    );
    // The entire set falls inside the bias radius and exceeds the shortlist.
    let near = Query {
        lon: Some(2.),
        lat: Some(45.),
        zoom: 18,
        location_bias_scale: 0.,
        limit: 1,
        ..lookup("park cafe")
    };
    assert_eq!(idx.search(&near)?[0].uid, "40");
    let unbiased = Query {
        location_bias_scale: 1.,
        ..near
    };
    assert_ne!(idx.search(&unbiased)?[0].uid, "40");
    Ok(())
}

#[test]
fn abandoned_scan_stops_between_blocks_without_returning_partial_hits() -> Result<()> {
    use std::cell::Cell;
    let dir = tempfile::tempdir().unwrap();
    let mut builder = Builder::create_with_threads(dir.path(), 30_000_000, 1)?;
    for i in 1..=1024 {
        builder.add(&place(&i.to_string(), "River", 20.))?;
    }
    builder.finish()?;
    let index = Index::open(dir.path())?;
    let q = lookup("river");
    let visited = Cell::new(0);
    let active = || visited.get() == 0;
    let plan = plan::Plan::new(&index.segments[0], &q, false, &active)?;
    let mut budget = 2048;
    let error = plan
        .visit(&mut budget, |_, _| visited.set(visited.get() + 1))
        .unwrap_err();
    assert_eq!(error, "search cancelled");
    assert_eq!(visited.get(), 256);
    assert_eq!(
        index.search_while(&q, &active).unwrap_err(),
        "search cancelled"
    );
    assert!(!index.search(&q)?.is_empty());
    Ok(())
}
