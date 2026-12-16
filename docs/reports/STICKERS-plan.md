# Stickers as easy as WhatsApp's (D-0333)

The owner asked (2026-12-14) for stickers that are as easy to keep, find, make and share as
WhatsApp's, on iOS, Android and the desktop, with the best design across all of them.

## What exists (main at D-0327)

- Packs install from a link pasted in **Settings → Chats → Stickers and packs** (D-0159).
- The sticker sheet has the built-in pack, installed packs, sound packs and GIFs (MSG-57).
- A pack sticker carries its pack ID, key and artwork, so the receiver needs nothing installed.
- Keyboard stickers and Genmoji go as stickers of no pack (D-0323).
- Missing: saving a received sticker, favorites, recents, opening a pack from a sticker, pack
  links that open the app, a pack card in chats, making a pack, packs on the other devices.

## What WhatsApp does (researched 2026-12-14)

- Tray: recents, ★ favorites, one icon per pack, **+** for the catalog and **My stickers**
  (reorder by dragging, remove).
- A received sticker: **View sticker pack** (who made it, the stickers, Add) and **Add to
  Favorites**. Favorites are removed by holding them in the tray.
- Create sticker: a photo, whole or as an automatic cut-out of its subject.
- Own packs (2025): add a sticker to a new or existing pack, name it, share the whole pack as a
  message or a link; no personal information is attached.
- Pack rules: 3–30 stickers, 512 × 512 WebP, 100 KB static, 500 KB animated, a 96 × 96 tray icon,
  up to 3 emoji and accessibility text each.

## The design

### 1. The tray

One sheet on every platform: **Stickers | GIFs**, as WhatsApp's, and **no emoji menu** (owner,
2026-12-15): emoji come from the system (the phone's emoji keyboard; the desktop's emoji button
opens the system's emoji panel, with a small in-app fallback only where the system has none).
Under Stickers:

- a **search field**: by emoji and by words (pack titles, sticker descriptions), over favorites,
  recents and installed packs; all on the device;
- a **row of tabs**: 🕘 Recent, ★ Favorites, each installed sticker or sound pack (its cover),
  then **+** (make a sticker) and **My stickers**. The built-in "Songbird friends" pack is no
  longer a tab: it is emoji drawn large, which the emoji keyboard already gives. Built-in
  stickers that arrive still show, and can be favorited from the message;
- **holding a sticker** (right-click on the desktop): Add to Favorites / Remove from Favorites,
  Remove from Recent (in Recent), View pack;
- **+** opens **My stickers**: Create a pack, Add a pack link, your packs (made and added), with
  reorder by dragging and Remove; GIF privacy note as today.

Recent and Favorites show only when they have something. An empty tray says how to add packs.

### 2. A sticker in a chat

- **A sticker travels alone** (owner, 2026-12-15, as WhatsApp): a pack sticker is sent with its
  picture, emoji and description, and **no pack id or key**. Whoever gets it can keep it in
  favorites or add it to a pack of their own, but can't open the pack it came from: one sticker
  never hands over the rest of a pack, some of which its owner may never send that person. A
  pack reaches people only through its **link**, which its owner chooses to share. (Signal does
  the opposite: every sticker opens its pack.) Messages from older versions that still carry a
  key can open their pack.
- **Tap** a sticker: it shows large, with Add to Favorites and Add to my pack. A built-in sticker
  is its emoji.
- **Hold** (right-click): the message menu as today, plus **Add to Favorites** (or Remove) and
  **Add to my pack**.
- A sender's own recents and favorites still know a sticker by its pack, so the tray can offer
  View pack for packs they added.

### 3. The pack sheet

Opened from a sticker, a pack link or a pack card. It fetches the pack without an account (as
installing does), keeps nothing until **Add**, and shows: cover, title, author, the stickers in a
grid (tap one to see it large), and one primary button: **Add N stickers** / **Remove** (for an
added pack) / **Share** (for your own). A pack that's gone says so.

### 4. Links and cards

- `https://songbird.chat/pack#…` and `songbird://pack#…` open the pack sheet when tapped anywhere:
  in a chat, in another app (Android's link filter exists; iOS universal links need the owner's
  `apple-app-site-association`, recorded as an owner step), pasted in My stickers.
- A message whose text is only a pack link draws as a **pack card** (cover, title, count, View).
  The card fetches two objects at most (the manifest and the cover): a link someone sends
  never makes a phone download a whole pack (up to 300 MiB) before the person opens it.
  Old apps show the link. Nothing new in the protocol: the card is built on the device from the
  pack itself, like link previews (PROTOCOL §5).

### 5. Making a pack

- **My stickers → Create a pack**, or **hold a sticker of no pack → Add to a pack**.
- Name it (the author defaults to empty: no name is attached unless the person types one).
- Add stickers from photos, camera, files, stickers made on a keyboard, favorites, or a
  sticker in a chat, through the **sticker maker** (on the phones), on par with Sticker.ly and
  WASticker: automatic subject cut-out on the device (iOS Vision; Android ML Kit Subject
  Segmentation through Play services, manual tools where it's missing), erase and restore brush
  with a loupe, crop (free, square, circle, rounded), outline (white die-cut, black, any colour,
  thickness, optional shadow), text layers (fonts, colours, outline) and emoji overlays, with
  undo. The desktop adds pictures from files without the cut-out.
- Each sticker gets 1 to 3 emoji, typed with the system emoji keyboard (no in-app emoji grid),
  and an optional description read aloud by screen readers.
- The core decodes each picture with bounds, fits it in 512 × 512 on a transparent square and
  re-encodes it as WebP, so no byte of the original (or its metadata) is kept or sent.
- A pack is a **draft** on the device until it has a title and at least one sticker (at most 60)
  and is **shared** (published): the
  core encrypts and uploads it (§7.4) and keeps the delete token. Stickers sent from a draft go
  as stickers of no pack.
- A published pack can't change (its link names fixed content). **Edit** makes a new version
  with a new link; the old one stays for the stickers already sent and expires a year after its
  last fetch. **Delete from Songbird** deletes it from the server with its token.
- Plans count published versions (Free 5, Plus 50 a month: `packs_per_month`).

### 6. Across devices

The account's record store (PROTOCOL §10) gets:

- `p/<pack>`: an added pack (its key, its place, and for one's own packs the delete token).
  Other devices add it in the background; removing it removes it everywhere.
- `f/<pack>.<object>`: a favorite pack sticker (its key, emoji, description, when). A device
  without the pack fetches that one sticker from the pack service.
- Favorites of no pack (keyboard stickers) stay on the device that saved them: the record store
  isn't for files. To have one everywhere, add it to a pack.
- Drafts stay on the device that made them; published packs sync like any added pack.
- Recents stay on each device.

### 7. Privacy (the D-0333 bar)

- The server sees a pack's ID, object count and padded sizes, and when it was last fetched,
  exactly as before; never who made it, its title or its stickers.
- A pack's key travels in its link and in each sticker sent. Anyone who receives one sticker
  can add the whole pack (as on Signal and WhatsApp). The create flow says so on Share.
- Favorites, recents and drafts are in the encrypted store; favorites and added packs sync only
  as record-store ciphertext.
- Pictures are decoded and re-encoded by the core with every size bounded before allocation;
  the decoder runs on the device that chose the picture, never on what arrives from others.

## Later (not in this change)

- Importing `.songbirdpack` files and packs from other apps (share sheet, file type), and the
  helper library for sticker apps.
- ~~Animated stickers made on the device.~~ Done with sound stickers and imports: D-0334.
- A catalog of public packs.
