import SongbirdCore
import SwiftUI

/// This account's invites (PL-7, PL-8): its codes and whether each was used (never by whom: the
/// server keeps no list of who invited whom, D-0038, so the codes live on this phone), how many
/// more people it can invite, and the personal link.
@MainActor @Observable
final class Invites {
    static let shared = Invites()

    private(set) var codes: [InviteCodeInfo] = []
    /// Unused codes plus the codes the server would still make.
    private(set) var left: Int?
    private(set) var link: String?
    private(set) var failed = false

    var used: Int { codes.filter(\.used).count }

    /// Reads the codes (the core makes new ones up to the allowance, five unused at most), then
    /// what the server would still allow.
    func load() async {
        guard let core = AppModel.shared.core else { return }
        do {
            let found = try await core.inviteCodes()
            let allowance = try await core.inviteAllowance().allowance
            codes = found
            left = found.filter { !$0.used }.count + Int(allowance)
            failed = false
        } catch {
            failed = codes.isEmpty
        }
    }

    func loadLink() async {
        guard link == nil, let core = AppModel.shared.core else { return }
        link = try? await core.myInviteLink()
    }

    /// "4 left", for the Account row.
    var leftLine: String? { left.map { "\($0) left" } }
}

/// Invites (PL-7): how many more people you can invite and how many joined, the personal link,
/// then each code in monospace, used or not, with Copy and Share.
struct InvitesPage: View {
    @State private var invites = Invites.shared
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            SBCard {
                HStack(spacing: 12) {
                    IconTile(icon: .gift)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(leftTitle).sbFont(.title, .semibold).foregroundStyle(sb.fg).accessibilityAddTraits(.isHeader)
                        Text(joinedLine).sbFont(.small).foregroundStyle(sb.mutedFg)
                    }
                    Spacer(minLength: 0)
                }
                .accessibilityElement(children: .combine)
            }
            .padding(.top, 16)

            SectionTitle("Your invite link")
            SBGroup {
                SBRow("Invite with your link", icon: .link, subtitle: "When they join, a chat with you is waiting for them", end: .chevron) {
                    SettingsIndex.push(.inviteFriend)
                }
            }

            SectionTitle("Your invite codes")
            if invites.codes.isEmpty {
                if invites.failed {
                    EmptyState(icon: .alert, title: "Couldn't load your invite codes", message: "Check your connection and try again.") {
                        Button("Try again") { Task { await invites.load() } }.buttonStyle(.sb(.secondary, .medium))
                    }
                } else if invites.left == 0 {
                    Footnote("You have no invite codes right now.")
                } else {
                    ProgressView().frame(maxWidth: .infinity).padding(.vertical, 24)
                }
            } else {
                SBGroup {
                    ForEach(invites.codes, id: \.code) { CodeRow(code: $0) }
                }
            }
            Footnote("Songbird is invite-only while in beta, so we can grow carefully and keep it fast. You can see whether a code was used, but never who used it.")
        }
        .navigationTitle("Invites")
        .navigationBarTitleDisplayMode(.inline)
        .task { await invites.load() }
        .refreshable { await invites.load() }
    }

    private var leftTitle: String {
        switch invites.left {
        case nil: "Your invites"
        case 0?: "You've used all your invites"
        case 1?: "You can invite 1 more person"
        case let n?: "You can invite \(n) more people"
        }
    }

    private var joinedLine: String {
        guard invites.left != nil else { return invites.failed ? "Couldn't check your invites." : "Checking your invites…" }
        return switch invites.used {
        case 0: "Nobody has joined with your invites yet."
        case 1: "1 person joined with your invites."
        case let n: "\(n) people joined with your invites."
        }
    }
}

/// One code: monospace (0 and O, 1 and I stay apart), on two lines at a visible hyphen so it
/// reads as one code; whether it was used; Copy and Share while it isn't.
private struct CodeRow: View {
    let code: InviteCodeInfo
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 12) {
            IconTile(icon: code.used ? .check : .gift)
            VStack(alignment: .leading, spacing: 2) {
                Text(Self.twoLines(code.code))
                    .font(.system(.body, design: .monospaced))
                    .tracking(0.5)
                    .foregroundStyle(code.used ? sb.mutedFg : sb.fg)
                    .textSelection(.enabled)
                Text(code.used ? "Used" : "Not used yet").sbFont(.small).foregroundStyle(sb.mutedFg)
            }
            Spacer(minLength: 0)
            if !code.used {
                Button { copyText(code.code, done: "Invite code copied") } label: {
                    Glyph(.copy, size: 18).foregroundStyle(sb.mutedFg).frame(width: 44, height: 44)
                }
                .buttonStyle(PressDim())
                .accessibilityLabel("Copy \(code.code)")
                ShareLink(item: "Join me on Songbird, a private messenger. Use my invite code \(code.code) at https://songbird.chat/join") {
                    Glyph(.share, size: 18).foregroundStyle(sb.mutedFg).frame(width: 44, height: 44)
                }
                .accessibilityLabel("Share \(code.code)")
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .frame(minHeight: 56)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("\(code.code), \(code.used ? "used" : "not used yet")")
    }

    /// "K7P2-QX9M-AB3D-" over "EH4J-NR5S-TV6W".
    static func twoLines(_ code: String) -> String {
        let groups = code.split(separator: "-")
        let half = (groups.count + 1) / 2
        guard half < groups.count else { return code }
        return groups[..<half].joined(separator: "-") + "-\n" + groups[half...].joined(separator: "-")
    }
}

/// Invite a friend (PL-8): your avatar, the QR of your personal link, Copy and Share, and how
/// many invites are left. The link carries your card in its fragment, which no server sees; a
/// friend who joins with it finds a chat with you waiting, and uses an invite only then.
struct InviteFriendPage: View {
    @State private var model = AppModel.shared
    @State private var invites = Invites.shared
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            VStack(spacing: 16) {
                Avatar(name: model.profile.name, id: model.me ?? Data(), size: 64, photo: model.myPhoto)
                Text("Invite a friend").sbFont(.heading, .bold).foregroundStyle(sb.fg).accessibilityAddTraits(.isHeader)
                Text("When a friend joins with your link, a chat with you is waiting. It uses an invite only once they sign up.")
                    .sbFont(.body)
                    .foregroundStyle(sb.mutedFg)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 420)
                if let link = invites.link {
                    QRCode(link, size: 200)
                        .padding(12)
                        .background(.white, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                        .accessibilityLabel("QR code of your invite link")
                        .privacySensitive()
                    HStack(spacing: 8) {
                        Glyph(.link, size: 16).foregroundStyle(sb.mutedFg)
                        Text(link).sbFont(.small).lineLimit(1).truncationMode(.middle).foregroundStyle(sb.fg)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
                    .privacySensitive()
                    HStack(spacing: 12) {
                        Button { copySecret(link, done: "Link copied") } label: {
                            Label { Text("Copy link") } icon: { Glyph(.copy, size: 16) }
                        }
                        .buttonStyle(.sb(.secondary, .medium))
                        ShareLink(item: "Let's talk on Songbird, a private messenger: \(link)") {
                            Label { Text("Share…") } icon: { Glyph(.share, size: 16) }
                        }
                        .buttonStyle(.sb(.primary, .medium))
                    }
                } else {
                    ProgressView().frame(height: 224)
                }
                if let left = invites.left {
                    Text(left == 1 ? "1 invite left" : "\(left) invites left").sbFont(.small).foregroundStyle(sb.mutedFg)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 16)
            .padding(.top, 24)
        }
        .navigationTitle("Invite a friend")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            async let link: Void = invites.loadLink()
            async let counts: Void = invites.load()
            _ = await (link, counts)
        }
    }
}
