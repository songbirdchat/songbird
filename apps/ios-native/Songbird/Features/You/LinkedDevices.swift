import SongbirdCore
import SwiftUI

/// Linked devices: the account's devices from the server's signed list, linking a
/// new one from the main phone, renaming (a label on this device) and logging one out. How many
/// may be linked is the server's to say (PROTOCOL §4.6, the plan's limit), never this page's.
/// Link codes come only from the live camera, and always ask first.
struct LinkedDevicesPage: View {
    /// A link code the shell's scanner read, to confirm here.
    var scanned: String?
    @State private var model = AppModel.shared
    @State private var devices: [Device]?
    @State private var failed = false
    @State private var main = true
    @State private var scanning = false
    @State private var confirming: String?
    @State private var linking = false
    @State private var selected: Device?
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            VStack(spacing: 12) {
                Glyph(.laptop, size: 32)
                    .foregroundStyle(sb.primary)
                    .frame(width: 72, height: 72)
                    .background(sb.accent, in: Circle())
                    .accessibilityHidden(true)
                Text("Use Songbird on your computers and tablets, even when your phone is off.")
                    .sbFont(.preview)
                    .lineSpacing(3)
                    .foregroundStyle(sb.mutedFg)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 360)
                if main {
                    Button { scanning = true } label: {
                        Label { Text("Link a device") } icon: { Glyph(.qrCode, size: 16) }
                    }
                    .buttonStyle(.sb(.primary, .medium, fill: false))
                    .disabled(linking || full)
                    if full, let limit {
                        Text("You've linked \(limit) devices. Log one out to link another.")
                            .sbFont(.small)
                            .foregroundStyle(sb.mutedFg)
                            .multilineTextAlignment(.center)
                    }
                } else {
                    Text("Link new devices from your main phone.")
                        .sbFont(.small)
                        .foregroundStyle(sb.mutedFg)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 16)
            .padding(.top, 24)

            SectionTitle("Devices")
            if let devices {
                SBGroup {
                    ForEach(devices, id: \.id) { d in
                        SBRow(title: d.name, subtitle: Self.subtitle(d), end: d.current ? .none : .chevron, action: { selected = d }) {
                            IconTile(icon: Self.icon(d))
                        } trailing: {
                            if d.current { Tag(text: "This device", tone: sb.primary) }
                        }
                    }
                }
                Footnote("Messages stay end-to-end encrypted on every device. Songbird's servers don't keep when each was last used.")
            } else if failed {
                EmptyState(icon: .wifiOff, title: "Couldn't load your devices", message: "Check your connection and try again.") {
                    Button("Try again") { Task { await load() } }
                        .buttonStyle(.sb(.secondary, .medium))
                }
            } else {
                ProgressView().frame(maxWidth: .infinity).padding(.vertical, 24)
            }
        }
        .navigationTitle("Linked devices")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            main = (try? model.core?.isMainDevice()) ?? true
            if let scanned { confirming = scanned }
            await load()
        }
        .refreshable { await load() }
        .sheet(isPresented: $scanning) {
            ScannerSheet(title: "Link a device") { text in
                scanning = false
                if LinkCode.matches(text) {
                    confirming = text
                } else {
                    toast("That isn't a Songbird link code. Open Songbird on the new device and choose Link to another device.")
                }
            }
        }
        .sheet(item: Binding(get: { confirming.map(PendingCode.init) }, set: { if $0 == nil { confirming = nil } })) { pending in
            LinkConfirmSheet(code: pending.code, linking: $linking) { done in
                confirming = nil
                if done { Task { await load() } }
            }
        }
        .sheet(item: $selected) { d in
            DeviceSheet(device: d, canLogOut: main && !d.current && !d.primary) { Task { await load() } }
        }
    }

    /// The plan's limit on devices besides the main phone; `nil` until the server said.
    private var limit: Int? {
        guard let n = model.plan?.linkedDevices, n > 0 else { return nil }
        return Int(n)
    }

    /// Every linked device the plan allows is taken (pending ones count): the server would
    /// refuse another.
    private var full: Bool {
        guard let limit, let devices else { return false }
        return devices.filter { !$0.primary }.count >= limit
    }

    /// A phone for the main one, a tablet for a tablet's name, else a computer.
    static func icon(_ d: Device) -> Icon {
        if d.primary { return .smartphone }
        let name = d.name.lowercased()
        return ["ipad", "tablet", "galaxy tab", "pixel tablet"].contains(where: name.contains) ? .tablet : .laptop
    }

    private static func subtitle(_ d: Device) -> String {
        if d.current { return d.primary ? "Main phone · Active now" : "Active now" }
        if d.pending { return "Finishing linking…" }
        return d.primary ? "Main phone" : "Linked"
    }

    private func load() async {
        guard let core = model.core else { return }
        do {
            devices = try await core.devices()
            failed = false
        } catch {
            if devices == nil { failed = true }
        }
    }
}

extension Device: @retroactive Identifiable {}

private struct PendingCode: Identifiable {
    let code: String
    var id: String { code }
}

/// A device link code (`SONGBIRD:LINK:…`, PROTOCOL §4.6).
enum LinkCode {
    static func matches(_ text: String) -> Bool {
        text.trimmingCharacters(in: .whitespacesAndNewlines).uppercased().hasPrefix("SONGBIRD:LINK:")
    }
}

/// "Link a new device?": nothing is sent until Link device.
private struct LinkConfirmSheet: View {
    let code: String
    @Binding var linking: Bool
    let finished: (Bool) -> Void
    @State private var model = AppModel.shared
    @State private var pin = false
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 16) {
            Glyph(.laptop, size: 28)
                .foregroundStyle(sb.primary)
                .frame(width: 64, height: 64)
                .background(sb.accent, in: Circle())
                .accessibilityHidden(true)
            Text("Link a new device?")
                .sbFont(.title, .semibold)
                .foregroundStyle(sb.fg)
            Text("It will be able to read and send all your messages. Only continue if you're setting up your own device right now, and nobody asked you to scan this code.")
                .sbFont(.body)
                .foregroundStyle(sb.mutedFg)
                .multilineTextAlignment(.center)
            if pin {
                Text("The new device asks for your two-step PIN.")
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
            }
            if linking {
                HStack(spacing: 8) {
                    ProgressView()
                    Text("Waiting for the new device…").sbFont(.small).foregroundStyle(sb.mutedFg)
                }
            }
            HStack(spacing: 12) {
                Button("Cancel") { finished(false) }
                    .buttonStyle(.sb(.ghost, .large))
                    .disabled(linking)
                Button("Link device", action: link)
                    .buttonStyle(.sb(.primary, .large))
                    .disabled(linking)
            }
        }
        .padding(24)
        .task { pin = (await model.ask { try await $0.factors() })?.pin ?? false }
        .presentationDetents([.medium])
        .interactiveDismissDisabled(linking)
    }

    private func link() {
        guard let core = model.core else { toast("Songbird is still starting."); return }
        linking = true
        Task {
            defer { linking = false }
            do {
                // Seals the account to the new device, waits for it to prove its keys, then
                // names it in the signed device list.
                try await core.linkDevice(code: code)
                finished(true)
                toast("Your new device is linked")
            } catch {
                toast(Self.linkProblem(error))
            }
        }
    }

    /// What went wrong linking, in words: the two refusals only linking has, else the app's
    /// own words for the failure. Named apart from the app-wide `explain`, which a method of the
    /// same name here would hide: calling it then called this one forever, and the app crashed
    /// on any other failure (a stack overflow once a scanned code's link failed).
    static func linkProblem(_ error: Error) -> String {
        if case CoreFailure.refused(409, let reason) = error {
            if reason == "limit" { return "You've linked as many devices as your plan allows. Log one out to link another." }
            if reason == "primary" { return "Only your main phone can link devices." }
        }
        return explain(error)
    }
}

/// A device's sheet: rename it here, or log it out from the main phone.
private struct DeviceSheet: View {
    let device: Device
    let canLogOut: Bool
    let changed: () -> Void
    @State private var name = ""
    @State private var confirmingLogOut = false
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var trimmed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            SBPage {
                HStack(spacing: 12) {
                    IconTile(icon: LinkedDevicesPage.icon(device))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(device.name).sbFont(.body, .semibold).foregroundStyle(sb.fg)
                        Text(device.primary ? "Main phone" : device.pending ? "Finishing linking…" : "Linked")
                            .sbFont(.small).foregroundStyle(sb.mutedFg)
                    }
                    Spacer()
                }
                .padding(.horizontal, 16)
                .padding(.top, 16)

                SectionTitle("Name")
                SBField(placeholder: "Device name", text: $name, autocap: .words, limit: 40, submit: save)
                    .padding(.horizontal, 16)
                Footnote("Only you see this name, on this device.")
                Button("Save name", action: save)
                    .buttonStyle(.sb(.primary, .large))
                    .disabled(trimmed.isEmpty || trimmed == device.name || busy)
                    .padding(.horizontal, 16)

                if canLogOut {
                    Button(role: .destructive) { confirmingLogOut = true } label: {
                        Label { Text("Log out device") } icon: { Glyph(.logOut, size: 16) }
                    }
                    .buttonStyle(.sb(.plainDestructive, .medium))
                    .padding(.horizontal, 16)
                    .padding(.top, 20)
                    .disabled(busy)
                }
            }
            .navigationTitle("Device")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
            .onAppear { if name.isEmpty { name = device.name } }
            .confirmationDialog("Log out \(device.name)?", isPresented: $confirmingLogOut, titleVisibility: .visible) {
                Button("Log out", role: .destructive, action: logOut)
            } message: {
                Text("It stops getting messages, and its chats are deleted from it.")
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func save() {
        guard !trimmed.isEmpty, trimmed != device.name, let core = AppModel.shared.core else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                try await core.renameDevice(device: device.id, name: trimmed)
                changed()
                dismiss()
                toast("Device renamed")
            } catch {
                toast(explain(error))
            }
        }
    }

    private func logOut() {
        guard let core = AppModel.shared.core else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                try await core.removeDevice(device: device.id)
                changed()
                dismiss()
                toast("\(device.name) was logged out. Group access ends when each group updates its keys.")
            } catch {
                toast(explain(error))
            }
        }
    }
}
