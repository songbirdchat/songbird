//! Maps (D-0142, BE-23, GAP-19): OpenStreetMap vector tiles from Songbird's own server
//! (`GET /v1/maps/v1/<z>/<x>/<y>`, unsigned: no account is named), decoded and styled by
//! app-core (`songbird_app_core::maps`). The apps draw the shapes. No map company is asked
//! anything, as in the NSH app.

use songbird_app_core::maps;
pub use songbird_app_core::maps::{Class as MapClass, MAX_ZOOM as MAP_MAX_ZOOM, Shape as MapShape};

use crate::core::{Core, CoreError};

impl Core {
    /// The shapes of one map tile, in tile coordinates (0 to 1 across), fills and lines in
    /// drawing order, labels with their rank. `None` when the server has no such tile or sent
    /// one that doesn't parse; an empty list for an empty tile (open sea).
    ///
    /// # Errors
    /// A zoom past [`MAP_MAX_ZOOM`] or a tile outside the world; no session; the network's.
    pub async fn map_tile(
        &self,
        zoom: u8,
        column: u32,
        row: u32,
    ) -> Result<Option<Vec<MapShape>>, CoreError> {
        let across = 1u64 << u32::from(zoom.min(31));
        if zoom > maps::MAX_ZOOM || u64::from(column) >= across || u64::from(row) >= across {
            return Err(CoreError::Invalid("that map tile isn't on the map"));
        }
        let session = self.session()?;
        let answer = session
            .net
            .api()
            .unsigned(
                "GET",
                &format!("/v1/maps/v1/{zoom}/{column}/{row}"),
                None,
                crate::net::api_deadline(0),
            )
            .await
            .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))?;
        match answer.status {
            200 => tokio::task::spawn_blocking(move || maps::shapes(&answer.body, zoom))
                .await
                .map_err(|_| CoreError::Stopped(crate::actor::Stopped)),
            204 => Ok(Some(Vec::new())),
            404 => Ok(None),
            _ => Err(CoreError::Messenger(songbird_app_core::Error::Network)),
        }
    }
}
