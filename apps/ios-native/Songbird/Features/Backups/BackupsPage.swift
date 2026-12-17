import SongbirdCore
import SwiftUI

/// Backups (BK-1..4): off, a call-out and the wizard; on, the status the core reports (the last
/// backup, its size, the run in progress, why the last one failed), where they go, what's in
/// them and how often, then transfer, restore and turning them off. The settings are this
/// device's own (`backup_settings`); everything is encrypted with the recovery key first.
struct BackupsPage: View {
    @State private var model = AppModel.shared
    @State private var settings: BackupSettings?
    @State private var failed = false
    @State private var settingUp = false
    @State private var choosing = false
    @State private var choosingSecond = false
    @State private var turningOff = false
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            if let settings {
                if settings.on { on(settings) } else { off }
            } else if failed {
                EmptyState(icon: .alert, title: "Couldn't load your backup settings", message: "Try again in a moment.") {
                    Button("Try again") { Task { await load() } }
                        .buttonStyle(.sb(.secondary, .medium))
                }
                .padding(.top, 16)
                SectionTitle("More")
                more(on: false)
            } else {
                ProgressView().frame(maxWidth: .infinity).padding(.vertical, 40)
            }
            Footnote("Your chats stay out of iCloud's own backups. Songbird backups are encrypted with your recovery key on this iPhone before they leave it.")
                .padding(.top, 8)
        }
        .navigationTitle("Backups")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .sheet(isPresented: $settingUp, onDismiss: { Task { await load() } }) {
            NavigationStack {
                BackupSetupStep(fromOnboarding: false) { settingUp = false }
                    .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { settingUp = false } } }
            }
        }
        .sheet(isPresented: $choosing) {
            if let settings {
                BackupPlaceSheet(current: settings) { chosen in
                    choosing = false
                    save(chosen, thenBackUp: true)
                }
            }
        }
        .confirmationDialog("Turn off backups?", isPresented: $turningOff, titleVisibility: .visible) {
            Button("Turn off", role: .destructive, action: turnOff)
        } message: {
            if let second = settings?.second {
                Text("Your backups in \(settings?.place.label ?? "its place") and \(second.label) are deleted, and new messages aren't backed up.")
            } else {
                Text("Your backup in \(settings?.place.label ?? "its place") is deleted, and new messages aren't backed up.")
            }
        }
        .confirmationDialog("Second destination", isPresented: $choosingSecond, titleVisibility: .visible) {
            if let settings {
                // A second copy goes where nothing needs a sign-in of its own: Songbird's
                // servers or a file on this iPhone, never the main place.
                ForEach([BackupPlace.server, .folder].filter { $0 != settings.place }, id: \.self) { place in
                    Button(place.label) { setSecond(place) }
                }
                if settings.second != nil {
                    Button("None", role: .destructive) { setSecond(nil) }
                }
            }
        } message: {
            Text("A second copy keeps your chats safe if one place has a problem. Both are encrypted the same way.")
        }
    }

    // MARK: Off

    private var off: some View {
        VStack(alignment: .leading, spacing: 0) {
            SBCard {
                VStack(spacing: 12) {
                    Glyph(.cloud, size: 28)
                        .foregroundStyle(sb.primary)
                        .frame(width: 64, height: 64)
                        .background(sb.accent, in: Circle())
                        .accessibilityHidden(true)
                    Text("Back up your chats")
                        .sbFont(.title, .semibold)
                        .foregroundStyle(sb.fg)
                        .accessibilityAddTraits(.isHeader)
                    Text("Keep your messages if you lose or replace your phone. Backups are encrypted with your recovery key, so only you can open them.")
                        .sbFont(.body)
                        .foregroundStyle(sb.mutedFg)
                        .multilineTextAlignment(.center)
                    Button("Set up backups") { settingUp = true }
                        .buttonStyle(.sb(.primary, .medium))
                        .padding(.top, 4)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 8)
            }
            .padding(.top, 16)
            SectionTitle("More")
            more(on: false)
        }
    }

    // MARK: On

    private func on(_ s: BackupSettings) -> some View {
        let state = model.backup
        let running = state?.running ?? false
        return VStack(alignment: .leading, spacing: 0) {
            SBCard {
                HStack(alignment: .top, spacing: 12) {
                    IconTile(icon: s.place.icon)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Backing up to \(s.place.label)")
                            .sbFont(.body, .semibold)
                            .foregroundStyle(sb.fg)
                        Text(Self.last(state))
                            .sbFont(.small)
                            .foregroundStyle(sb.mutedFg)
                        Text("\(s.every.label) · \(s.includeMedia ? "Photos and videos included" : "Messages only")")
                            .sbFont(.small)
                            .foregroundStyle(sb.mutedFg)
                        if let second = s.second {
                            Text("A second copy in \(second.label)")
                                .sbFont(.small)
                                .foregroundStyle(sb.mutedFg)
                        }
                    }
                    Spacer(minLength: 0)
                }
                .accessibilityElement(children: .combine)
                if running, let state {
                    let fraction = state.total > 0 ? Double(state.done) / Double(state.total) : 0
                    ProgressView(value: fraction)
                        .tint(sb.primary)
                        .accessibilityLabel("Backing up")
                        .accessibilityValue("\(Int((fraction * 100).rounded())) percent")
                    Text(state.total > 0 ? "Backing up… \(Int((fraction * 100).rounded()))%" : "Backing up…")
                        .sbFont(.small)
                        .foregroundStyle(sb.mutedFg)
                }
                if !running, let problem = state?.problem, let kind = state?.problemKind {
                    // Each kind of failure with its own fix (BK-2).
                    switch kind {
                    case .storageFull:
                        Banner(tone: .warning, icon: .alert, text: "Your last backup didn't finish because \(s.place.label) is full. Free up space there, or choose another place.")
                        HStack(spacing: 8) {
                            Button("Choose another place") { choosing = true }
                                .buttonStyle(.sb(.primary, .small))
                            Button("Try again", action: backUpNow)
                                .buttonStyle(.sb(.ghost, .small))
                        }
                    case .signedOut:
                        Banner(tone: .warning, icon: .alert, text: "Your last backup didn't finish because Songbird was signed out of \(s.place.label). Sign in again to keep backing up.")
                        Button("Sign in again") { choosing = true }
                            .buttonStyle(.sb(.primary, .small))
                    case .other:
                        Banner(tone: .warning, icon: .alert, text: "Your last backup didn't finish. \(problem)")
                        HStack(spacing: 8) {
                            Button("Try again", action: backUpNow)
                                .buttonStyle(.sb(.primary, .small))
                            Button("Choose another place") { choosing = true }
                                .buttonStyle(.sb(.ghost, .small))
                        }
                    }
                }
                Button(action: backUpNow) {
                    Label { Text(running ? "Backing up…" : "Back up now") } icon: { Glyph(.upload, size: 16) }
                }
                .buttonStyle(.sb(.secondary, .medium))
                .disabled(running)
            }
            .padding(.top, 16)

            SectionTitle("Back up to")
            SBGroup {
                SBRow(title: s.place.label, subtitle: s.place.note, end: .chevron, action: { choosing = true }) {
                    IconTile(icon: s.place.icon)
                } trailing: {
                    EmptyView()
                }
                SBRow("Second destination", icon: .layers, subtitle: "Keep a second copy somewhere else", end: .value(s.second?.label ?? "None")) {
                    choosingSecond = true
                }
            }

            SectionTitle("Options")
            SBGroup {
                ToggleRow("Include photos and videos", subtitle: "Backups are bigger with media.", icon: .image, isOn: Binding(
                    get: { s.includeMedia },
                    set: { v in var n = s; n.includeMedia = v; save(n) }
                ))
            }
            Picker("How often", selection: Binding(get: { s.every }, set: { v in var n = s; n.every = v; save(n) })) {
                ForEach(BackupEvery.allCases, id: \.self) { Text($0.label).tag($0) }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 16)
            .padding(.top, 12)
            Footnote("A backup runs when one is due: while Songbird is open, or in the background while your phone charges on Wi-Fi.")

            SectionTitle("More")
            more(on: true)
        }
    }

    private func more(on: Bool) -> some View {
        SBGroup {
            SBRow("Transfer to a new phone", icon: .smartphone, subtitle: "Straight to a new phone, over Wi-Fi", end: .chevron) {
                SettingsIndex.push(.transfer)
            }
            SBRow("Restore from a backup", icon: .download, end: .chevron) { SettingsIndex.push(.restore) }
            if on {
                SBRow("Turn off backups", icon: .trash, danger: true) { turningOff = true }
            }
        }
    }

    private static func last(_ state: BackupState?) -> String {
        guard let state, state.lastMs > 0 else { return "No backup yet" }
        return "Last backup \(Times.when(state.lastMs).lowercased()) · \(Times.size(state.lastBytes))"
    }

    // MARK: Actions

    private func load() async {
        failed = false
        guard let core = model.core else { failed = settings == nil; return }
        do {
            settings = try await core.backupSettings()
        } catch {
            if settings == nil { failed = true } else { toast(explain(error)) }
        }
    }

    private func save(_ s: BackupSettings, thenBackUp: Bool = false) {
        let before = settings
        settings = s
        Task {
            guard await model.run({ try await $0.setBackupSettings(settings: s) }) else {
                settings = before
                return
            }
            if thenBackUp { backUpNow() }
        }
    }

    private func setSecond(_ place: BackupPlace?) {
        guard var s = settings else { return }
        s.second = place
        if place == .folder, s.place != .folder { s.folder = BackupFolder.url?.path ?? "" }
        save(s, thenBackUp: place != nil)
    }

    private func backUpNow() {
        Task {
            do {
                try await BackgroundBackup.backUpNow()
            } catch {
                // The status card shows the problem the core recorded.
                if model.backup?.problem == nil { toast(explain(error)) }
            }
        }
    }

    private func turnOff() {
        Task {
            guard await model.run({ try await $0.deleteBackup() }) else { return }
            await load()
            toast("Backups are off")
        }
    }
}

/// Choosing where backups go, with the sign-in a self-hosted place needs; Save keeps it.
private struct BackupPlaceSheet: View {
    let current: BackupSettings
    let save: (BackupSettings) -> Void
    @State private var draft: BackupSettings
    @Environment(\.dismiss) private var dismiss

    init(current: BackupSettings, save: @escaping (BackupSettings) -> Void) {
        self.current = current
        self.save = save
        _draft = State(initialValue: current)
    }

    var body: some View {
        NavigationStack {
            SBPage {
                BackupPlacePicker(settings: $draft)
                    .padding(.top, 12)
                Footnote("Wherever you choose, the backup is encrypted on this iPhone first.")
            }
            .navigationTitle("Back up to")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        var s = draft
                        if s.place == .folder { s.folder = BackupFolder.url?.path ?? "" }
                        save(s)
                    }
                    .disabled(!BackupPlacePicker.ready(draft) || draft == current)
                }
            }
        }
    }
}
