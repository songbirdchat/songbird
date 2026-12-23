import Foundation
import SongbirdCore
import StoreKit

/// The App Store's side of a plan: StoreKit 2 sells it with Apple's own
/// sheet, and the signed transaction (JWS) goes to the core, which hands it to Songbird's
/// billing service for anonymous tokens. Apple knows the payment, never the account (no
/// `appAccountToken`); billing knows the payment's proof, never the card.
///
/// A transaction is finished only after the core has redeemed it, so one billing didn't take
/// (offline, the server down) comes back from `Transaction.unfinished` at the next start, and
/// renewals and Ask to Buy approvals arrive through `Transaction.updates`.
@MainActor @Observable
final class Store {
    static let shared = Store()

    /// The four products, as App Store Connect sells them (the same IDs on Google Play).
    enum Item: String, CaseIterable {
        case plusMonth = "plus.monthly", plusYear = "plus.yearly"
        case familyMonth = "family.monthly", familyYear = "family.yearly"

        init(_ plan: PlanKind, _ every: PayEvery) {
            switch (plan, every) {
            case (.plus, .month): self = .plusMonth
            case (.plus, .year): self = .plusYear
            case (.family, .month): self = .familyMonth
            case (.family, .year): self = .familyYear
            }
        }

        var plan: PlanKind { self == .plusMonth || self == .plusYear ? .plus : .family }
        var every: PayEvery { self == .plusMonth || self == .familyMonth ? .month : .year }
    }

    /// Why the App Store sells nothing here, so the page says so instead of going quiet.
    enum Unavailable: Equatable {
        /// Screen Time's restrictions turned purchases off on this device.
        case restricted
        /// The App Store answered with none of the four products: not set up in App Store
        /// Connect, not ready for this build, or not sold in this storefront.
        case notOnSale
        /// The App Store couldn't be asked (offline, or it failed).
        case unreachable
    }

    enum Loading: Equatable { case loading, loaded, unavailable(Unavailable) }

    private(set) var loading: Loading = .loading
    /// A TestFlight or development build: purchases go to Apple's sandbox and cost nothing.
    private(set) var testBuild = false
    private var environmentKnown = false
    private(set) var products: [Item: Product] = [:]
    /// The subscription this Apple account pays now, if any (any device's purchase).
    private(set) var current: Item?
    /// Only verified StoreKit renewal info can confirm renewal or cancellation.
    private(set) var renews: Bool?
    private(set) var expires: Date?
    private(set) var buying = false

    private var updates: Task<Void, Never>?

    /// Starts listening for transactions and redeems any left unfinished.
    func start() {
        guard updates == nil else { return }
        updates = Task { [weak self] in
            for await result in Transaction.updates {
                await self?.redeem(result)
            }
        }
        Task {
            for await result in Transaction.unfinished {
                await redeem(result)
            }
            await refreshCurrent()
        }
    }

    func load() async {
        // While Plus is free for testers nothing is sold: products aren't asked for,
        // but a sandbox purchase made before still shows (and can be restored).
        if TestingFloor.on {
            await refreshCurrent()
            return
        }
        if loading == .loaded, !products.isEmpty {
            await refreshCurrent()
            return
        }
        if !environmentKnown {
            testBuild = await Self.isTestBuild()
            environmentKnown = true
        }
        if !AppStore.canMakePayments {
            loading = .unavailable(.restricted)
        } else {
            do {
                let found = try await Product.products(for: Item.allCases.map(\.rawValue))
                products = Dictionary(found.compactMap { p in Item(rawValue: p.id).map { ($0, p) } }, uniquingKeysWith: { a, _ in a })
                loading = products.isEmpty ? .unavailable(.notOnSale) : .loaded
            } catch {
                loading = .unavailable(.unreachable)
            }
        }
        await refreshCurrent()
    }

    /// Why nothing is for sale, if nothing is.
    var unavailable: Unavailable? {
        if case .unavailable(let why) = loading { return why }
        return nil
    }

    /// Why nothing is for sale, in a line: a test build names what App Store Connect lacks.
    var unavailableLine: String? {
        switch unavailable {
        case nil: nil
        case .restricted: "Purchases are turned off on this iPhone in Screen Time. Everything that keeps you safe stays free."
        case .unreachable: "Couldn't reach the App Store. Check your connection and try again."
        case .notOnSale where testBuild:
            "This test build found no plans in App Store Connect (\(Item.allCases.map(\.rawValue).joined(separator: ", "))). Once they're ready there, they show here, and buying them costs nothing."
        case .notOnSale: "The App Store isn't selling Songbird's plans here right now. Everything that keeps you safe stays free."
        }
    }

    /// TestFlight and Xcode builds are signed for Apple's sandbox; the App Store's for production.
    private static func isTestBuild() async -> Bool {
        guard let result = try? await AppTransaction.shared else { return false }
        // Only a verified environment can back the no-charge notice.
        guard case .verified(let t) = result else { return false }
        return t.environment == .sandbox || t.environment == .xcode
    }

    /// The price as the App Store shows it, in the person's currency.
    func price(_ item: Item) -> String? { products[item]?.displayPrice }

    /// "€2.99 a month" / "€29.99 a year".
    func priceLine(_ item: Item) -> String? {
        price(item).map { "\($0) \(item.every == .month ? "a month" : "a year")" }
    }

    /// What a year costs against twelve months, rounded down: never an invented discount.
    func yearlySaving(_ plan: PlanKind) -> Int? {
        guard let m = products[Item(plan, .month)]?.price, let y = products[Item(plan, .year)]?.price, m > 0 else { return nil }
        return Self.yearlySaving(month: m, year: y)
    }

    static func yearlySaving(month: Decimal, year: Decimal) -> Int? {
        guard month > 0, year > 0 else { return nil }
        let twelve = month * 12
        guard year < twelve else { return nil }
        // Converting an unrounded repeating decimal to intValue can yield zero.
        var percent = (twelve - year) * 100 / twelve
        var whole = Decimal()
        NSDecimalRound(&whole, &percent, 0, .down)
        let save = NSDecimalNumber(decimal: whole).intValue
        return save > 0 ? save : nil
    }

    enum Outcome { case bought, cancelled, pending }

    /// Buys `item` with Apple's sheet, then redeems it.
    func buy(_ item: Item) async throws -> Outcome {
        guard !buying else { return .cancelled }
        guard !TestingFloor.on, let product = products[item] else { throw StoreProblem.unavailable }
        buying = true
        defer { buying = false }
        switch try await product.purchase() {
        case .success(let result):
            try await redeemOrThrow(result)
            await refreshCurrent()
            return .bought
        case .userCancelled:
            return .cancelled
        case .pending:
            return .pending
        @unknown default:
            return .cancelled
        }
    }

    /// Restore purchases: syncs with the App Store (it may ask to sign in), then redeems the
    /// newest current subscription. `false` when this Apple account has none.
    func restore() async throws -> Bool {
        try await AppStore.sync()
        guard let newest = await newestCurrent() else {
            await refreshCurrent()
            return false
        }
        try await redeemOrThrow(newest)
        await refreshCurrent()
        return true
    }

    // MARK: Private

    private func newestCurrent() async -> VerificationResult<Transaction>? {
        var newest: (VerificationResult<Transaction>, Date)?
        for await result in Transaction.currentEntitlements {
            guard case .verified(let t) = result, t.productType == .autoRenewable, Item(rawValue: t.productID) != nil else { continue }
            if newest == nil || t.purchaseDate > newest!.1 { newest = (result, t.purchaseDate) }
        }
        return newest?.0
    }

    private var refreshGeneration = 0

    private func refreshCurrent() async {
        refreshGeneration &+= 1
        let generation = refreshGeneration
        let newest = await newestCurrent()
        guard generation == refreshGeneration else { return }
        guard case .verified(let t)? = newest else {
            current = nil
            expires = nil
            renews = nil
            return
        }
        let status = await t.subscriptionStatus
        guard generation == refreshGeneration else { return }
        current = Item(rawValue: t.productID)
        expires = t.expirationDate
        if let status, case .verified(let info) = status.renewalInfo {
            renews = info.willAutoRenew
        } else {
            // A new subscription must not inherit the previous one's cancellation.
            renews = nil
        }
    }

    /// Hands the store's proof to the core, and finishes the transaction once redeemed.
    private func redeemOrThrow(_ result: VerificationResult<Transaction>) async throws {
        // An unverified transaction still goes to billing, which checks Apple's signature
        // itself; it's never finished here, so a forged one can't clear a real one.
        guard let core = AppModel.shared.core else { throw StoreProblem.notReady }
        try await core.useStorePurchase(purchase: .apple(jws: result.jwsRepresentation))
        if case .verified(let t) = result { await t.finish() }
        _ = try? await core.refreshPlan()
    }

    private func redeem(_ result: VerificationResult<Transaction>) async {
        guard case .verified(let t) = result, Item(rawValue: t.productID) != nil else { return }
        if t.revocationDate != nil {
            // Refunded: billing hears it from Apple; the plan follows at the next read.
            await t.finish()
            _ = try? await AppModel.shared.core?.refreshPlan()
        } else {
            try? await redeemOrThrow(result)
        }
        await refreshCurrent()
    }
}

enum StoreProblem: LocalizedError {
    case unavailable, notReady

    var errorDescription: String? {
        switch self {
        case .unavailable: "The App Store doesn't sell this plan here."
        case .notReady: "Songbird is still starting."
        }
    }
}
