import AVFoundation
import AVKit
import SongbirdCore
import SwiftUI

/// The feed a participant's tile shows: their screen first, else their camera.
@MainActor
func feed(of identity: String) -> FeedKey? {
    let video = CallVideo.shared
    let screen = FeedKey(identity: identity, screen: true)
    if video.live.contains(screen) { return screen }
    let camera = FeedKey(identity: identity, screen: false)
    return video.live.contains(camera) ? camera : nil
}

/// A 1:1 call with video (CL-5, CL-6): their picture big, their status over it, the user's own
/// picture in a corner.
struct DirectVideoStage: View {
    let call: CallInfo
    let status: String
    let ink: Color
    @State private var video = CallVideo.shared
    @Environment(\.sb) private var sb

    var body: some View {
        let them = call.participants.first
        ZStack(alignment: .bottomTrailing) {
            Group {
                if let them {
                    CallTile(person: .other(them), call: call, ink: ink, big: true)
                } else {
                    let title = CallCenter.title(call)
                    CallTile(person: .placeholder(title, call.peer ?? call.id), call: call, ink: ink, big: true)
                }
            }
            .overlay(alignment: .top) {
                Text(status)
                    .sbFont(.small).monospacedDigit()
                    .padding(.horizontal, 12).padding(.vertical, 4)
                    .background(sb.p.callBg.color.opacity(0.6), in: Capsule())
                    .padding(.top, 16)
            }
            .padding(8)
            SelfView(ink: ink)
                .padding(20)
        }
    }
}

/// The user's own picture in a corner, with flip camera.
struct SelfView: View {
    let ink: Color
    @State private var video = CallVideo.shared
    @Environment(\.sb) private var sb

    var body: some View {
        ZStack {
            sb.p.callBg.color
            if video.cameraOn {
                CameraPreview(camera: video.camera)
            } else {
                Glyph(.videoOff, size: 22).foregroundStyle(ink.opacity(0.7))
            }
        }
        .frame(width: 104, height: 150)
        .clipShape(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous).stroke(ink.opacity(0.3), lineWidth: 2))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(video.cameraOn ? "Your camera" : "Your camera is off")
        .overlay(alignment: .topTrailing) {
            if video.cameraOn {
                Button { video.flip() } label: {
                    Glyph(.flipCamera, size: 16)
                        .foregroundStyle(ink)
                        .frame(width: 36, height: 36)
                        .background(sb.p.callBg.color.opacity(0.55), in: Circle())
                }
                .buttonStyle(PressDim())
                .padding(4)
                .accessibilityLabel(video.front ? "Flip to back camera" : "Flip to front camera")
            }
        }
        .transition(.scale(scale: 0.9).combined(with: .opacity))
    }
}

/// A group or link call (GR calls, CL-6): a tile for everyone, the user's first, in a grid or
/// with one big (a raised hand first, else the first to join) over a strip of the rest.
struct GroupStage: View {
    let call: CallInfo
    let ink: Color
    @State private var video = CallVideo.shared

    private var speaker: CallParticipant? {
        call.participants.first(where: \.hand) ?? call.participants.first
    }

    var body: some View {
        if video.speakerView {
            VStack(spacing: 8) {
                if let big = speaker {
                    CallTile(person: .other(big), call: call, ink: ink, big: true)
                } else {
                    CallTile(person: .me, call: call, ink: ink, big: true)
                }
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        if speaker != nil {
                            CallTile(person: .me, call: call, ink: ink).frame(width: 132)
                        }
                        ForEach(call.participants.filter { $0.identity != speaker?.identity }, id: \.identity) { p in
                            CallTile(person: .other(p), call: call, ink: ink).frame(width: 132)
                        }
                    }
                    .frame(minWidth: UIScreen.main.bounds.width - 16)
                }
                .frame(height: 132)
            }
            .padding(8)
        } else {
            // Two to a row; a short last row is centred, not stretched (NSH's grid).
            let people: [CallTile.Person] = [.me] + call.participants.map { .other($0) }
            ScrollView {
                VStack(spacing: 8) {
                    ForEach(Array(stride(from: 0, to: people.count, by: 2)), id: \.self) { i in
                        HStack(spacing: 8) {
                            ForEach(i..<min(i + 2, people.count), id: \.self) { j in
                                CallTile(person: people[j], call: call, ink: ink)
                                    .aspectRatio(1, contentMode: .fit)
                                    .containerRelativeFrame(.horizontal) { w, _ in (w - 24) / 2 }
                                    .transition(.scale(scale: 0.96).combined(with: .opacity))
                            }
                        }
                        .frame(maxWidth: .infinity)
                    }
                }
                .padding(8)
                .animation(.easeOut(duration: 0.25), value: call.participants.map(\.identity))
            }
        }
    }
}

/// One person in the call: their picture or their avatar, their name, a muted mark and a raised
/// hand; a ring while they speak; "Can't decrypt" when their media can't be.
struct CallTile: View {
    enum Person {
        case me
        case other(CallParticipant)
        case placeholder(String, Data)
    }

    let person: Person
    let call: CallInfo
    let ink: Color
    var big = false
    @State private var video = CallVideo.shared
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    private var name: String {
        switch person {
        case .me: "You"
        case .other(let p): participantName(p)
        case .placeholder(let n, _): n
        }
    }

    private var muted: Bool {
        switch person {
        case .me: call.muted
        case .other(let p): p.muted
        case .placeholder: false
        }
    }

    private var hand: Bool {
        switch person {
        case .me: call.hand
        case .other(let p): p.hand
        case .placeholder: false
        }
    }

    private var decrypting: Bool {
        if case .other(let p) = person { return p.decrypting }
        return true
    }

    private var speaking: Bool {
        switch person {
        case .me: video.level > 8 && !call.muted
        case .other(let p): video.speaking.contains(p.identity)
        case .placeholder: false
        }
    }

    var body: some View {
        ZStack {
            sb.p.callForeground.color.opacity(0.08)
            picture
            if !decrypting {
                Color.black.opacity(0.55)
                VStack(spacing: 6) {
                    Glyph(.shield, size: 22)
                    Text("Can't decrypt").sbFont(.small, .semibold)
                }
                .foregroundStyle(ink)
            }
        }
        .overlay(alignment: .bottomLeading) {
            HStack(spacing: 4) {
                if muted { Glyph(.micOff, size: 12) }
                Text(name).sbFont(.caption, .semibold).lineLimit(1)
                if case .me = person, !muted {
                    MicLevelMeter(level: video.level, muted: false, height: 10, tint: ink)
                }
            }
            .foregroundStyle(ink)
            .padding(.horizontal, 8).padding(.vertical, 4)
            .background(.black.opacity(0.45), in: Capsule())
            .padding(8)
        }
        .overlay(alignment: .topLeading) {
            if hand {
                HStack(spacing: 4) {
                    Glyph(.hand, size: 12)
                    Text("Hand raised").sbFont(.caption, .semibold)
                }
                .foregroundStyle(.black)
                .padding(.horizontal, 8).padding(.vertical, 4)
                .background(sb.warning, in: Capsule())
                .padding(8)
                .transition(.scale.combined(with: .opacity))
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: sb.r.card, style: .continuous)
                .stroke(sb.accent, lineWidth: speaking ? 3 : 0)
        }
        .animation(.easeOut(duration: 0.15), value: speaking)
        .animation(.snappy(duration: 0.2), value: hand)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
    }

    @ViewBuilder private var picture: some View {
        switch person {
        case .me:
            if video.cameraOn {
                CameraPreview(camera: video.camera)
            } else {
                Avatar(name: model.profile.name, id: model.me ?? Data(), size: big ? 120 : 64, photo: model.myPhoto)
            }
        case .other(let p):
            if let key = feed(of: p.identity) {
                FeedSurface(key: key).background(Color.black)
            } else {
                Avatar(name: participantName(p), id: p.account ?? Data(p.identity.utf8), size: big ? 120 : 64,
                       photo: p.account.flatMap { model.photo(of: $0) })
            }
        case .placeholder(let n, let id):
            Avatar(name: n, id: id, size: big ? 120 : 64, photo: call.peer.flatMap { model.photo(of: $0) })
        }
    }

    private var label: String {
        var parts = [name]
        if case .other(let p) = person, let key = feed(of: p.identity) {
            parts.append(key.screen ? "sharing their screen" : "camera on")
        }
        if muted { parts.append("muted") }
        if hand { parts.append("hand raised") }
        if speaking { parts.append("speaking") }
        if !decrypting { parts.append("can't decrypt") }
        return parts.joined(separator: ", ")
    }
}

/// What goes on over the call (CL-8): this device's screen being shared, with Stop; raised
/// hands.
struct CallNotices: View {
    let call: CallInfo
    let ink: Color
    @State private var video = CallVideo.shared
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 8) {
            if video.sharing {
                HStack(spacing: 8) {
                    Glyph(.screenShare, size: 16)
                    Text("You are sharing your screen").sbFont(.small, .semibold)
                    Spacer(minLength: 8)
                    Button("Stop sharing") { video.stopSharing() }
                        .sbFont(.small, .semibold)
                        .padding(.horizontal, 12).padding(.vertical, 6)
                        .background(.white.opacity(0.2), in: Capsule())
                }
                .foregroundStyle(.white)
                .padding(.horizontal, 14).padding(.vertical, 10)
                .background(sb.accent, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                .transition(.move(edge: .top).combined(with: .opacity))
            }
            let hands = call.participants.filter(\.hand).map(participantName)
            if !hands.isEmpty {
                HStack(spacing: 8) {
                    Glyph(.hand, size: 14)
                    Text("\(hands.joined(separator: ", ")) raised a hand").sbFont(.small, .medium).lineLimit(2)
                    Spacer(minLength: 0)
                }
                .foregroundStyle(ink)
                .padding(.horizontal, 14).padding(.vertical, 8)
                .background(ink.opacity(0.12), in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                .transition(.opacity)
            }
        }
        .padding(.horizontal, 16)
        .animation(.snappy(duration: 0.25), value: video.sharing)
    }
}

/// More (CL-11): voice or video, verify, share, hand, view, participants, devices.
struct CallMoreSheet: View {
    let call: CallInfo
    let verify: () -> Void
    let people: () -> Void
    let devices: () -> Void
    @State private var video = CallVideo.shared
    @State private var model = AppModel.shared
    @State private var rows: CGFloat = 0
    @Environment(\.dismiss) private var dismiss

    private var canVideo: Bool { !(call.isGroup && !call.video) }
    private var many: Bool { call.isGroup || call.isLink }

    var body: some View {
        NavigationStack {
            SBPage {
                SBGroup {
                    if canVideo {
                        row(video.cameraOn ? .phone : .video, video.cameraOn ? "Switch to voice call" : "Switch to video call") {
                            video.setCamera(!video.cameraOn)
                        }
                    }
                    row(.shieldCheck, "Verify this call") { verify() }
                    if canVideo {
                        row(.screenShare, video.sharing ? "Stop sharing" : "Share screen") {
                            if video.sharing { video.stopSharing() } else { video.startSharing() }
                        }
                    }
                    if many {
                        row(.hand, call.hand ? "Lower hand" : "Raise hand") {
                            let raise = !call.hand
                            model.now { try $0.setHand(raised: raise) }
                            UIAccessibility.post(notification: .announcement, argument: raise ? "Hand raised" : "Hand lowered")
                        }
                        row(video.speakerView ? .grid : .speakerView, video.speakerView ? "Grid view" : "Speaker view") {
                            video.speakerView.toggle()
                        }
                        row(.users, "Participants") { people() }
                    }
                    row(.sliders, "Audio and video settings") { devices() }
                }
                .padding(.top, 8)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { rows = $0 }
            }
            .navigationTitle("More")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        // As tall as its rows (a 1:1 call has fewer than a group's), under the title bar.
        .presentationDetents(rows > 0 ? [.height(rows + 96)] : [.medium])
    }

    private func row(_ icon: Icon, _ title: String, _ action: @escaping () -> Void) -> some View {
        SBRow(title, icon: icon) {
            dismiss()
            action()
        }
    }
}

/// Audio and video (CL-12): the microphone, the camera, and where the sound plays.
struct CallDevicesSheet: View {
    @State private var video = CallVideo.shared
    @State private var inputs: [AVAudioSessionPortDescription] = []
    @State private var current: String?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            SBPage {
                HStack(alignment: .bottom) {
                    SectionTitle("Microphone")
                    Spacer(minLength: 0)
                    MicLevelMeter(level: video.level, muted: AppModel.shared.call?.muted ?? false, height: 16, tint: sb.primary)
                        .padding(.trailing, 32)
                        .padding(.bottom, 10)
                }
                SBGroup(inset: 16) {
                    if inputs.isEmpty {
                        SBRow("Devices appear once the call's audio is on.")
                    }
                    ForEach(inputs, id: \.uid) { port in
                        RadioRow(title: port.portName, selected: current == port.uid) {
                            do {
                                try AVAudioSession.sharedInstance().setPreferredInput(port)
                                current = port.uid
                            } catch {
                                toast("That device couldn't be used.")
                            }
                        }
                    }
                }
                SectionTitle("Camera")
                SBGroup(inset: 16) {
                    RadioRow(title: "Front camera", selected: video.front) { if !video.front { video.flip() } }
                    RadioRow(title: "Back camera", selected: !video.front) { if video.front { video.flip() } }
                }
                SectionTitle("Speakers")
                SBGroup(inset: 16) {
                    SBRow(title: "Where the sound plays", subtitle: nil, end: .none, danger: false, action: nil,
                          leading: { EmptyView() }, trailing: { RoutePicker().frame(width: 36, height: 36) })
                }
                Footnote("Songbird uses these only during calls.")
            }
            .navigationTitle("Audio and video")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .onAppear(perform: load)
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification)) { _ in load() }
    }

    private func load() {
        let s = AVAudioSession.sharedInstance()
        inputs = s.availableInputs ?? []
        current = s.currentRoute.inputs.first?.uid
    }
}

/// The system's picker of where audio plays (speaker, AirPods, a car).
private struct RoutePicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let v = AVRoutePickerView()
        v.prioritizesVideoDevices = false
        return v
    }

    func updateUIView(_ uiView: AVRoutePickerView, context: Context) {}
}

/// The microphone's level as five bars (CL-6), following what the room measures while you
/// speak; low and still when muted. Without motion when Reduce Motion is on.
struct MicLevelMeter: View {
    /// 0 to 100.
    let level: Int
    let muted: Bool
    var height: CGFloat = 16
    var tint: Color
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private static let peaks: [Double] = [0.9, 0.6, 1.0, 0.5, 0.8]

    var body: some View {
        let l = muted ? 0 : min(1, Double(max(0, level)) / 100)
        HStack(alignment: .bottom, spacing: height > 12 ? 3 : 2) {
            ForEach(Self.peaks.indices, id: \.self) { i in
                Capsule()
                    .fill(tint.opacity(muted ? 0.4 : 1))
                    .frame(width: height > 12 ? 4 : 3, height: height * min(1, max(0.2, 0.2 + 0.8 * l * Self.peaks[i])))
            }
        }
        .frame(height: height, alignment: .bottom)
        .animation(reduceMotion ? nil : .easeOut(duration: 0.12), value: l)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(muted ? "Microphone off" : "Microphone level \(Int((l * 100).rounded())) percent")
    }
}
