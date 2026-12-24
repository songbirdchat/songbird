use super::*;

use crate::rich::video::load_video;

pub(super) fn editable(p: &Picked, documents: bool) -> bool {
    !documents && p.refused.is_none() && matches!(p.mime, "video/mp4" | "video/quicktime")
}

// A completed edit is the only send source for this row. Do not reopen the
// user's original even if preparation fails or the path now points elsewhere.
pub(super) fn prepare(
    p: &Picked,
    edited: Option<Arc<Vec<u8>>>,
    hd: bool,
    documents: bool,
) -> Option<OutgoingFile> {
    let Some(edited) = edited else {
        return files::outgoing(p, hd, documents);
    };
    if !editable(p, documents) || edited.is_empty() || edited.len() > MAX_FILE {
        return None;
    }
    let (width, height, duration_ms) = files::video_facts(&edited)?;
    if width == 0 || height == 0 || duration_ms == 0 {
        return None;
    }
    Some(OutgoingFile {
        bytes: Arc::unwrap_or_clone(edited),
        mime: "video/mp4".into(),
        name: p.name.clone(),
        width,
        height,
        duration_ms,
        ..OutgoingFile::default()
    })
}

impl Stage {
    pub(super) fn edit_video(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending
            || self.opening
            || self.editor.is_some()
            || !editable(&self.picked[i], self.documents)
        {
            return;
        }
        self.opening = true;
        overlay::focus_sheet(window, cx);
        cx.notify();
        let path = self.picked[i].path.clone();
        let existing = self.edited.get(&i).cloned();
        cx.spawn_in(window, async move |this, cx| {
            let source = cx
                .background_executor()
                .spawn(async move { existing.or_else(|| load_video(&path)) })
                .await;
            let _gone = this.update_in(cx, |v, window, cx| {
                v.opening = false;
                if crate::lock::is_locked(cx) {
                    cx.notify();
                    return;
                }
                if let Some(source) = source {
                    let weak = cx.entity().downgrade();
                    let used: usize = v
                        .edited
                        .iter()
                        .filter(|(index, _)| **index != i)
                        .map(|(_, data)| data.len())
                        .sum();
                    v.editor = Some(video_editor::editor(
                        source,
                        false,
                        MAX_FILE - used,
                        window,
                        cx,
                        move |result, window, cx| {
                            let _gone = weak.update(cx, |stage, cx| {
                                stage.editor = None;
                                if let Some((bytes, poster)) = result {
                                    let p = &mut stage.picked[i];
                                    p.name = files::plain_name(
                                        &p.path
                                            .with_extension("mp4")
                                            .file_name()
                                            .unwrap_or_default()
                                            .to_string_lossy(),
                                        "video.mp4",
                                    );
                                    p.mime = "video/mp4";
                                    p.size = bytes.len() as u64;
                                    stage.edited.insert(i, Arc::new(bytes));
                                    if let Some(image) = small_preview(&poster) {
                                        stage.previews.insert(i, image);
                                    }
                                }
                                if stage.once {
                                    overlay::focus_sheet(window, cx);
                                } else {
                                    stage
                                        .caption
                                        .update(cx, |input, cx| input.focus(window, cx));
                                }
                                cx.notify();
                            });
                        },
                    ));
                } else {
                    toast::show("Couldn't open this video. Choose the file again.", cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_editor_to_supported_media_and_never_resend_original_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "clip.MOV",
            "clip.m4v",
            "clip.MP4",
            "clip.webm",
            "clip.gif",
            "clip.jpg",
        ] {
            let path = dir.path().join(name);
            assert!(load_video(&path).is_none());
            std::fs::write(&path, b"original").unwrap();
            let p = Picked::of(path);
            assert_eq!(
                editable(&p, false),
                matches!(name, "clip.MOV" | "clip.m4v" | "clip.MP4")
            );
            assert!(!editable(&p, true));
            assert_eq!(prepare(&p, None, false, true).unwrap().bytes, b"original");
            assert!(prepare(&p, Some(Arc::new(vec![1])), false, false).is_none());
            assert!(prepare(&p, Some(Arc::new(vec![1])), false, true).is_none());
        }
    }

    #[test]
    fn reread_checks_for_size_changes_after_picking() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mov");
        let file = std::fs::File::create(&path).unwrap();
        assert!(load_video(&path).is_none());
        file.set_len(3).unwrap();
        assert_eq!(load_video(&path).unwrap().len(), 3);
        file.set_len(MAX_FILE as u64 + 1).unwrap();
        assert!(load_video(&path).is_none());
    }

    /// The optional synthetic 480 × 270 H.264 + AAC fixture exercises the
    /// production helper pair without relying on lavfi in a release build.
    #[test]
    fn package_exports_and_prepares_only_the_selected_clip() {
        use crate::rich::video::{self, Crop, Edit, Filter};
        let Some(path) = std::env::var_os("SONGBIRD_VIDEO_SMOKE") else {
            assert!(std::env::var_os("SONGBIRD_REQUIRE_VIDEO_SMOKE").is_none());
            return;
        };
        let mut picked = Picked::of(path.into());
        let original = load_video(&picked.path).unwrap();
        let source = video::open(&original).unwrap();
        assert!(source.info.has_audio);
        let mut edit = Edit {
            start_ms: 1000,
            end_ms: 3000,
            turns: 1,
            crop: Crop::Square,
            filter: Filter::Cool,
            muted: true,
        };
        assert_eq!(video::filmstrip(&source, &edit).unwrap().len(), 6);
        assert_eq!(
            video::preview_strip(&source, &edit, 1000, 8, 8)
                .unwrap()
                .len(),
            8
        );
        let output = Arc::new(video::export(&source, &edit, false).unwrap());
        assert!(!video::open(&output).unwrap().info.has_audio);
        picked.path.set_extension("missing");
        let file = prepare(&picked, Some(output.clone()), false, false).unwrap();
        assert_eq!(file.bytes, *output);
        assert_ne!(file.bytes, *original);
        assert_eq!(file.mime, "video/mp4");
        assert_eq!((file.width, file.height), (270, 270));
        assert!(file.duration_ms.abs_diff(2000) < 50);
        edit.muted = false;
        let story = video::export(&source, &edit, true).unwrap();
        assert!(video::open(&story).unwrap().info.has_audio);
    }
}
