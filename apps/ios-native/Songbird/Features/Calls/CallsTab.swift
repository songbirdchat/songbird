import SongbirdCore
import SwiftUI

/// The glyph, the word and the danger of a call's direction. Missed calls differ in
/// glyph, word and colour, never colour alone.
func callDirection(_ c: CallEntry) -> (icon: Icon, word: String, missed: Bool) {
    // On another of this account's devices: named. "Answered on …" while only that
    // device knows how it went; "Incoming on …" once the history across the devices says.
    if let elsewhere = c.elsewhere, c.direction == .incoming || c.direction == .outgoing {
        let device = elsewhere.isEmpty ? "another device" : elsewhere
        if c.direction == .incoming {
            return (.phoneIncoming, c.secs == 0 ? "Answered on \(device)" : "Incoming on \(device)", false)
        }
        return (.phoneOutgoing, "Outgoing on \(device)", false)
    }
    return switch c.direction {
    case .missed: (.phoneMissed, "Missed", true)
    case .failed: (.phoneOff, "Couldn't connect", true)
    case .incoming: c.secs == 0 ? (.phoneIncoming, "Declined", false) : (.phoneIncoming, "Incoming", false)
    case .outgoing: c.secs == 0 ? (.phoneOutgoing, "No answer", false) : (.phoneOutgoing, "Outgoing", false)
    }
}

/// A row's word: for a call that connected on another device, the device alone ("Ana's
/// iPhone", beside the arrow that says which way), so the time and length still fit; the call's
/// page and VoiceOver say "Incoming on Ana's iPhone".
func callRowWord(_ c: CallEntry, _ word: String) -> String {
    if let device = c.elsewhere, !device.isEmpty, c.secs > 0, c.direction == .incoming || c.direction == .outgoing {
        return device
    }
    return word
}

/// "Outgoing video call", "Missed voice call".
func callKindLine(_ c: CallEntry) -> String {
    c.elsewhere != nil && (c.direction == .incoming || c.direction == .outgoing)
        ? "\(c.video ? "Video" : "Voice") call · \(callDirection(c).word)"
        : "\(callDirection(c).word) \(c.video ? "video" : "voice") call"
}

/// "12 sec", "4 min", "1 hr 5 min".
func callLength(_ secs: UInt32) -> String {
    let (h, m) = (secs / 3600, secs / 60 % 60)
    switch (h, m) {
    case (0, 0): return "\(secs) sec"
    case (0, _): return "\(m) min"
    case (_, 0): return "\(h) hr"
    default: return "\(h) hr \(m) min"
    }
}

extension CallEntry {
    @MainActor var title: String { AppModel.shared.chat(chat)?.displayTitle ?? (group ? "Group call" : AppModel.shared.name(of: chat)) }
}

/// The Calls tab: call links, recent calls (all or missed), a call's info, the new
/// call page and the call link sheet.
struct CallsTab: View {
    @State private var missedOnly = false
    @State private var links: [CallLink] = []
    @State private var creating = false
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    var body: some View {
        let calls = model.callHistory.filter { !missedOnly || $0.direction == .missed }
        // NSH's quiet list: rows on the page itself, no separators; the link rows sit on
        // their own cards above it. The All/Missed switch stays the system segmented control.
        List {
            Group {
                Picker("Calls", selection: $missedOnly) {
                    Text("All").tag(false)
                    Text("Missed").tag(true)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 16)
                .padding(.top, 8)
                SBGroup {
                    Button { creating = true } label: {
                        HStack(spacing: 12) {
                            Glyph(.link, size: 20).foregroundStyle(sb.primary)
                                .frame(width: 40, height: 40).background(sb.accent, in: Circle())
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Create call link").sbFont(.body).foregroundStyle(sb.fg)
                                Text("Anyone with the link can join").sbFont(.small).foregroundStyle(sb.mutedFg)
                            }
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 16)
                        .frame(minHeight: 60)
                    }
                    .buttonStyle(RowPress())
                }
                .padding(.top, 12)
                if !links.isEmpty {
                    VStack(alignment: .leading, spacing: 0) {
                        SectionTitle("Call links")
                        SBGroup(inset: 68) {
                            ForEach(links, id: \.url) { link in
                                CallLinkRow(link: link) { await loadLinks() }
                            }
                        }
                    }
                }
                SectionTitle(missedOnly ? "Missed" : "Recent", inset: 16)
                if calls.isEmpty {
                    EmptyState(icon: missedOnly ? .phoneMissed : .calls,
                               title: missedOnly ? "No missed calls" : "No calls yet",
                               message: missedOnly ? "Calls you didn't answer show here." : "Start a call from a chat, or with New call.")
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 32)
                }
            }
            .listRowInsets(EdgeInsets())
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            ForEach(calls, id: \.id) { c in
                CallRow(call: c)
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .swipeActions {
                        Button(role: .destructive) {
                            Task { await model.run { try await $0.clearCallHistory(ids: [c.id]) } }
                        } label: { Label("Delete", systemImage: "trash") }
                    }
            }
            Footnote("Your call history is end-to-end encrypted and synced across your devices.")
                .padding(.horizontal, -16)
                .padding(.top, 8)
                .padding(.bottom, 24)
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(sb.bg)
        .environment(\.defaultMinListRowHeight, 0)
        .navigationTitle("Calls")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { Nav.shared.push(.newCall) } label: { Glyph(.plus, size: 22) }
                    .accessibilityLabel("New call")
            }
            if !model.callHistory.isEmpty {
                ToolbarItem(placement: .topBarLeading) {
                    Menu {
                        Button("Clear call history", role: .destructive) { confirmClear = true }
                    } label: { Glyph(.more, size: 22) }
                    .accessibilityLabel("More")
                }
            }
        }
        .confirmationDialog("Clear your call history?", isPresented: $confirmClear, titleVisibility: .visible) {
            Button("Clear call history", role: .destructive) {
                Task { if await model.run({ try await $0.clearCallHistory(ids: []) }) { toast("Call history cleared") } }
            }
        } message: {
            Text("Calls are removed from this device and your other devices.")
        }
        .sheet(isPresented: $creating, onDismiss: { Task { await loadLinks() } }) { CallLinkSheet() }
        .task { await loadLinks() }
        .refreshable { await loadLinks() }
    }

    @State private var confirmClear = false

    private func loadLinks() async {
        links = (try? await model.core?.callLinks()) ?? links
    }
}

/// One of the user's call links: tap to join it (as its admin), copy it, revoke it.
private struct CallLinkRow: View {
    let link: CallLink
    let changed: () async -> Void
    @State private var revoking = false
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 12) {
            Button { Task { await CallCenter.shared.join(link: link.url) } } label: {
                HStack(spacing: 12) {
                    Glyph(.link, size: 18).foregroundStyle(sb.onSecondary)
                        .frame(width: 40, height: 40).background(sb.secondary, in: Circle())
                    VStack(alignment: .leading, spacing: 2) {
                        Text(link.name).sbFont(.body).foregroundStyle(sb.fg).lineLimit(1)
                        Text(link.lobby ? "Admins admit people" : "Anyone with the link joins")
                            .sbFont(.small).foregroundStyle(sb.mutedFg).lineLimit(1)
                    }
                    Spacer(minLength: 0)
                }
            }
            .buttonStyle(.plain)
            IconButton(.copy, "Copy link to \(link.name)") { copyText(link.url, done: "Link copied") }
            IconButton(.trash, "Revoke \(link.name)") { revoking = true }
        }
        .padding(.leading, 16)
        .padding(.trailing, 8)
        .frame(minHeight: 60)
        .confirmationDialog("Revoke “\(link.name)”?", isPresented: $revoking, titleVisibility: .visible) {
            Button("Revoke", role: .destructive) {
                Task {
                    if await AppModel.shared.run({ try await $0.revokeCallLink(url: link.url) }) {
                        toast("Link revoked")
                        await changed()
                    }
                }
            }
        } message: {
            Text("Nobody can join with this link any more, and its call ends for everyone in it.")
        }
    }
}

/// One call in the list: who, which way, when, and a quick call back.
private struct CallRow: View {
    let call: CallEntry
    @Environment(\.sb) private var sb

    var body: some View {
        let d = callDirection(call)
        let chat = AppModel.shared.chat(call.chat)
        let when = Times.when(call.atMs)
        HStack(spacing: 0) {
            Button { Nav.shared.push(.callInfo(call.id)) } label: {
                HStack(spacing: 12) {
                    Avatar(name: call.title, id: call.chat, size: 48, photo: call.group ? nil : AppModel.shared.photo(of: call.chat), group: call.group)
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 8) {
                            Text(call.title).sbFont(.body, .medium).foregroundStyle(sb.fg).lineLimit(1)
                            if call.group { Tag(text: "Group") }
                        }
                        // One line: the glyph and word (red only for a missed call), then when
                        // and how long in tabular figures, 14 on an 18 line.
                        HStack(spacing: 4) {
                            HStack(spacing: 4) {
                                Glyph(d.icon, size: 14)
                                Text(callRowWord(call, d.word)).fontWeight(d.missed ? .medium : .regular)
                            }
                            .foregroundStyle(d.missed ? sb.destructive : sb.mutedFg)
                            Text(call.secs > 0 ? "· \(when) · \(callLength(call.secs))" : "· \(when)")
                                .monospacedDigit().foregroundStyle(sb.mutedFg).lineLimit(1)
                        }
                        .sbFont(.preview)
                        .lineSpacing(1)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.leading, 16)
                .padding(.trailing, 4)
                .padding(.vertical, 8)
                .frame(minHeight: 72)
            }
            .buttonStyle(RowPress())
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(call.title), \(callKindLine(call)), \(when)\(call.group ? ", group call" : "")")
            .accessibilityAddTraits(.isButton)
            if let chat, chat.canStartCall {
                IconButton(call.video ? .video : .phone, "\(call.video ? "Video call" : "Voice call") \(call.title)") {
                    CallCenter.shared.call(chat, video: call.video)
                }
                .padding(.trailing, 8)
            }
        }
    }
}

/// A call's info: who, the calls with them that day, call back.
struct CallInfoPage: View {
    let callId: Data
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        if let call = model.callHistory.first(where: { $0.id == callId }) {
            let day = Times.dayOf(call.atMs)
            let entries = model.callHistory.filter { $0.chat == call.chat && Times.dayOf($0.atMs) == day }
            let chat = model.chat(call.chat)
            SBPage {
                VStack(spacing: 8) {
                    Avatar(name: call.title, id: call.chat, size: 80, photo: call.group ? nil : model.photo(of: call.chat), group: call.group)
                    Text(call.title).sbFont(.heading, .semibold).multilineTextAlignment(.center)
                        .accessibilityAddTraits(.isHeader)
                    if call.group { Tag(text: "Group") }
                }
                .frame(maxWidth: .infinity)
                .padding(.top, 24)
                HStack(spacing: 8) {
                    if let chat, chat.canStartCall {
                        Button { CallCenter.shared.call(chat, video: false) } label: { Label { Text("Voice call") } icon: { Glyph(.phone, size: 18) } }
                            .buttonStyle(.sb(.secondary, .medium))
                        Button { CallCenter.shared.call(chat, video: true) } label: { Label { Text("Video call") } icon: { Glyph(.video, size: 18) } }
                            .buttonStyle(.sb(.secondary, .medium))
                    }
                    Button { if chat != nil { Nav.shared.open(chat: call.chat) } } label: { Label { Text("Message") } icon: { Glyph(.chats, size: 18) } }
                        .buttonStyle(.sb(.secondary, .medium))
                }
                .disabled(chat == nil)
                .padding(.horizontal, 16)
                .padding(.top, 16)
                SectionTitle(Times.day(call.atMs))
                SBGroup(inset: 58) {
                    ForEach(entries, id: \.id) { e in
                        let d = callDirection(e)
                        SBRow(title: callKindLine(e), subtitle: Times.clock(e.atMs), end: e.secs > 0 ? .value(callLength(e.secs)) : .none) {
                            Glyph(d.icon, size: 16)
                                .foregroundStyle(d.missed ? sb.destructive : sb.primary)
                                .frame(width: 30, height: 30)
                                .background(d.missed ? sb.p.warningBg.color : sb.accent, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        } trailing: { EmptyView() }
                    }
                }
                Footnote(call.group
                    ? "Group calls are end-to-end encrypted. Only the people in the call can hear or see them."
                    : "Calls are end-to-end encrypted. Only you and the people in the call can hear or see them.")
            }
            .navigationTitle("Call info")
            .navigationBarTitleDisplayMode(.inline)
        } else {
            EmptyState(icon: .calls, title: "Call removed", message: "This call is no longer in your history.")
                .navigationTitle("Call info")
        }
    }
}

/// The new call page: join a call link, make one, or call anyone you've chatted with.
struct NewCallPage: View {
    @State private var query = ""
    @State private var linkFound = false
    @State private var creating = false
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        let q = query.trimmingCharacters(in: .whitespaces)
        let people = model.chats.filter { $0.kind == .direct && !$0.blocked && !$0.request }
            .filter { q.isEmpty || $0.displayTitle.localizedCaseInsensitiveContains(q) }
        List {
            if linkFound {
                Button {
                    let url = q
                    Nav.shared.pop()
                    Task { await CallCenter.shared.join(link: url) }
                } label: { Label { Text("Join this call link").foregroundStyle(sb.fg) } icon: { Glyph(.video, size: 20) } }
            }
            Button { creating = true } label: { Label { Text("New call link").foregroundStyle(sb.fg) } icon: { Glyph(.link, size: 20) } }
            Section("People") {
                if people.isEmpty {
                    EmptyState(icon: .search, title: "No one found", message: "Check the spelling, or search by username.")
                        .frame(maxWidth: .infinity).listRowBackground(Color.clear)
                }
                ForEach(people, id: \.id) { p in
                    HStack(spacing: 12) {
                        Avatar(name: p.displayTitle, id: p.id, size: 40, photo: model.photo(of: p.id))
                        Text(p.displayTitle).foregroundStyle(sb.fg).lineLimit(1)
                        Spacer()
                        IconButton(.phone, "Voice call \(p.displayTitle)") { Nav.shared.pop(); CallCenter.shared.call(p, video: false) }
                        IconButton(.video, "Video call \(p.displayTitle)") { Nav.shared.pop(); CallCenter.shared.call(p, video: true) }
                    }
                }
            }
        }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search name or paste a call link")
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .navigationTitle("New call")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: q) {
            guard q.contains("://") || q.contains("#") else { linkFound = false; return }
            linkFound = ((try? await model.core?.describeCallLink(url: q)) ?? nil) != nil
        }
        .sheet(isPresented: $creating) { CallLinkSheet() }
    }
}

/// Create a call link: a name and the lobby, then copy it or join.
struct CallLinkSheet: View {
    @State private var name = ""
    @State private var lobby = true
    @State private var made: CallLink?
    @State private var working = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 16) {
                if let made {
                    Banner(tone: .secure, icon: .lock, text: "Anyone with this link can ask to join. Calls are end-to-end encrypted.")
                    VStack(alignment: .leading, spacing: 4) {
                        Text(made.name).sbFont(.body, .semibold).foregroundStyle(sb.fg)
                        Text(made.url).sbFont(.small).foregroundStyle(sb.link).lineLimit(1).textSelection(.enabled)
                    }
                    .padding(12)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(sb.secondary, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
                    HStack(spacing: 8) {
                        Button { copyText(made.url, done: "Link copied") } label: { Label { Text("Copy link") } icon: { Glyph(.copy, size: 18) } }
                            .buttonStyle(.sb(.secondary))
                        Button {
                            let url = made.url
                            dismiss()
                            Task { await CallCenter.shared.join(link: url) }
                        } label: { Label { Text("Join call") } icon: { Glyph(.video, size: 18) } }
                            .buttonStyle(.sb(.primary))
                    }
                    ShareLink(item: made.url) { Text("Share link").frame(maxWidth: .infinity) }
                        .buttonStyle(.sb(.ghost))
                } else {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Name").sbFont(.small, .medium).foregroundStyle(sb.fg)
                        SBField(placeholder: "Call name", text: $name, limit: 64)
                        Text("People see this name when they join.").sbFont(.small).foregroundStyle(sb.mutedFg)
                    }
                    SBGroup {
                        ToggleRow("Admins admit people", subtitle: "New people wait in a lobby until an admin lets them in.", isOn: $lobby)
                    }
                    .padding(.horizontal, -16)
                    Button(working ? "Creating…" : "Create link", action: create)
                        .buttonStyle(.sb(.primary))
                        .disabled(working)
                }
                Spacer()
            }
            .padding(16)
            .navigationTitle("Create call link")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button(made == nil ? "Cancel" : "Done") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
    }

    private func create() {
        let n = name.trimmingCharacters(in: .whitespaces)
        let title = n.isEmpty ? "Songbird call" : n
        let lobby = lobby
        working = true
        Task {
            defer { working = false }
            // The server registers the link; its root (the link itself) stays on this device.
            if let link = await AppModel.shared.ask({ try await $0.createCallLink(name: title, video: true, lobby: lobby) }) {
                UIAccessibility.post(notification: .announcement, argument: "Call link created")
                made = link
            }
        }
    }
}
