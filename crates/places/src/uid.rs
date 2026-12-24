//! UID formation, ported from Photon 1.3.0 PhotonDoc.makeUid under Apache-2.0.
#![forbid(unsafe_code)]
use std::fmt::Write;

pub fn make_uid(mut place_id: String, object_id: i64) -> Result<String, String> {
    if object_id > 0 {
        write!(place_id, ".{object_id}").map_err(|e| e.to_string())?;
    }
    Ok(place_id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_positive_object_ids_add_a_suffix() {
        for (n, want) in [
            (-1, "π"),
            (0, "π"),
            (1, "π.1"),
            (2147483647, "π.2147483647"),
        ] {
            assert_eq!(super::make_uid("π".to_owned(), n).as_deref(), Ok(want));
        }
    }
}
