import SongbirdCore
import SwiftUI

/// What names the device a call goes on on: its name, or "another device".
private func deviceWords(_ away: CallElsewhere) -> String {
    away.deviceName.isEmpty ? "another device" : away.deviceName
}

/// The quiet bar of a call going on on another of this account's devices (D-0319): "On a call
/// with Mara on Radu's MacBook · Switch here". Over the app, where the folded call's bar goes,
/// while nothing goes on here.
struct ElsewhereBar: View {
    let away: CallElsewhere
    @State private var center = CallCenter.shared
    @Environment(\.sb) private var sb

    var body: some View {
        let words = "On a call with \(CallCenter.title(away)) on \(deviceWords(away))"
        HStack(spacing: 10) {
            Glyph(away.video ? .video : .phone, size: 15)
                .foregroundStyle(sb.primary)
                .accessibilityHidden(true)
            Text(words)
                .sbFont(.small, .medium)
                .foregroundStyle(sb.fg)
                .lineLimit(1)
                .truncationMode(.tail)
            Spacer(minLength: 4)
            Button("Switch here") { Task { await center.switchHere() } }
                .buttonStyle(.sb(.primary, .small, fill: false))
        }
        .padding(.leading, 16)
        .padding(.trailing, 6)
        .padding(.vertical, 6)
        .background(sb.card, in: Capsule())
        .overlay(Capsule().strokeBorder(sb.border, lineWidth: 1 / UIScreen.main.scale))
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(words)
        .accessibilityAction(named: "Switch here") { Task { await center.switchHere() } }
    }
}

/// The card of a call another of this account's devices asks this phone to carry on ("Move
/// to…" there): it rings softly, "Continue the call from {device}".
struct ContinueCallCard: View {
    let away: CallElsewhere
    @State private var center = CallCenter.shared
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    var body: some View {
        let title = "Continue the call from \(deviceWords(away))"
        let who = CallCenter.title(away)
        let chat = away.group ?? away.peer ?? away.call
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 12) {
                Avatar(name: who, id: chat, size: 44, photo: away.peer.flatMap { model.photo(of: $0) }, group: away.group != nil)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .sbFont(.body, .semibold)
                        .foregroundStyle(sb.fg)
                        .fixedSize(horizontal: false, vertical: true)
                    Text("With \(who) · End-to-end encrypted")
                        .sbFont(.small)
                        .foregroundStyle(sb.mutedFg)
                        .lineLimit(1)
                }
            }
            HStack(spacing: 8) {
                Button("Not now") { center.notNow() }
                    .buttonStyle(.sb(.ghost, .medium))
                Button { Task { await center.switchHere() } } label: {
                    HStack(spacing: 6) {
                        Glyph(away.video ? .video : .phone, size: 16)
                        Text("Pick up")
                    }
                }
                .buttonStyle(.sb(.primary, .medium))
            }
        }
        .padding(16)
        .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.sheet, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: sb.r.sheet, style: .continuous).strokeBorder(sb.border, lineWidth: 1 / UIScreen.main.scale))
        .shadow(color: .black.opacity(0.18), radius: 20, y: 8)
        .padding(.horizontal, 16)
        .padding(.bottom, 12)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(.isModal)
    }
}

/// "Move to": this account's other devices. The one picked rings softly with "Continue the
/// call from {this phone}"; picking it up there moves the call, and this phone leaves by itself
/// (D-0319). Which of them is on just now isn't known: the call goes to the one named.
struct MoveCallSheet: View {
    @State private var model = AppModel.shared
    @State private var devices: [Device]?
    @State private var failed = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            SBPage {
                if let devices {
                    let others = devices.filter { !$0.current }
                    if others.isEmpty {
                        Footnote("You have no other devices. Link one in You → Devices.")
                    } else {
                        SBGroup {
                            ForEach(others) { d in
                                SBRow(d.name, subtitle: d.pending ? "Finishing linking…" : nil) {
                                    dismiss()
                                    CallCenter.shared.move(to: d.id)
                                }
                            }
                        }
                        .padding(.top, 8)
                        Footnote("The device you pick rings while Songbird is open or running there. Pick up there and the call moves without a gap.")
                    }
                } else if failed {
                    Footnote("Your devices couldn't be listed.")
                } else {
                    ProgressView().frame(maxWidth: .infinity).padding(.top, 24)
                }
            }
            .navigationTitle("Move to")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
        .task {
            guard let core = model.core else { failed = true; return }
            do { devices = try await core.devices() } catch { failed = true }
        }
    }
}
