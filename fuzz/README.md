# Fuzzing

Every decoder that touches untrusted input has a libFuzzer target here. The crate is outside the main workspace because it needs nightly.

| Target | Decoder | Crate |
| --- | --- | --- |
| `client_hello` | inner TLS ClientHello SNI scanner | `songbird-proxy` |
| `proxy_link` | proxy link parser | `songbird-proxy` |
| `config_toml` | configuration file + environment overrides | `songbird-types` |
| `id_parse` | 16-byte IDs from bytes and hex | `songbird-types` |
| `registration_request` | registration request and invite codes | `songbird-proto` |
| `pow_challenge` | proof-of-work challenge and its MAC | `songbird-pow` |
| `ed25519_key` | Ed25519 public-key check | `songbird-keys` |
| `username` | username proof verification and parser | `songbird-keys` |
| `keypackages` | MLS KeyPackage checks; KeyPackage upload and fetch decoders | `songbird-keys`, `songbird-proto` |
| `prekeys` | key directory upload and bundle decoders; XEdDSA, X25519 and ML-KEM-1024 checks | `songbird-proto`, `songbird-keys` |
| `devices` | signed device list, link request and provisioning decoders; provisioning envelopes; WebAuthn checks | `songbird-proto`, `songbird-keys` |
| `profile` | profile upload and sender-certificate decoders | `songbird-proto` |
| `kt` | akd lookup, history and audit proof decoders and verification; signed heads | `songbird-akd` |
| `content` | padded plaintext and encrypted content decoders and validation | `songbird-content` |
| `franking` | franking stamps in front of envelopes; report bodies | `songbird-proto` |
| `mls_wire` | `PrivateMessage` prefix, commit bundle, `GroupInfo` signer | `songbird-groups` |
| `mls_commit` | commit bundles against a real post-quantum group; stored group records | `songbird-groups` |
| `attachment_decrypt` | the attachment format: header, commitment, chunks, padding; tampered ciphertexts | `songbird-content` |
| `upload_grant` | upload grant requests; parts covering an upload | `songbird-api` |
| `s3_multipart_xml` | the object store's multipart answers | `songbird-s3` |
| `media_url` | signed media URL queries; `Range` headers | `songbird-api` |
| `pack_manifest` | pack manifests: length prefix, padding, bounds | `songbird-content` |
| `gif_proxy` | GIF requests, the provider's answers, media tokens | `songbird-api` |
| `qr_decode` | QR codes in camera frames, any shape and stride | `songbird-camera` |
| `jpeg_strip` | a still's metadata filter: segments, EXIF orientation, scans | `songbird-camera` |

```bash
cargo xtask fuzz --secs 60            # every target, 60 s each (CI fast checks do not fuzz)
cargo xtask fuzz --secs 600 client_hello
```

Nightly CI runs each target for 10 minutes and uploads new corpus entries and any crash as
artifacts. Corpora live in `fuzz/corpus/<target>/`; seeds worth keeping are committed. Every crash
becomes a regression test in the owning crate before the fix lands (SECURITY.md).
