import SongbirdCore
import SwiftUI

/// The verification code's 64 symbols (CL-4): easy to tell apart and to say aloud, with names
/// for screen readers. The NSH app's, in its order: both sides draw the same four.
enum CallCode {
    static let symbols: [(emoji: String, name: String)] = [
        ("🐶", "Dog"),
        ("🐱", "Cat"),
        ("🦁", "Lion"),
        ("🐴", "Horse"),
        ("🦄", "Unicorn"),
        ("🐷", "Pig"),
        ("🐘", "Elephant"),
        ("🐰", "Rabbit"),
        ("🐼", "Panda"),
        ("🐓", "Rooster"),
        ("🐧", "Penguin"),
        ("🐢", "Turtle"),
        ("🐟", "Fish"),
        ("🐙", "Octopus"),
        ("🦋", "Butterfly"),
        ("🌷", "Tulip"),
        ("🌳", "Tree"),
        ("🌵", "Cactus"),
        ("🍄", "Mushroom"),
        ("🌏", "Globe"),
        ("🌙", "Moon"),
        ("☁️", "Cloud"),
        ("🔥", "Fire"),
        ("🍌", "Banana"),
        ("🍎", "Apple"),
        ("🍓", "Strawberry"),
        ("🌽", "Corn"),
        ("🍕", "Pizza"),
        ("🎂", "Cake"),
        ("❤️", "Heart"),
        ("😀", "Smiley"),
        ("🤖", "Robot"),
        ("🎩", "Hat"),
        ("👓", "Glasses"),
        ("🔧", "Spanner"),
        ("🎅", "Santa"),
        ("👍", "Thumbs up"),
        ("☂️", "Umbrella"),
        ("⌛", "Hourglass"),
        ("⏰", "Clock"),
        ("🎁", "Gift"),
        ("💡", "Light bulb"),
        ("📕", "Book"),
        ("✏️", "Pencil"),
        ("📎", "Paperclip"),
        ("✂️", "Scissors"),
        ("🔒", "Lock"),
        ("🔑", "Key"),
        ("🔨", "Hammer"),
        ("☎️", "Telephone"),
        ("🏁", "Flag"),
        ("🚂", "Train"),
        ("🚲", "Bicycle"),
        ("✈️", "Aeroplane"),
        ("🚀", "Rocket"),
        ("🏆", "Trophy"),
        ("⚽", "Football"),
        ("🎸", "Guitar"),
        ("🎺", "Trumpet"),
        ("🔔", "Bell"),
        ("⚓", "Anchor"),
        ("🎧", "Headphones"),
        ("📁", "Folder"),
        ("📌", "Pin"),
    ]

    /// The four symbols of a code (four 6-bit values).
    static func symbols(_ code: Data) -> [(emoji: String, name: String)] {
        code.prefix(4).map { symbols[Int($0) & 63] }
    }
}

extension CallInfo {
    var isGroup: Bool { group != nil }
    var isLink: Bool { link != nil }
    var live: Bool { if case .ended = stage { return false } else { return true } }
}

/// What the call screen says under the name (CL-2).
@MainActor
func callStatus(_ call: CallInfo, connectedAt: Date?, now: Date) -> String {
    switch call.stage {
    case .calling: return "Calling…"
    case .ringing: return "Ringing…"
    case .incoming: return call.video ? "Songbird video call" : "Songbird audio call"
    case .lobby: return "Waiting for an admin to let you in"
    case .connecting: return "Connecting…"
    case .connected:
        if call.reconnecting { return "Reconnecting…" }
        guard let at = connectedAt else { return "Connecting…" }
        return Times.duration(UInt64(max(0, now.timeIntervalSince(at))))
    case .ended(let reason):
        return callEndedLine(reason, secs: CallCenter.shared.lastLength)
    }
}

func callEndedLine(_ reason: CallEnd, secs: UInt32) -> String {
    switch reason {
    case .hangup: secs > 0 ? "Call ended · \(Times.duration(UInt64(secs)))" : "Call ended"
    case .declined, .theyDeclined: "Call declined"
    case .missed: "Missed call"
    case .answeredElsewhere: "Answered on your phone"
    case .busy: "On another call"
    case .noAnswer: "No answer"
    case .failed: secs > 0 ? "Call lost · \(Times.duration(UInt64(secs)))" : "Call couldn't connect"
    case .notAdmitted: "You weren't let in"
    case .removed: "You were removed from the call"
    }
}

/// The call over the whole app (SH-2's call layer): full screen, or folded into a bar.
struct CallLayer: View {
    @State private var model = AppModel.shared
    @State private var center = CallCenter.shared
    /// An ended call stays a moment, so its last words can be read.
    @State private var lingering: Data?

    var body: some View {
        ZStack(alignment: .top) {
            if let call = model.call, call.live || lingering == call.id {
                if center.minimised && call.live {
                    CallBar(call: call)
                        .transition(.move(edge: .top).combined(with: .opacity))
                } else {
                    CallScreen(call: call)
                        .transition(.opacity.combined(with: .scale(scale: 0.98)))
                }
            }
            if center.permission != nil {
                MicPermissionScreen()
                    .transition(.opacity)
            }
        }
        // Pinned to the top as NSH's phone bar is; empty space here takes no touches.
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .animation(.snappy(duration: 0.25), value: center.minimised)
        .animation(.easeOut(duration: 0.25), value: model.call?.live)
        .onChange(of: model.call?.live) { was, now in
            guard was == true, now == false, let id = model.call?.id else { return }
            lingering = id
            Task {
                try? await Task.sleep(for: .seconds(2))
                if lingering == id { lingering = nil }
            }
        }
    }
}

/// The Permission phase (CL-1): the microphone is off for Songbird, so the call waits here
/// until it's allowed in Settings, instead of failing with a toast.
struct MicPermissionScreen: View {
    @State private var center = CallCenter.shared
    @State private var stillOff = false
    @Environment(\.sb) private var sb

    var body: some View {
        ZStack {
            sb.overlay.ignoresSafeArea()
            VStack(alignment: .leading, spacing: 16) {
                Glyph(.mic, size: 26)
                    .foregroundStyle(sb.primary)
                    .frame(width: 56, height: 56)
                    .background(sb.accent, in: Circle())
                    .accessibilityHidden(true)
                Text("Songbird needs your microphone for calls")
                    .sbFont(.heading, .semibold)
                    .foregroundStyle(sb.fg)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.isHeader)
                Text("Songbird uses the microphone only while you're in a call, and calls are end-to-end encrypted.")
                    .sbFont(.body)
                    .foregroundStyle(sb.mutedFg)
                    .fixedSize(horizontal: false, vertical: true)
                Banner(tone: stillOff ? .warning : .info, icon: .helpCircle, text: "Microphone access is off. Open Settings, allow Songbird to use the microphone, then tap Continue.")
                VStack(spacing: 8) {
                    Button("Continue", action: retry)
                        .buttonStyle(.sb(.primary))
                    Button("Open Settings") {
                        if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                    }
                    .buttonStyle(.sb(.secondary))
                    Button("Not now") { center.dismissPermission() }
                        .buttonStyle(.sb(.ghost))
                }
            }
            .padding(24)
            .frame(maxWidth: 420)
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.sheet, style: .continuous))
            .padding(.horizontal, 20)
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Microphone access")
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in
            stillOff = false
        }
    }

    private func retry() {
        Task {
            if await !center.retryPermission() {
                stillOff = true
                UIAccessibility.post(notification: .announcement, argument: "Microphone access is still off")
            }
        }
    }
}

/// The folded call: who, how long, back to the call.
struct CallBar: View {
    let call: CallInfo
    @State private var center = CallCenter.shared
    @Environment(\.sb) private var sb

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { ctx in
            Button { center.minimised = false } label: {
                HStack(spacing: 8) {
                    Glyph(call.video ? .video : .phone, size: 16)
                    Text(CallCenter.title(call)).sbFont(.small, .semibold).lineLimit(1)
                    Text("·")
                    Text(callStatus(call, connectedAt: center.connectedAt, now: ctx.date)).sbFont(.small).monospacedDigit().lineLimit(1)
                    Spacer(minLength: 4)
                    Text("Return to call").sbFont(.caption, .medium).opacity(0.85)
                }
                .foregroundStyle(.white)
                .padding(.horizontal, 16)
                .frame(height: 40)
                .frame(maxWidth: .infinity)
                .background(sb.p.callAccept.color, in: Capsule())
                .padding(.horizontal, 12)
            }
            .buttonStyle(PressDim())
            .accessibilityLabel("Return to call with \(CallCenter.title(call))")
        }
    }
}

/// The call, full screen (CL-2, CL-3, CL-4, CL-6, GR calls): who, where it is, the code, the
/// controls; ringing here, Decline and Answer.
struct CallScreen: View {
    let call: CallInfo
    @State private var center = CallCenter.shared
    @State private var model = AppModel.shared
    @State private var video = CallVideo.shared
    @State private var verifying = false
    @State private var showingPeople = false
    @State private var showingMore = false
    @State private var showingDevices = false
    @Environment(\.sb) private var sb

    private var ink: Color { sb.p.callForeground.color }
    private var many: Bool { call.isGroup || call.isLink }
    /// A 1:1 call shows pictures once connected with either camera on.
    private var directVideo: Bool {
        guard call.stage == .connected, !many else { return false }
        return video.cameraOn || call.participants.first.map { feed(of: $0.identity) != nil } ?? false
    }

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { ctx in
            VStack(spacing: 0) {
                top
                CallNotices(call: call, ink: ink).padding(.bottom, 8)
                if many && call.stage == .connected {
                    GroupStage(call: call, ink: ink)
                } else if directVideo {
                    DirectVideoStage(call: call, status: callStatus(call, connectedAt: center.connectedAt, now: ctx.date), ink: ink)
                } else {
                    Spacer(minLength: 24)
                    who(now: ctx.date)
                    Spacer(minLength: 24)
                }
                if let link = call.link, link.admin, !link.waiting.isEmpty {
                    LobbyRequests(guests: link.waiting, ink: ink).padding(.horizontal, 16).padding(.bottom, 16)
                }
                controls
                    .padding(.top, 16)
                    .padding(.bottom, 24)
            }
            .foregroundStyle(ink)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(sb.p.callBg.color.ignoresSafeArea())
            .animation(.easeOut(duration: 0.25), value: directVideo)
        }
        .sheet(isPresented: $verifying) { VerifyCallSheet(call: call) }
        .sheet(isPresented: $showingPeople) { CallPeopleSheet(call: call) }
        .sheet(isPresented: $showingDevices) { CallDevicesSheet() }
        .sheet(isPresented: $showingMore) {
            CallMoreSheet(call: call, verify: { present { verifying = true } }, people: { present { showingPeople = true } }, devices: { present { showingDevices = true } })
        }
        .preferredColorScheme(.dark)
    }

    /// Opens another sheet once More has gone.
    private func present(_ open: @escaping () -> Void) {
        Task {
            try? await Task.sleep(for: .milliseconds(450))
            open()
        }
    }

    private var top: some View {
        HStack {
            if call.live && call.stage != .incoming {
                Button { center.minimised = true } label: {
                    Glyph(.minimize, size: 20).frame(width: 44, height: 44)
                }
                .accessibilityLabel("Minimise")
            } else {
                Color.clear.frame(width: 44, height: 44)
            }
            Spacer()
            Button { verifying = true } label: {
                HStack(spacing: 4) {
                    Glyph(.lock, size: 13)
                    Text(call.code != nil ? "End-to-end encrypted. Verify this call" : "End-to-end encrypted")
                        .sbFont(.caption, .medium)
                }
                .opacity(0.75)
            }
            Spacer()
            if call.isGroup || call.isLink, call.live, call.stage != .incoming {
                Button { showingPeople = true } label: {
                    Glyph(.users, size: 20).frame(width: 44, height: 44)
                }
                .accessibilityLabel("Participants, \(call.participants.count + 1)")
            } else {
                Color.clear.frame(width: 44, height: 44)
            }
        }
        .padding(.horizontal, 8)
    }

    private func who(now: Date) -> some View {
        let title = CallCenter.title(call)
        let photo = call.peer.flatMap { model.photo(of: $0) }
        return VStack(spacing: 12) {
            Avatar(name: title, id: call.group ?? call.peer ?? call.id, size: 120, photo: photo, group: call.isGroup)
                .overlay {
                    if call.stage == .incoming || call.stage == .ringing || call.stage == .calling {
                        Circle().stroke(ink.opacity(0.25), lineWidth: 2).scaleEffect(1.12)
                    }
                }
            Text(title).sbFont(.title, .semibold).multilineTextAlignment(.center).lineLimit(2)
                .accessibilityAddTraits(.isHeader)
            if call.isGroup && call.stage == .incoming {
                Text("Group call").sbFont(.small).opacity(0.75)
            }
            Text(callStatus(call, connectedAt: center.connectedAt, now: now))
                .sbFont(.body)
                .monospacedDigit()
                .opacity(0.8)
                .multilineTextAlignment(.center)
            if call.lowData && call.stage == .connected {
                Label("Using less data", systemImage: "arrow.down.circle")
                    .sbFont(.caption)
                    .opacity(0.75)
            }
            if call.stage == .lobby {
                Text("An admin of this call link lets people in. You'll join as soon as they do.")
                    .sbFont(.small).opacity(0.7).multilineTextAlignment(.center).padding(.horizontal, 32)
            }
            if (call.isGroup || call.isLink) && call.stage == .connected {
                ParticipantStrip(call: call, ink: ink).padding(.top, 8)
            }
        }
        .padding(.horizontal, 24)
    }

    @ViewBuilder private var controls: some View {
        switch call.stage {
        case .incoming:
            HStack(spacing: 72) {
                RoundAction(icon: .phoneOff, label: "Decline", fill: sb.p.callDecline.color, ink: .white) { center.end() }
                RoundAction(icon: .phone, label: "Answer", fill: sb.p.callAccept.color, ink: .white) { center.answer() }
            }
        case .ended:
            EmptyView()
        default:
            // Phones (CL-7): Speaker, Camera, Mute, More, End. A group voice call is audio-only.
            let canVideo = !(call.isGroup && !call.video)
            HStack(spacing: 12) {
                RoundAction(icon: .speaker, label: "Speaker", fill: center.speaker ? ink : ink.opacity(0.14), ink: center.speaker ? sb.p.callBg.color : ink, small: true) {
                    center.toggleSpeaker()
                }
                .accessibilityAddTraits(center.speaker ? .isSelected : [])
                if canVideo {
                    RoundAction(icon: video.cameraOn ? .video : .videoOff, label: "Camera", fill: video.cameraOn ? ink : ink.opacity(0.14), ink: video.cameraOn ? sb.p.callBg.color : ink, small: true) {
                        video.setCamera(!video.cameraOn)
                    }
                    .accessibilityLabel(video.cameraOn ? "Turn camera off" : "Turn camera on")
                }
                RoundAction(icon: call.muted ? .micOff : .mic, label: call.muted ? "Unmute" : "Mute", fill: call.muted ? ink : ink.opacity(0.14), ink: call.muted ? sb.p.callBg.color : ink, small: true) {
                    center.setMuted(!call.muted)
                }
                RoundAction(icon: .moreHorizontal, label: "More", fill: ink.opacity(0.14), ink: ink, small: true) {
                    showingMore = true
                }
                RoundAction(icon: .phoneOff, label: "End", fill: sb.p.callDecline.color, ink: .white, small: true) { center.end() }
                    .accessibilityLabel("End call")
            }
        }
    }
}

/// A round call button with its word under it.
struct RoundAction: View {
    let icon: Icon
    let label: String
    let fill: Color
    let ink: Color
    var small = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 8) {
                Glyph(icon, size: small ? 24 : 30)
                    .foregroundStyle(ink)
                    .frame(width: small ? 64 : 76, height: small ? 64 : 76)
                    .background(fill, in: Circle())
                Text(label).sbFont(.caption, .medium).lineLimit(1).fixedSize()
            }
        }
        .buttonStyle(PressDim())
        .accessibilityLabel(label)
    }
}

/// Who is in a group or link call, small, under the name.
struct ParticipantStrip: View {
    let call: CallInfo
    let ink: Color

    var body: some View {
        HStack(spacing: -8) {
            ForEach(Array(call.participants.prefix(5).enumerated()), id: \.offset) { _, p in
                Avatar(name: participantName(p), id: p.account ?? Data(p.identity.utf8), size: 32, photo: p.account.flatMap { AppModel.shared.photo(of: $0) })
                    .overlay(Circle().stroke(ink.opacity(0.3), lineWidth: 1))
            }
            if call.participants.count > 5 {
                Text("+\(call.participants.count - 5)").sbFont(.caption, .semibold)
                    .frame(width: 32, height: 32).background(ink.opacity(0.2), in: Circle())
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(call.participants.count == 1 ? "1 other person in the call" : "\(call.participants.count) other people in the call")
    }
}

/// A participant's name: a contact's or chat's name for a known account, else the name their
/// card gives (unverified), else "Someone".
@MainActor
func participantName(_ p: CallParticipant) -> String {
    let model = AppModel.shared
    if let a = p.account {
        if let chat = model.chat(a) { return chat.displayTitle }
        if let person = model.people[a], !person.name.isEmpty { return person.name }
    }
    if let name = p.name, !name.isEmpty { return name }
    return "Someone"
}

/// A call link's admin: who asks to join, admit or deny.
struct LobbyRequests: View {
    let guests: [LobbyGuest]
    let ink: Color

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Asked to join").sbFont(.small, .semibold).opacity(0.8)
            ForEach(guests, id: \.handle) { g in
                let name = g.name.isEmpty ? "Someone" : g.name
                HStack(spacing: 10) {
                    Avatar(name: name, id: g.account, size: 32)
                    Text(name).sbFont(.body).lineLimit(1)
                    Spacer()
                    Button("Deny") { Task { await AppModel.shared.run { try await $0.admit(handle: g.handle, letIn: false) } } }
                        .buttonStyle(.sb(.ghost, .small, fill: false))
                        .accessibilityLabel("Deny \(name)")
                    Button("Admit") { Task { await AppModel.shared.run { try await $0.admit(handle: g.handle, letIn: true) } } }
                        .buttonStyle(.sb(.primary, .small, fill: false))
                        .accessibilityLabel("Admit \(name)")
                }
            }
        }
        .padding(12)
        .background(ink.opacity(0.1), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
    }
}

/// Verify this call (CL-4): the four symbols both sides see, read aloud.
struct VerifyCallSheet: View {
    let call: CallInfo
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            VStack(spacing: 20) {
                if call.isLink {
                    Text("A link call has no shared code: each person sends their own key to each other device in a secure session. People who aren't your contacts show as unverified; compare safety numbers with them in a chat to be sure who they are.")
                        .sbFont(.body).foregroundStyle(sb.fg)
                } else if let code = call.code {
                    let symbols = CallCode.symbols(code)
                    Text(call.isGroup ? "Compare these with the others in the call. If they match, your call is end-to-end encrypted." : "Compare these with \(firstWord(CallCenter.title(call))). If they match, your call is end-to-end encrypted.")
                        .sbFont(.body).foregroundStyle(sb.fg).multilineTextAlignment(.center)
                    HStack(spacing: 16) {
                        ForEach(Array(symbols.enumerated()), id: \.offset) { _, s in
                            VStack(spacing: 6) {
                                Text(s.emoji).font(.system(size: 44))
                                Text(s.name).sbFont(.caption).foregroundStyle(sb.mutedFg)
                            }
                            .frame(minWidth: 64)
                        }
                    }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("Code: \(symbols.map(\.name).joined(separator: ", "))")
                    Text("The code is new for every call. Read it aloud to each other. If it doesn't match, end the call and call again.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                } else {
                    Text("The code appears once the call connects.").sbFont(.body).foregroundStyle(sb.mutedFg)
                }
                Spacer()
            }
            .padding(24)
            .navigationTitle("Verify this call")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .presentationDetents([.medium])
    }
}

/// Who is in the call (GR calls, CL-6): muted, hand raised, media that can't be decrypted.
struct CallPeopleSheet: View {
    let call: CallInfo
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            List {
                if let link = call.link, link.admin, !link.waiting.isEmpty {
                    Section("Waiting to join") {
                        ForEach(link.waiting, id: \.handle) { g in
                            let name = g.name.isEmpty ? "Someone" : g.name
                            HStack {
                                Avatar(name: name, id: g.account, size: 36)
                                Text(name)
                                Spacer()
                                Button("Deny") { Task { await AppModel.shared.run { try await $0.admit(handle: g.handle, letIn: false) } } }
                                    .buttonStyle(.borderless)
                                Button("Admit") { Task { await AppModel.shared.run { try await $0.admit(handle: g.handle, letIn: true) } } }
                                    .buttonStyle(.borderless).fontWeight(.semibold)
                            }
                        }
                    }
                }
                Section("In this call") {
                    HStack(spacing: 12) {
                        Avatar(name: AppModel.shared.profile.name, id: AppModel.shared.me ?? Data(), size: 36, photo: AppModel.shared.myPhoto)
                        Text("You").foregroundStyle(sb.fg)
                        Spacer()
                        if call.hand { Glyph(.hand, size: 16).foregroundStyle(sb.warning).accessibilityLabel("Hand raised") }
                        if call.muted { Glyph(.micOff, size: 16).foregroundStyle(sb.mutedFg).accessibilityLabel("Muted") }
                    }
                    ForEach(call.participants, id: \.identity) { p in
                        HStack(spacing: 12) {
                            Avatar(name: participantName(p), id: p.account ?? Data(p.identity.utf8), size: 36, photo: p.account.flatMap { AppModel.shared.photo(of: $0) })
                            VStack(alignment: .leading, spacing: 2) {
                                Text(participantName(p)).foregroundStyle(sb.fg)
                                if !p.decrypting {
                                    Text("Can't decrypt").font(.footnote).foregroundStyle(sb.destructive)
                                } else if p.account.map({ AppModel.shared.chat($0) == nil }) ?? true, call.isLink {
                                    Text("Unverified").font(.footnote).foregroundStyle(sb.mutedFg)
                                }
                            }
                            Spacer()
                            if p.hand { Glyph(.hand, size: 16).foregroundStyle(sb.warning).accessibilityLabel("Hand raised") }
                            if p.muted { Glyph(.micOff, size: 16).foregroundStyle(sb.mutedFg).accessibilityLabel("Muted") }
                        }
                    }
                }
            }
            .navigationTitle("Participants")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
    }
}
