import SongbirdCore
import SwiftUI
import UIKit
import UserNotifications

/// Notifications (SET-14): what notifies for messages, groups and calls, the tones, sounds,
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
                SBRow("Message tone", end: .value(s?.messageTone ?? Tones.messageTones[0])) { SettingsIndex.push(.messageTone) }
            }

            SectionTitle("Groups")
            SBGroup(inset: 16) {
                ToggleRow("Show notifications", isOn: model.setting(\.notifyGroups, true))
                ToggleRow("Reaction notifications", subtitle: "Tell me when someone reacts to my messages in groups.", isOn: model.setting(\.reactionsGroups, false))
            }

            SectionTitle("Calls")
            SBGroup(inset: 16) {
                ToggleRow("Show notifications", isOn: model.setting(\.notifyCalls, true))
                SBRow("Ringtone", end: .value(s?.ringtone ?? Tones.ringtones[0])) { SettingsIndex.push(.ringtone) }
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
            Footnote("Songbird's own sounds. A chat can have its own, set in its info.")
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
            UIAccessibility.post(notification: .announcement, argument: "Playing \(t)")
        }
    }
}
