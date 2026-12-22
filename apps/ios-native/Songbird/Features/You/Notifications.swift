import SongbirdCore
import SwiftUI
import UIKit
import UniformTypeIdentifiers
import UserNotifications

/// Notifications: what notifies for messages, groups and calls, the tones, sounds,
/// the private preview, and how muting and per-chat settings fit. The core applies every
/// switch when it decides a notice (`notify.rs`); this page only sets them.
struct NotificationsPage: View {
    @State private var model = AppModel.shared
    @State private var allowed: UNAuthorizationStatus?
    @Environment(\.scenePhase) private var phase
    @Environment(\.sb) private var sb

    var body: some View {
        let s = model.settings
        SBPage {
            if allowed == .denied {
                // Without this the switches below would look like they do something they can't.
                Banner(tone: .warning, icon: .bellOff, text: "Notifications are off for Songbird in your device's settings. Nothing below shows until you turn them on.", action: ("Open Settings", openSettings))
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
            } else if allowed == .notDetermined {
                // Skipped in onboarding: asked here, the one place it still can be.
                Banner(tone: .info, icon: .bell, text: "Songbird hasn't asked to show notifications yet. Until you allow them, nothing below shows.", action: ("Allow notifications", allow))
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
            }

            SectionTitle("Messages")
            SBGroup(inset: 16) {
                ToggleRow("Show notifications", isOn: model.setting(\.notifyMessages, true))
                ToggleRow("Reaction notifications", subtitle: "Tell me when someone reacts to my messages.", isOn: model.setting(\.reactionsMessages, true))
                SBRow("Message tone", end: .value(Tones.title(s?.messageTone ?? Tones.messageTones[0]))) { SettingsIndex.push(.messageTone) }
            }

            SectionTitle("Groups")
            SBGroup(inset: 16) {
                ToggleRow("Show notifications", isOn: model.setting(\.notifyGroups, true))
                AlertToneRow(value: s?.groupTone ?? "", fallback: s?.messageTone ?? "Chirp") { tone in
                    model.change { $0.groupTone = tone }
                }
                ToggleRow("Reaction notifications", subtitle: "Tell me when someone reacts to my messages in groups.", isOn: model.setting(\.reactionsGroups, false))
            }

            SectionTitle("Calls")
            SBGroup(inset: 16) {
                ToggleRow("Show notifications", isOn: model.setting(\.notifyCalls, true))
                SBRow("Ringtone", end: .value(Tones.title(s?.ringtone ?? Tones.ringtones[0]))) { SettingsIndex.push(.ringtone) }
            }

            SectionTitle("Sound and privacy")
            SBGroup(inset: 16) {
                ToggleRow("Play sounds", subtitle: "Sounds for new messages. Calls ring as your device's ring and silent settings allow.", isOn: model.setting(\.notifySound, true))
                ToggleRow("Hide sender and message", subtitle: "Notifications only say \u{201C}New message\u{201D}. Open Songbird to see who wrote and what.", isOn: model.setting(\.hideNotificationContent, false))
            }

            SectionTitle("Good to know")
            VStack(alignment: .leading, spacing: 12) {
                note(.bellOff, "Muting a chat", "Mute any chat for 8 hours, 1 week or always from its info. Muted chats still count messages, quietly, and mentions of you still notify.")
                note(.sliders, "Per-chat settings", "A chat's own sound or notification setting, set in its info, comes before these.")
                note(.lock, "What Apple sees", "Only that something arrived for your device. The message is opened on your device.")
            }
            .padding(.horizontal, 16)
        }
        .navigationTitle("Notifications")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: phase) { if phase == .active { allowed = await Notices.status() } }
    }

    private func allow() {
        Task {
            if await Notices.ask() { Push.register() }
            allowed = await Notices.status()
        }
    }

    private func note(_ icon: Icon, _ title: String, _ line: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            IconTile(icon: icon)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).sbFont(.body, .medium).foregroundStyle(sb.fg)
                Text(line).sbFont(.small).foregroundStyle(sb.mutedFg).fixedSize(horizontal: false, vertical: true)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private func openSettings() {
        if let url = URL(string: UIApplication.openNotificationSettingsURLString) { UIApplication.shared.open(url) }
    }
}

/// The ringtone or the message tone: each choice plays as it's chosen.
struct TonePage: View {
    let ring: Bool
    @State private var model = AppModel.shared

    private var tones: [String] { ring ? Tones.ringtones : Tones.messageTones }
    private var chosen: String {
        ring ? (model.settings?.ringtone ?? Tones.ringtones[0]) : (model.settings?.messageTone ?? Tones.messageTones[0])
    }

    var body: some View {
        SBPage {
            SectionTitle(ring ? "Songbird ringtones" : "Message tones")
            SBGroup(inset: 16) {
                ForEach(tones, id: \.self) { t in
                    RadioRow(title: t, selected: chosen == t) { choose(t) }
                }
            }
            if ring {
                Footnote("iPhone calls use built-in ringtones. A chat’s ringtone plays when the caller is known before ringing and notification details are visible.")
            } else {
                PersonalAlerts(chosen: chosen, choose: choose)
            }
        }
        .navigationTitle(ring ? "Ringtone" : "Message tone")
        .navigationBarTitleDisplayMode(.inline)
        .onDisappear { Tones.stop() }
    }

    private func choose(_ t: String) {
        model.change { s in
            if ring { s.ringtone = t } else { s.messageTone = t }
        }
        if t == "None" {
            Tones.stop()
        } else {
            Tones.play(t)
            UIAccessibility.post(notification: .announcement, argument: "Playing \(Tones.title(t))")
        }
    }
}

/// Chooses a sound for the enclosing chat or the Groups section.
struct AlertToneRow: View {
    let value: String
    let fallback: String
    var ring = false
    @State private var importing = false
    @State private var items: [PersonalSound] = []
    let change: (String) -> Void

    var body: some View {
        Menu {
            ForEach([""] + (ring ? Tones.ringtones : Tones.messageTones + items.map(\.id)), id: \.self) { tone in
                let label = tone.isEmpty ? "Default (\(Tones.title(fallback)))" : Tones.title(tone)
                Button {
                    change(tone)
                    let sample = tone.isEmpty ? fallback : tone
                    if sample == "None" { Tones.stop() } else { Tones.play(sample) }
                } label: {
                    if tone == value { Label(label, systemImage: "checkmark") }
                    else { Text(label) }
                }
            }
            if !ring { Button("Import sound…") { importing = true } }
        } label: {
            SBRow(ring ? "Ringtone" : "Notification tone", icon: .bell, end: .value(value.isEmpty ? "Default" : Tones.title(value)))
        }.buttonStyle(.plain)
        .modifier(AlertImporter(picking: $importing, items: $items) { id in
            change(id)
            Tones.play(id)
        })
        .onDisappear { Tones.stop() }
    }
}

private struct PersonalAlerts: View {
    let chosen: String
    let choose: (String) -> Void
    @State private var items: [PersonalSound] = []
    @State private var picking = false
    @State private var removing: PersonalSound?

    var body: some View {
        SectionTitle("On this iPhone")
        SBGroup(inset: 16) {
            ForEach(items, id: \.id) { item in
                RadioRow(title: item.title, selected: chosen == item.id) { choose(item.id) }
            }
            SBRow("Import sound…") { picking = true }
            if !items.isEmpty {
                Menu {
                    ForEach(items, id: \.id) { item in
                        Button(item.title, role: .destructive) { removing = item }
                    }
                } label: { SBRow("Remove a sound…") }.buttonStyle(.plain)
            }
        }
        .modifier(AlertImporter(picking: $picking, items: $items, choose: choose))
        .confirmationDialog("Remove this copy? Chats using it will play Chirp.", isPresented: Binding(
            get: { removing != nil }, set: { if !$0 { removing = nil } }), titleVisibility: .visible, presenting: removing) { item in
            Button("Remove \(item.title)", role: .destructive) {
                Tones.stop()
                AppModel.shared.now { core in
                    try core.removeSound(id: item.id)
                    items.removeAll { $0.id == item.id }
                    if chosen == item.id { AppModel.shared.change { $0.messageTone = "Chirp" } }
                }
            }
        }
        Footnote("WAV, MP3 or M4A up to 12 MB. The first 5 seconds stay on this iPhone. Other devices play Chirp.")
    }
}

private struct AlertImporter: ViewModifier {
    @Binding var picking: Bool
    @Binding var items: [PersonalSound]
    let choose: (String) -> Void
    @State private var working = false

    func body(content: Content) -> some View {
        content.disabled(working)
            .overlay { if working { ProgressView() } }
            .onAppear { items = (try? AppModel.shared.core?.personalSounds(ring: false)) ?? [] }
            .fileImporter(isPresented: $picking, allowedContentTypes: [.wav, .mp3, .mpeg4Audio]) { result in
                guard case .success(let url) = result else { return }
                working = true
                Task { @MainActor in
                    defer { working = false }
                    let data = await Task.detached(priority: .userInitiated) { () -> Data? in
                        let access = url.startAccessingSecurityScopedResource()
                        defer { if access { url.stopAccessingSecurityScopedResource() } }
                        guard let file = try? FileHandle(forReadingFrom: url) else { return nil }
                        defer { try? file.close() }
                        return try? file.read(upToCount: 12 * 1024 * 1024 + 1)
                    }.value
                    guard let data else { toast("Couldn’t open this sound."); return }
                    let title = url.deletingPathExtension().lastPathComponent
                    guard let id = await AppModel.shared.ask({ try await $0.importSound(ring: false, title: title, bytes: data) }) else { return }
                    if var dir = AppGroup.sounds {
                        var values = URLResourceValues()
                        values.isExcludedFromBackup = true
                        try? dir.setResourceValues(values)
                    }
                    items = (try? AppModel.shared.core?.personalSounds(ring: false)) ?? []
                    choose(id)
                }
            }
    }
}
