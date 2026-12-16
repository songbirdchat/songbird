import SongbirdCore
import SwiftUI

/// A limited or suspended account (PL-13, D-0131): a calm banner at the top of Chats and a page
/// that says what it means, what still works, and how to appeal. Never a dead end: receiving,
/// export, deletion and appeals always work. The standing is the server's, with the plan.
enum StandingCopy {
    static func headline(_ s: AccountStanding) -> String {
        switch s {
        case .good: "You can message, call and invite as usual."
        case .limited: "New conversations are slowed for a while. Your chats with contacts aren't affected."
        case .suspended: "Your account can't send messages or start calls. You can still read, export and appeal."
        }
    }

    static func meaning(_ s: AccountStanding) -> String {
        switch s {
        case .good: "If that ever changes, you'll see it at the top of Chats, with what it means and how to appeal. Limits come from how an account is used (reports and blocks), never from what it says."
        case .limited: "For about a week, you can start only a couple of new conversations an hour, and you can't make new group invite links. It lifts by itself if nothing new comes up."
        case .suspended: "A moderator suspended this account. You can't send messages, start calls or make links until it's lifted. You still receive messages, and you can export or delete your account."
        }
    }
}

/// The banner at the top of Chats; nothing while the account is in good standing.
struct StandingBanner: View {
    let standing: AccountStanding

    var body: some View {
        if standing != .good {
            Banner(
                tone: standing == .suspended ? .danger : .warning,
                icon: standing == .suspended ? .ban : .clock,
                text: StandingCopy.headline(standing),
                action: ("What this means", { Nav.shared.push(.settings(.standing)) })
            )
        }
    }
}

/// Account status (PL-13): the standing, what it means, and the appeal, sent as an end-to-end
/// encrypted support request that names the account so a moderator can review it.
struct StandingPage: View {
    @State private var model = AppModel.shared
    @State private var message = ""
    @State private var sending = false
    @State private var sent = false
    @Environment(\.sb) private var sb

    private var standing: AccountStanding { model.plan?.standing ?? .good }
    private var ready: Bool { message.trimmingCharacters(in: .whitespacesAndNewlines).count >= 10 && !sending && !sent }

    var body: some View {
        SBPage {
            SBCard {
                HStack(spacing: 12) {
                    IconTile(icon: standing == .good ? .shieldCheck : standing == .suspended ? .ban : .clock, danger: standing == .suspended)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(title).sbFont(.title, .semibold).foregroundStyle(sb.fg).accessibilityAddTraits(.isHeader)
                        Text(StandingCopy.headline(standing)).sbFont(.small).foregroundStyle(sb.mutedFg)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 0)
                }
                .accessibilityElement(children: .combine)
            }
            .padding(.top, 16)

            SectionTitle("What it means")
            Text(StandingCopy.meaning(standing))
                .sbFont(.body)
                .foregroundStyle(sb.fg)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 16)

            if standing != .good {
                Banner(tone: .info, icon: .shieldCheck, text: "Songbird can't read your messages. This decision came from how the account was used (reports and blocks from people you messaged), never from what you wrote.")
                    .padding(.horizontal, 16)
                    .padding(.top, 16)

                SectionTitle("Appeal")
                if sent {
                    Banner(tone: .success, icon: .check, text: "Appeal sent. A moderator will review it, and you'll find the reply in Help and feedback.")
                        .padding(.horizontal, 16)
                } else {
                    SBTextArea(placeholder: "Tell us why this is a mistake", text: $message, limit: 2000)
                        .padding(.horizontal, 16)
                    Footnote("Your appeal names your account so a moderator can review it. It's end-to-end encrypted to support.")
                    Button(sending ? "Sending…" : "Send appeal", action: send)
                        .buttonStyle(.sb(.primary, .large))
                        .disabled(!ready)
                        .padding(.horizontal, 16)
                        .padding(.top, 8)
                }
            }

            SectionTitle("Always available")
            SBGroup {
                SBRow("Request account info", icon: .download, subtitle: "What Songbird's servers hold about you, to export", end: .chevron) { SettingsIndex.push(.accountInfo) }
                SBRow("Account", icon: .user, subtitle: "Log out, or delete your account", end: .chevron) { SettingsIndex.push(.account) }
                SBRow("Help and feedback", icon: .helpCircle, end: .chevron) { SettingsIndex.push(.help) }
            }
        }
        .navigationTitle("Account status")
        .navigationBarTitleDisplayMode(.inline)
        .task { _ = try? await model.core?.refreshPlan() }
    }

    private var title: String {
        switch standing {
        case .good: "In good standing"
        case .limited: "Account limited"
        case .suspended: "Account suspended"
        }
    }

    /// Said only once the server has it (D-0184).
    private func send() {
        guard ready, let core = model.core else { return }
        sending = true
        let text = message.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            defer { sending = false }
            do {
                _ = try await core.openTicket(kind: .appeal, text: text, logs: nil, aboutAccount: true)
                sent = true
                toast("Appeal sent. A moderator will review it.")
            } catch {
                toast("Your appeal couldn't be sent. Check your connection and try again.")
            }
        }
    }
}
