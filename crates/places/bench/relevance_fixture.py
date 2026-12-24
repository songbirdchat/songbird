"""Generate the shared synthetic relevance corpus. No network or user inputs."""
import argparse
import json
from pathlib import Path

LANGUAGES = "en,de,fr,ro,cs,el,ja,it,es,pl"
# Hand-placed city centers for synthetic geography. IDs, street numbers, POIs,
# coordinates and weights are test data. These are not production OSM records.
CITIES = {
    101: ("ro", "Brașov", "Brasov", 25.59, 45.65, 0.79, {"name:de": "Kronstadt"}),
    102: ("ro", "București", "Bucharest", 26.10, 44.43, 0.90, {"name:fr": "Bucarest"}),
    103: ("ro", "Cluj-Napoca", "Cluj-Napoca", 23.59, 46.77, 0.81, {"alt_name": "Cluj"}),
    104: ("de", "München", "Munich", 11.58, 48.14, 0.93, {"name:it": "Monaco di Baviera"}),
    105: ("at", "Wien", "Vienna", 16.37, 48.21, 0.91, {"name:fr": "Vienne"}),
    106: ("fr", "Paris", "Paris", 2.35, 48.86, 0.98, {}),
    107: ("us", "Paris", "Paris", -95.55, 33.66, 0.43, {}),
    108: ("cz", "Praha", "Prague", 14.42, 50.08, 0.89, {"name:de": "Prag"}),
    109: ("gr", "Αθήνα", "Athens", 23.73, 37.98, 0.88, {}),
    110: ("jp", "東京", "Tokyo", 139.69, 35.68, 0.96, {"name:ja": "東京都"}),
    111: ("pl", "Łódź", "Lodz", 19.46, 51.76, 0.77, {}),
    112: ("gb", "London", "London", -0.13, 51.51, 0.97, {"name:fr": "Londres"}),
    113: ("ca", "London", "London", -81.25, 42.98, 0.56, {}),
    114: ("de", "Münster", "Münster", 7.63, 51.96, 0.72, {}),
    115: ("de", "Münchberg", "Münchberg", 11.79, 50.19, 0.45, {}),
    116: ("es", "Sevilla", "Seville", -5.99, 37.39, 0.79, {}),
    117: ("ro", "Brașova", "Brasova", 22.20, 45.39, 0.33, {}),
}

STREETS = {
    201: (101, "Strada Luminilor", "500111"),
    202: (101, "Strada Luminii", "500112"),
    203: (102, "Strada Luminilor", "010222"),
    204: (104, "Rosenstraße", "80331"),
    205: (105, "Rosenstraße", "1010"),
    206: (106, "Rue de la Comète", "75007"),
    207: (107, "Comet Street", "75460"),
    208: (108, "Nábřeží Modré", "11000"),
    209: (112, "Meadow Lane", "SW1A 1AA"),
    210: (113, "Meadow Lane", "N6A 1A1"),
    211: (103, "Calea Grădinilor", "400111"),
    212: (109, "Οδός Αστεριών", "10552"),
}

# A bare number, prefixes, and a letter suffix deliberately share a street.
HOUSES = {
    301: (201, "17"), 302: (201, "17A"), 303: (201, "170"),
    304: (202, "17"), 305: (203, "17"), 306: (204, "8"),
    307: (205, "8"), 308: (206, "12"), 309: (208, "100/9"),
    310: (209, "4"), 311: (210, "4"), 312: (211, "23"),
    313: (212, "45"),
}

POIS = {
    401: (101, "Café Solis", "amenity.cafe", 0.45),
    402: (102, "Café Solis", "amenity.cafe", 0.47),
    403: (101, "Cafe Solis Market", "shop.supermarket", 0.65),
    404: (101, "Café Solaris", "amenity.cafe", 0.48),
    405: (104, "Café Solis", "amenity.cafe", 0.49),
    406: (101, "Parcul Izvoarelor", "leisure.park", 0.36),
    407: (101, "Izvoarelor", "railway.station", 0.39),
    408: (106, "Musée de l’Étoile", "tourism.museum", 0.59),
    409: (108, "Modrá Knihovna", "amenity.library", 0.32),
    410: (110, "星空図書館", "amenity.library", 0.41),
    411: (111, "Biblioteka Księżycowa", "amenity.library", 0.31),
    412: (116, "Plaza del Sueño", "place.square", 0.38),
    413: (103, "Piața Veche", "place.square", 0.30),
    414: (103, "Piața Veche Nord", "place.square", 0.64),
    415: (112, "Green River Park", "leisure.park", 0.51),
    416: (113, "Green River Park", "leisure.park", 0.53),
    417: (101, "Atelier Meridian", "shop.art", 0.28),
    418: (101, "Atelier Meridien", "shop.art", 0.29),
}


def record(oid, city, label, category, rank, weight, *, refs=(), dx=0, dy=0,
           names=None, address=None, postcode=None):
    cc, _, _, x, y, _, _ = CITIES[city]
    point = [round(x + dx, 6), round(y + dy, 6)]
    data = dict(place_id=oid, object_type="W" if rank == 26 else "N", object_id=oid,
                categories=["osm." + category], rank_address=rank, rank_search=rank,
                importance=weight, centroid=point, country_code=cc,
                geometry=dict(type="Point", coordinates=point))
    if label:
        data["name"] = {"name": label, **(names or {})}
    if refs:
        data["addresslines"] = [dict(place_id=key, isaddress=True) for key in refs]
    if address:
        data["address"] = address
    if postcode:
        data["postcode"] = postcode
    return data


def rows():
    for key, (_, local, en, _, _, weight, aliases) in CITIES.items():
        yield record(key, key, local, "place.city", 16, weight, names={"name:en": en, **aliases})
    yield record(181, 101, "Cartierul Stelelor", "place.suburb", 20, 0.43, refs=[101], dx=0.005)
    for key, (city, name, postcode) in STREETS.items():
        refs = [181, city] if key == 201 else [city]
        yield record(key, city, name, "highway.residential", 26, 0.28, refs=refs,
                     dx=0.001 * (key - 200), dy=0.002, postcode=postcode)
    for key, (street, number) in HOUSES.items():
        city, name, postcode = STREETS[street]
        refs = [street, 181, city] if street == 201 else [street, city]
        yield record(key, city, None, "building.yes", 30, 0.07, refs=refs,
                     address={"street": name, "housenumber": number}, postcode=postcode,
                     dx=0.001 * (street - 200), dy=0.002 + 0.0002 * (key - 300))
    for key, (city, name, category, importance) in POIS.items():
        aliases = {"name:en": "Starlight Library"} if key == 410 else {}
        yield record(key, city, name, category, 30, importance, refs=[city], names=aliases,
                     dx=0.0004 * (key - 400), dy=-0.003)

    # Repeated high-frequency terms and near-duplicate branch names. Each
    # city has 640 distinct POIs. Coordinates and weights are deterministic.
    for block, city in enumerate((101, 102, 103, 104, 105, 106, 112, 113)):
        for branch in range(640):
            name = f"Central Garden Café {branch:03d}"
            yield record(10000 + block * 1000 + branch, city, name, "amenity.cafe", 30,
                         round(0.10 + (branch % 71) * 0.0007 + block * 0.00001, 5),
                         refs=[city], dx=0.025 + branch % 32 * 0.0005,
                         dy=0.025 + branch // 32 * 0.0005)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    header = dict(version="0.1.0", generator="songbird-relevance-v1", database_version="5.1.0-0",
                  features=dict(sorted_by_country=False, has_addresslines=True),
                  data_timestamp="2026-01-06T15:53:42+00:00")
    with args.output.open("x", encoding="utf-8") as file:
        def emit(kind, content):
            print(json.dumps(dict(type=kind, content=content), ensure_ascii=False, separators=(",", ":")), file=file)
        emit("NominatimDumpFile", header)
        seen = set()
        for row in rows():
            assert row["object_id"] not in seen
            seen.add(row["object_id"])
            emit("Place", row)
    print(f"{len(seen)} synthetic places, languages {LANGUAGES}")


if __name__ == "__main__":
    main()
