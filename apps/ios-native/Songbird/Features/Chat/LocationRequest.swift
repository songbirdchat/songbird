import CoreLocation
import SongbirdCore
import SwiftUI

// Location requests: someone asks a contact or a group where they are; each person
// asked answers in one tap with where they are now, their live location, or "Decline". The
// request and its answers are end-to-end encrypted messages like any other; nothing about it
// reaches the server but message timing.

/// A location request's card. The person who asked sees who answered and how; the person asked
/// sees "Share live location", "Send current location" and "Decline" until they answer (or the
/// day it stays open is over), then their answer.
struct LocationRequestCard: View {
    let m: MessageEntry
    let openUntilMs: UInt64
    let replies: [LocationReply]
    let ink: Color
    @State private var busy = false
    @State private var askingLive = false
    @State private var fix: CLLocation?
    @State private var liveMap: Focus?
    @Environment(\.sb) private var sb

    private struct Focus: Identifiable { let id: Data }

    private var model: AppModel { AppModel.shared }
    private var group: Bool { model.chats.first { $0.id == m.chat }.map { $0.kind != .direct } ?? false }
    private var mine: LocationReply? { replies.last { $0.who == model.me } }
    private var others: [LocationReply] { replies.filter { $0.who != model.me } }

    var body: some View {
        TimelineView(.periodic(from: .now, by: 60)) { _ in
            let open = openUntilMs > Times.nowMs
            VStack(alignment: .leading, spacing: 10) {
                HStack(alignment: .top, spacing: 10) {
                    Glyph(.mapPin, size: 18)
                        .foregroundStyle(sb.onPrimary)
                        .frame(width: 36, height: 36)
                        .background(sb.primary, in: Circle())
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Location request").sbFont(.small, .semibold).foregroundStyle(ink)
                        Text(question).sbFont(.caption).foregroundStyle(ink.opacity(0.75))
                    }
                }
                if !others.isEmpty || (m.mine && open) {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(others, id: \.who) { r in answerLine(r) }
                        if m.mine, others.isEmpty {
                            Text(group ? "No one has answered yet" : "Waiting for an answer")
                                .sbFont(.caption)
                                .foregroundStyle(ink.opacity(0.6))
                        }
                    }
                }
                if !m.mine {
                    if let mine {
                        Text(ownAnswer(mine.answer)).sbFont(.caption, .medium).foregroundStyle(ink.opacity(0.75))
                    } else if model.chat(m.chat)?.leftGroup == true {
                        Text("Read-only").sbFont(.caption).foregroundStyle(ink.opacity(0.6))
                    } else if open {
                        answerButtons
                    } else {
                        Text("This request has expired").sbFont(.caption).foregroundStyle(ink.opacity(0.6))
                    }
                } else if !open, others.isEmpty {
                    Text("No answer").sbFont(.caption).foregroundStyle(ink.opacity(0.6))
                }
            }
            .frame(width: 240, alignment: .leading)
        }
        .confirmationDialog("Share live location", isPresented: $askingLive, titleVisibility: .visible) {
            Button("For 15 minutes") { answerLive(900) }
            Button("For 1 hour") { answerLive(3_600) }
            Button("For 8 hours") { answerLive(28_800) }
        } message: {
            Text("Only people in this chat see where you are, end-to-end encrypted. Updates stop at the end, or when you stop them.")
        }
        .fullScreenCover(item: $liveMap) { f in
            LiveMapScreen(chatId: m.chat, focus: f.id, fallback: GeoPoint(lat: 48, lon: 12))
        }
    }

    private var question: String {
        if m.mine {
            return group ? "You asked where everyone is" : "You asked \(model.name(of: m.chat)) where they are"
        }
        return group ? "\(model.name(of: m.author)) asked where everyone is" : "\(model.name(of: m.author)) asked where you are"
    }

    private func ownAnswer(_ a: LocationAnswer) -> String {
        switch a {
        case .place: "You sent your location"
        case .live: "You shared your live location"
        case .declined: "You declined"
        }
    }

    @ViewBuilder private func answerLine(_ r: LocationReply) -> some View {
        let name = model.name(of: r.who)
        let text = switch r.answer {
        case .place: "\(name) sent their location"
        case .live: "\(name) shared their live location"
        case .declined: "\(name) declined"
        }
        let row = HStack(spacing: 8) {
            Avatar(name: name, id: r.who, size: 22, photo: model.photo(of: r.who))
            Text(text).sbFont(.caption).foregroundStyle(ink.opacity(r.answer == .declined ? 0.6 : 0.9)).lineLimit(2)
            Spacer(minLength: 0)
            if r.answer == .live {
                Glyph(.chevronRight, size: 14).foregroundStyle(ink.opacity(0.5))
            }
        }
        if r.answer == .live {
            Button { liveMap = Focus(id: r.who) } label: { row.contentShape(Rectangle()) }
                .buttonStyle(.plain)
                .accessibilityHint("Opens the live map")
        } else {
            row.accessibilityElement(children: .combine)
        }
    }

    private var answerButtons: some View {
        VStack(spacing: 6) {
            Button {
                Task { if await locate() { askingLive = true } }
            } label: {
                Text("Share live location").frame(maxWidth: .infinity)
            }
            .buttonStyle(.sb(.primary, .small))
            Button {
                Task { if await locate(), let fix { await answerOnce(fix) } }
            } label: {
                Text("Send current location").frame(maxWidth: .infinity)
            }
            .buttonStyle(.sb(.secondary, .small))
            Button("Decline") { Task { await decline() } }
                .buttonStyle(.sb(.ghost, .small))
                .frame(maxWidth: .infinity)
        }
        .disabled(busy)
        .opacity(busy ? 0.5 : 1)
        .overlay { if busy { ProgressView() } }
    }

    // MARK: Work

    /// One fix for the answer; the system asks permission the first time.
    private func locate() async -> Bool {
        busy = true
        defer { busy = false }
        switch await LocationFinder(accuracy: kCLLocationAccuracyNearestTenMeters).locate() {
        case .found(let lat, let lon, let accuracy):
            fix = CLLocation(coordinate: CLLocationCoordinate2D(latitude: lat, longitude: lon), altitude: 0,
                             horizontalAccuracy: accuracy, verticalAccuracy: -1, timestamp: Date())
            return true
        case .denied:
            toast("Songbird isn't allowed to use your location.", action: "Settings") {
                if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
            }
        default:
            toast("Your location isn't available right now. Try again.")
        }
        return false
    }

    private func answerOnce(_ fix: CLLocation) async {
        busy = true
        defer { busy = false }
        let (chat, author, id) = (m.chat, m.author, m.id)
        let at = fix.coordinate
        let name = (try? await model.core?.describePlace(lat: at.latitude, lon: at.longitude)) ?? ""
        _ = await model.run {
            _ = try await $0.answerLocationRequest(
                chat: chat, author: author, id: id, lat: at.latitude, lon: at.longitude,
                accuracyM: LiveLocationService.metres(fix.horizontalAccuracy), seconds: 0,
                name: name.isEmpty ? String(format: "%.5f, %.5f", at.latitude, at.longitude) : name
            )
        }
    }

    private func answerLive(_ seconds: UInt32) {
        guard let fix else { return }
        let (chat, author, id) = (m.chat, m.author, m.id)
        Task {
            busy = true
            defer { busy = false }
            if await LiveLocationService.shared.answer(chat: chat, author: author, request: id, at: fix, seconds: seconds) == false {
                toast("Live location couldn't start. Try again.")
            }
        }
    }

    private func decline() async {
        busy = true
        defer { busy = false }
        let (chat, author, id) = (m.chat, m.author, m.id)
        _ = await model.run { try await $0.declineLocationRequest(chat: chat, author: author, id: id) }
    }
}
