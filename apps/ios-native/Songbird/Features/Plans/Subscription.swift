import SongbirdCore
import StoreKit
import SwiftUI

/// What each plan adds, exactly. Prices are the App Store's, never these.
enum PlanCatalog {
    struct Entry {
        let name: String
        let tagline: String
        let includes: [String]
    }

    static let free = Entry(name: "Free", tagline: "Everything you need to talk privately", includes: [
        "Unlimited messages, calls and groups", "Up to 5 linked devices", "Files up to 2 GB", "Every security and privacy feature",
    ])
    static let plus = Entry(name: "Plus", tagline: "A little extra, and it keeps Songbird independent", includes: [
        "Up to 10 linked devices", "Files up to 4 GB", "App icons", "Chat themes", "Priority support",
    ])
    static let family = Entry(name: "Family", tagline: "Plus for up to 6 people", includes: [
        "Everything in Plus, for up to 6 people", "Each person keeps their own private account", "Manage who is in the family",
    ])

    static func entry(_ plan: PlanKind) -> Entry { plan == .plus ? plus : family }

    /// Never sold: what every account has.
    static let alwaysFree = [
        "End\u{2011}to\u{2011}end encryption for every message and call",
        "Safety numbers and verification",
        "Disappearing messages and app lock",
        "Encrypted backups",
        "Every privacy setting",
    ]

    /// "17 December 2026" for a UTC day number.
    static func date(day: UInt32) -> String {
        date(Date(timeIntervalSince1970: TimeInterval(day) * 86_400))
    }

    static func date(_ d: Date) -> String {
        let f = DateFormatter()
        f.dateStyle = .long
        f.timeStyle = .none
        f.timeZone = TimeZone(identifier: "UTC")
        return f.string(from: d)
    }
}

/// The server's testing floor: while it holds, every account is on Plus until a day,
/// and nothing is offered for sale. It ends by itself when the server clears it.
@MainActor enum TestingFloor {
    /// Its last UTC day, while it holds (and the plan is Plus).
    static var until: UInt32? {
        guard let p = AppModel.shared.plan, p.tier == .plus else { return nil }
        return p.testingUntil
    }

    static var on: Bool { until != nil }

    static let line = "Plus is free while Songbird is in testing"

    /// "until 14 January 2027", in this person's language, for the UTC day.
    static var untilLine: String? { until.map { "until \(PlanCatalog.date(day: $0))" } }

    /// The end is a week or less away: the one-time notice is due, unless it was dismissed.
    static var endingSoon: Bool {
        guard let until else { return false }
        let today = UInt32(Date().timeIntervalSince1970 / 86_400)
        return until >= today && until - today <= 7
    }

    /// The notice's key on this device: one per end date, so a new date notices again.
    static var noticeKey: String { "testing.endNotice.\(until ?? 0)" }
}

/// The testing floor in a quiet card: Plus is free, until when.
struct TestingFloorNote: View {
    @Environment(\.sb) private var sb

    var body: some View {
        if let until = TestingFloor.untilLine {
            HStack(alignment: .top, spacing: 10) {
                Glyph(.feather, size: 18).foregroundStyle(sb.primary).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(TestingFloor.line).sbFont(.body, .semibold).foregroundStyle(sb.fg)
                    Text(until.prefix(1).uppercased() + until.dropFirst()).sbFont(.small).foregroundStyle(sb.mutedFg)
                }
                Spacer(minLength: 0)
            }
            .accessibilityElement(children: .combine)
        }
    }
}

/// The account's plan in a word, for the You tab's row: "Free", "Plus" or "Family".
@MainActor enum PlanName {
    static var current: String {
        guard AppModel.shared.plan?.tier == .plus else { return PlanCatalog.free.name }
        return Store.shared.current?.plan == .family ? PlanCatalog.family.name : PlanCatalog.plus.name
    }
}

/// Subscription: the plan the account is on and until when, Plus and Family with the App
/// Store's prices, the promise that security is always free, then restore, manage and Family.
/// Buying opens Apple's own sheet; nothing is charged by Songbird.
struct SubscriptionPage: View {
    @State private var model = AppModel.shared
    @State private var store = Store.shared
    @State private var every: PayEvery = .year
    @State private var restoring = false
    @Environment(\.sb) private var sb

    private var plus: Bool { model.plan?.tier == .plus }

    var body: some View {
        SBPage {
            currentCard.padding(.top, 16)
            if TestingFloor.on {
                SBCard {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(PlanCatalog.plus.includes, id: \.self) { Bullet(icon: .check, text: $0) }
                    }
                }
                .padding(.top, 12)
            } else {
                offers
            }

            alwaysFree.padding(.top, 20)

            SectionTitle("Manage")
            SBGroup {
                SBRow("Restore purchases", icon: .refresh, subtitle: "Bought Plus with this Apple account on another device? Get it here too.", end: restoring ? .value("Checking…") : .none) {
                    restore()
                }
                SBRow("Manage subscription", icon: .settings, subtitle: "Change how you pay, or cancel", end: .chevron) {
                    SettingsIndex.push(.manageSubscription)
                }
                if !TestingFloor.on {
                    SBRow("Family", icon: .users, subtitle: "Share Plus with up to 5 more people", end: .chevron) {
                        SettingsIndex.push(.family)
                    }
                }
            }
            Footnote("Payments go through the App Store. Songbird never sees your card or your Apple account, and the App Store never learns who you are on Songbird.")
        }
        .navigationTitle("Subscription")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            await store.load()
            _ = try? await model.core?.refreshPlan()
        }
    }

    /// The plans for sale, their prices and how to pay.
    @ViewBuilder private var offers: some View {
            if let why = store.unavailableLine {
                Banner(tone: .info, icon: .info, text: why, action: store.unavailable == .unreachable ? ("Try again", { Task { await store.load() } }) : nil)
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
            } else {
                SectionTitle("Choose how you pay")
                Picker("How you pay", selection: $every) {
                    Text("Monthly").tag(PayEvery.month)
                    Text(store.yearlySaving(.plus).map { "Yearly · save \($0)%" } ?? "Yearly").tag(PayEvery.year)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 16)
            }
            VStack(spacing: 12) {
                PlanCard(plan: .plus, every: every)
                PlanCard(plan: .family, every: every)
            }
            .padding(.top, 12)
            if let line = store.priceLine(Store.Item(.plus, .month)), let year = store.priceLine(Store.Item(.plus, .year)) {
                Footnote("Plus is \(line), or \(year). Prices are the App Store's, in your currency.")
            }
            if store.testBuild, store.loading == .loaded {
                Footnote("This is a test build: purchases go through Apple's sandbox and cost nothing.")
            }
    }

    private var currentCard: some View {
        SBCard {
            HStack(spacing: 12) {
                IconTile(icon: .feather)
                VStack(alignment: .leading, spacing: 2) {
                    Text("You're on \(PlanName.current)")
                        .sbFont(.title, .semibold)
                        .foregroundStyle(sb.fg)
                        .accessibilityAddTraits(.isHeader)
                    Text(currentLine)
                        .sbFont(.small)
                        .foregroundStyle(sb.mutedFg)
                }
                Spacer(minLength: 0)
            }
            .accessibilityElement(children: .combine)
        }
    }

    private var currentLine: String {
        if TestingFloor.on, let until = TestingFloor.untilLine { return "\(TestingFloor.line), \(until)." }
        guard plus else { return "Everything you need to talk privately. Plus adds a few extras." }
        let end = store.expires.map(PlanCatalog.date) ?? model.plan?.lastDay.map(PlanCatalog.date(day:))
        guard let end else { return "Thank you for supporting Songbird." }
        if store.current != nil, store.renews == false { return "Ends on \(end). You won't be charged again." }
        if store.renews == true, let item = store.current, let price = store.priceLine(item) { return "\(price) · renews on \(end)" }
        return "Until \(end)"
    }

    private var alwaysFree: some View {
        SBCard {
            HStack(spacing: 8) {
                Glyph(.shieldCheck, size: 18).foregroundStyle(sb.primary)
                Text("Security features are always free")
                    .sbFont(.body, .semibold)
                    .foregroundStyle(sb.fg)
                    .accessibilityAddTraits(.isHeader)
            }
            VStack(alignment: .leading, spacing: 6) {
                ForEach(PlanCatalog.alwaysFree, id: \.self) { f in Bullet(icon: .lock, text: f, tone: sb.mutedFg) }
            }
            Text("A paid plan never changes how your messages are protected.")
                .sbFont(.small)
                .foregroundStyle(sb.mutedFg)
        }
    }

    private func restore() {
        guard !restoring else { return }
        restoring = true
        Task {
            defer { restoring = false }
            do {
                toast(try await store.restore() ? "Your plan is active on this device" : "No Songbird subscription on this Apple account")
            } catch {
                toast(explain(error))
            }
        }
    }
}

/// A line with a small glyph before it.
struct Bullet: View {
    let icon: Icon
    let text: String
    var tone: Color?
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Glyph(icon, size: 14).foregroundStyle(tone ?? sb.primary).accessibilityHidden(true)
            Text(text).sbFont(.small).foregroundStyle(sb.fg).fixedSize(horizontal: false, vertical: true)
        }
    }
}

/// One plan: its name, the App Store's price, what it adds, and Get.
private struct PlanCard: View {
    let plan: PlanKind
    let every: PayEvery
    @State private var model = AppModel.shared
    @State private var store = Store.shared
    @Environment(\.sb) private var sb

    private var entry: PlanCatalog.Entry { PlanCatalog.entry(plan) }
    private var item: Store.Item { Store.Item(plan, every) }
    /// The plan this Apple account pays for now (either interval).
    private var isCurrent: Bool { store.current?.plan == plan && model.plan?.tier == .plus }

    var body: some View {
        SBCard {
            HStack {
                Text(entry.name).sbFont(.heading, .bold).foregroundStyle(sb.fg).accessibilityAddTraits(.isHeader)
                Spacer()
                if isCurrent { Tag(text: "Current plan", tone: sb.primary) }
            }
            if let price = store.priceLine(item) {
                Text(price).sbFont(.title, .semibold).foregroundStyle(sb.primary).monospacedDigit()
            } else if store.loading == .loading {
                ProgressView().frame(height: 24)
            }
            Text(entry.tagline).sbFont(.small).foregroundStyle(sb.mutedFg)
            VStack(alignment: .leading, spacing: 6) {
                ForEach(entry.includes, id: \.self) { Bullet(icon: .check, text: $0) }
            }
            .padding(.vertical, 4)
            if !isCurrent && store.unavailable == nil {
                Button(store.buying ? "Waiting for the App Store…" : "Get \(entry.name)…") { Purchase.start(item) }
                    .buttonStyle(.sb(plan == .plus ? .primary : .secondary, .medium, fill: true))
                    .disabled(store.products[item] == nil || store.buying)
            }
        }
        .overlay {
            if isCurrent {
                RoundedRectangle(cornerRadius: sb.r.card, style: .continuous)
                    .strokeBorder(sb.primary, lineWidth: 2)
                    .padding(.horizontal, 16)
            }
        }
    }
}

/// Buying a plan from anywhere: Apple's sheet, then a word on how it went.
@MainActor enum Purchase {
    static func start(_ item: Store.Item) {
        Task {
            do {
                switch try await Store.shared.buy(item) {
                case .bought:
                    toast("You're on Songbird \(PlanCatalog.entry(item.plan).name). Thank you for supporting Songbird.")
                case .pending:
                    toast("Waiting for approval. Your plan starts as soon as it's approved.")
                case .cancelled:
                    break
                }
            } catch {
                toast(explain(error))
            }
        }
    }
}

/// The paywall, only when a Plus feature is tapped: what Plus adds, its price, and
/// "Not now" as large as the offer. Never for security or messaging, never on a timer.
struct PaywallSheet: View {
    /// "App icons", "Chat themes".
    let feature: String
    @State private var store = Store.shared
    @State private var every: PayEvery = .year
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("\(feature) are part of Plus")
                .sbFont(.heading, .bold)
                .foregroundStyle(sb.fg)
                .accessibilityAddTraits(.isHeader)
            Text(TestingFloor.on ? "Plus includes:" : "Plus includes, and you can cancel any time:").sbFont(.body).foregroundStyle(sb.mutedFg)
            VStack(alignment: .leading, spacing: 6) {
                ForEach(PlanCatalog.plus.includes, id: \.self) { Bullet(icon: .check, text: $0) }
            }
            if TestingFloor.on {
                TestingFloorNote()
            } else if let why = store.unavailableLine {
                Text(why).sbFont(.small).foregroundStyle(sb.mutedFg)
            } else {
                Picker("How you pay", selection: $every) {
                    Text(store.priceLine(.plusMonth) ?? "Monthly").tag(PayEvery.month)
                    Text(store.priceLine(.plusYear) ?? "Yearly").tag(PayEvery.year)
                }
                .pickerStyle(.segmented)
            }
            HStack(spacing: 12) {
                if store.unavailable != nil || TestingFloor.on {
                    Button("Close") { dismiss() }
                        .buttonStyle(.sb(.secondary, .large, fill: true))
                } else {
                    Button("Not now") { dismiss() }
                        .buttonStyle(.sb(.secondary, .large, fill: true))
                    Button("Get Plus…") {
                        let item = Store.Item(.plus, every)
                        dismiss()
                        Purchase.start(item)
                    }
                    .buttonStyle(.sb(.primary, .large, fill: true))
                    .disabled(store.products[Store.Item(.plus, every)] == nil || store.buying)
                }
            }
            .padding(.top, 4)
        }
        .padding(24)
        .task { await store.load() }
        .presentationDetents([.medium, .large])
    }
}
