import SongbirdCore
import SwiftUI

/// Where a backup can go: the words, the glyph (generic, never a provider's logo) and the line.
extension BackupPlace {
    static let shown: [BackupPlace] = [.server, .folder, .iCloudDrive, .googleDrive, .oneDrive, .dropbox, .nextcloud, .s3]

    var label: String {
        switch self {
        case .server: "Songbird servers"
        case .folder: "Encrypted file"
        case .iCloudDrive: "iCloud Drive"
        case .googleDrive: "Google Drive"
        case .oneDrive: "OneDrive"
        case .dropbox: "Dropbox"
        case .nextcloud: "Nextcloud (WebDAV)"
        case .s3: "S3 bucket"
        }
    }

    var icon: Icon {
        switch self {
        case .server: .feather
        case .folder: .file
        case .iCloudDrive: .cloud
        case .googleDrive: .hardDrive
        case .oneDrive: .inbox
        case .dropbox: .archive
        case .nextcloud: .server
        case .s3: .database
        }
    }

    var note: String {
        switch self {
        case .server: "Kept by Songbird, which can't open it."
        case .folder: "A file you keep yourself, in Files on this iPhone."
        case .iCloudDrive: "Your iCloud Drive."
        case .googleDrive: "Your Google Drive."
        case .oneDrive: "Your OneDrive."
        case .dropbox: "Your Dropbox."
        case .nextcloud: "Your own server, over WebDAV."
        case .s3: "Any S3-compatible bucket."
        }
    }

    /// The core's reason this place can't take backups yet, or nil.
    @MainActor var unavailable: String? { AppModel.shared.core?.backupPlaceUnavailable(place: self) }
}

extension BackupEvery {
    var label: String {
        switch self {
        case .day: "Daily"
        case .week: "Weekly"
        case .month: "Monthly"
        }
    }
}

/// The folder an "Encrypted file" backup goes to: Songbird's own Documents, which the Files
/// app shows (On My iPhone → Songbird), so the file can be moved anywhere.
enum BackupFolder {
    static var url: URL? {
        guard let docs = try? FileManager.default.url(for: .documentDirectory, in: .userDomainMask, appropriateFor: nil, create: true) else { return nil }
        let dir = docs.appendingPathComponent("Backups", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }
}

/// The backup wizard (BK-1): where, the key check, how often, then on. Onboarding starts it at
/// "where" (it just asked why and showed the key).
extension BackupSettings {
    /// What a new account starts with: daily, to Songbird's servers, photos included. Also where a
    /// restore looks on a device with no account yet (no settings of its own to read).
    static var fresh: BackupSettings {
        BackupSettings(
            on: true, place: .server, includeMedia: true, every: .day, folder: "",
            nextcloud: NextcloudLogin(url: "", user: "", password: ""),
            s3: S3Login(endpoint: "", bucket: "", region: "", accessKey: "", secretKey: ""),
            second: nil
        )
    }
}

struct BackupSetupStep: View {
    var fromOnboarding = true
    let onDone: () -> Void
    @State private var page: Page
    @State private var settings = BackupSettings.fresh
    @State private var typed = ""
    @State private var saving = false
    @Environment(\.sb) private var sb

    enum Page { case why, place, key, options, done }

    init(fromOnboarding: Bool = true, onDone: @escaping () -> Void) {
        self.fromOnboarding = fromOnboarding
        self.onDone = onDone
        _page = State(initialValue: fromOnboarding ? .place : .why)
    }

    var body: some View {
        Group {
            switch page {
            case .why: why
            case .place: place
            case .key: keyCheck
            case .options: options
            case .done: done
            }
        }
        .id(page)
        .transition(.opacity)
        .sbAnimation(page)
    }

    private var why: some View {
        StepPage(title: "Back up your chats", message: "If you lose or replace your phone, a backup brings your messages back. It's encrypted with your recovery key, so only you can open it.") {
            EmptyView()
        } actions: {
            Button("Continue") { page = .place }.buttonStyle(.sbPrimary)
        }
    }

    private var place: some View {
        StepPage(title: "Where should backups go?", message: "Wherever you choose, the backup is encrypted on this device first.") {
            BackupPlacePicker(settings: $settings)
                .padding(.horizontal, -16)
        } actions: {
            Button("Continue") { page = fromOnboarding ? .options : .key }
                .buttonStyle(.sbPrimary)
                .disabled(!BackupPlacePicker.ready(settings))
        }
    }

    private var keyCheck: some View {
        let key = (try? AppModel.shared.core?.recoveryKey()) ?? ""
        let full = OnboardingRules.keySymbols(typed).count >= 4
        let ok = OnboardingRules.keyTailMatches(key, typed)
        return StepPage(title: "Confirm your recovery key", message: "Backups are locked with your recovery key, and it can move your account to a new phone, so guard it like a password. Type its last group of four to show you still have it.") {
            Text("Last group of your recovery key").sbFont(.small, .medium).foregroundStyle(sb.mutedFg).padding(.bottom, 6)
            SBField(placeholder: "Last 4 characters", text: $typed, mono: true, keyboard: .asciiCapable, autocap: .characters)
            .onChange(of: typed) { _, new in let cleaned = String(OnboardingRules.keySymbols(new).prefix(4)); if cleaned != new { typed = cleaned } }
            FieldNote(text: !full ? "It's the last block on your recovery sheet." : ok ? "That's right." : "That doesn't match. Check the last block of your key.", problem: full && !ok)
        } actions: {
            Button("Continue") { page = .options }.buttonStyle(.sbPrimary).disabled(!ok)
        }
    }

    private var options: some View {
        StepPage(title: "How often?", message: "A backup runs when one is due: while Songbird is open, or in the background while your phone charges on Wi‑Fi.") {
            SBGroup(inset: 16) {
                ForEach(BackupEvery.allCases, id: \.self) { every in
                    RadioRow(title: every.label, selected: settings.every == every) { settings.every = every }
                }
            }
            .padding(.horizontal, -16)
            SBGroup(inset: 16) {
                ToggleRow("Include photos and videos", subtitle: "Backups are bigger with media.", isOn: $settings.includeMedia)
            }
            .padding(.horizontal, -16)
            .padding(.top, 16)
        } actions: {
            Button(saving ? "Turning on…" : "Turn on backups", action: turnOn).buttonStyle(.sbPrimary).disabled(saving)
        }
    }

    private var done: some View {
        StepPage(title: "Backups are on", message: "Your first backup to \(settings.place.label) is running now. After that, Songbird backs up \(settings.every.label.lowercased()).") {
            HStack { Spacer(); Glyph(.shieldCheck, size: 40).foregroundStyle(sb.primary).frame(width: 80, height: 80).background(sb.accent, in: Circle()); Spacer() }
        } actions: {
            Button("Done", action: onDone).buttonStyle(.sbPrimary)
        }
    }

    private func turnOn() {
        var s = settings
        s.on = true
        if s.place == .folder { s.folder = BackupFolder.url?.path ?? "" }
        saving = true
        let chosen = s
        Task {
            defer { saving = false }
            guard await AppModel.shared.run({ try await $0.setBackupSettings(settings: chosen) }) else { return }
            page = .done
            Task { try? await BackgroundBackup.backUpNow() }
        }
    }
}

/// The places as rows, one chosen, with the fields a self-hosted place needs.
struct BackupPlacePicker: View {
    @Binding var settings: BackupSettings
    @Environment(\.sb) private var sb

    static func ready(_ s: BackupSettings) -> Bool {
        switch s.place {
        case .nextcloud: !s.nextcloud.url.isEmpty && !s.nextcloud.user.isEmpty && !s.nextcloud.password.isEmpty
        case .s3: !s.s3.endpoint.isEmpty && !s.s3.bucket.isEmpty && !s.s3.accessKey.isEmpty && !s.s3.secretKey.isEmpty
        default: true
        }
    }

    var body: some View {
        VStack(spacing: 16) {
            SBGroup {
                ForEach(BackupPlace.shown, id: \.self) { place in
                    let reason = place.unavailable
                    SBRow(title: place.label, subtitle: reason ?? place.note, action: reason == nil ? { settings.place = place } : nil) {
                        IconTile(icon: place.icon)
                    } trailing: {
                        if reason == nil { RadioMark(selected: settings.place == place) }
                    }
                    .opacity(reason == nil ? 1 : 0.55)
                    .accessibilityAddTraits(settings.place == place ? .isSelected : [])
                }
            }
            if settings.place == .nextcloud {
                SBCard {
                    labelled("Server URL", "Your Nextcloud's address. Backups go in a Songbird folder there.") {
                        SBField(placeholder: "https://cloud.example.org", text: $settings.nextcloud.url, keyboard: .URL, autocap: .never, autocorrect: false)
                    }
                    labelled("Username", nil) {
                        SBField(placeholder: "Nextcloud username", text: $settings.nextcloud.user, contentType: .username, autocap: .never, autocorrect: false)
                    }
                    labelled("App password", "Make one in Nextcloud under Settings → Security. It stays on this device.") {
                        SBField(placeholder: "App password", text: $settings.nextcloud.password, secure: true, autocap: .never, autocorrect: false)
                    }
                }
            }
            if settings.place == .s3 {
                SBCard {
                    labelled("Endpoint", nil) { SBField(placeholder: "https://s3.example.com", text: $settings.s3.endpoint, keyboard: .URL, autocap: .never, autocorrect: false) }
                    labelled("Bucket", nil) { SBField(placeholder: "my-songbird-backups", text: $settings.s3.bucket, autocap: .never, autocorrect: false) }
                    labelled("Access key ID", nil) { SBField(placeholder: "Access key ID", text: $settings.s3.accessKey, autocap: .never, autocorrect: false) }
                    labelled("Secret access key", "It stays on this device. Give the key access to this bucket only.") {
                        SBField(placeholder: "Secret access key", text: $settings.s3.secretKey, secure: true, autocap: .never, autocorrect: false)
                    }
                    labelled("Region", "Leave empty unless your provider needs one.") { SBField(placeholder: "us-east-1", text: $settings.s3.region, autocap: .never, autocorrect: false) }
                }
            }
        }
    }

    private func labelled<F: View>(_ title: String, _ note: String?, @ViewBuilder field: () -> F) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).sbFont(.small, .medium).foregroundStyle(sb.mutedFg)
            field()
            if let note { Text(note).sbFont(.caption).foregroundStyle(sb.mutedFg) }
        }
    }
}

/// The chosen mark of a one-of-many row: a filled circle with a check, or an empty ring.
struct RadioMark: View {
    let selected: Bool
    @Environment(\.sb) private var sb

    var body: some View {
        ZStack {
            Circle().strokeBorder(selected ? sb.primary : sb.input, lineWidth: 2)
            if selected {
                Circle().fill(sb.primary)
                Glyph(.check, size: 13).foregroundStyle(sb.onPrimary)
            }
        }
        .frame(width: 22, height: 22)
        .accessibilityHidden(true)
    }
}
