import StoreKit
import StoreKitTest
import XCTest
@testable import Songbird

/// Local StoreKit transactions only. Never invoke the system purchase or account sync sheet.
@MainActor final class LocalStoreTests: XCTestCase {
    func testAnnualPrice() {
        XCTAssertNil(Store.yearlySaving(month: 0, year: 1))
        XCTAssertNil(Store.yearlySaving(month: 1, year: 0))
        XCTAssertNil(Store.yearlySaving(month: 100, year: 1199))
        XCTAssertNil(Store.yearlySaving(month: 100, year: 1200))
        XCTAssertNil(Store.yearlySaving(month: 100, year: 1201))
        XCTAssertEqual(Store.yearlySaving(month: 100, year: 1188), 1)
        XCTAssertEqual(Store.yearlySaving(month: 299, year: 2999), 16)
        XCTAssertEqual(Store.yearlySaving(month: 5, year: 45), 25)
    }

    func testLocalLifecycle() async throws {
        #if targetEnvironment(simulator)
        guard ProcessInfo.processInfo.environment["SIMULATOR_DEVICE_NAME"] == "Songbird-Store-Test" else {
            throw XCTSkip("Requires a new disposable Songbird-Store-Test simulator")
        }
        let url = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "LocalPlans", withExtension: "storekit"))
        let session = try SKTestSession(contentsOf: url)
        session.resetToDefaultState()
        session.disableDialogs = true
        session.clearTransactions()
        defer {
            session.clearTransactions()
            session.resetToDefaultState()
        }
        let store = Store()
        await store.load()
        XCTAssertEqual(store.products.count, 4)
        XCTAssertNil(store.current)
        XCTAssertNil(store.renews)
        XCTAssertEqual(store.yearlySaving(.plus), 16)
        XCTAssertEqual(store.yearlySaving(.family), 16)

        let id = Store.Item.plusMonth.rawValue
        let simulated = try await session.buyProduct(identifier: id)
        try await waitFor(store, item: .plusMonth, renews: true)
        try session.disableAutoRenewForTransaction(identifier: UInt(simulated.id))
        try await waitFor(store, item: .plusMonth, renews: false)
        try session.expireSubscription(productIdentifier: id)
        try await waitFor(store, item: nil, renews: nil)
        let family = try await session.buyProduct(identifier: Store.Item.familyYear.rawValue)
        try await waitFor(store, item: .familyYear, renews: true)
        try session.refundTransaction(identifier: UInt(family.id))
        try await waitFor(store, item: nil, renews: nil)
        #else
        throw XCTSkip("Simulator only")
        #endif
    }

    private func waitFor(_ store: Store, item: Store.Item?, renews: Bool?) async throws {
        for _ in 0..<40 {
            await store.load()
            if store.current == item && store.renews == renews { return }
            try await Task.sleep(for: .milliseconds(100))
        }
        XCTAssertEqual(store.current, item)
        XCTAssertEqual(store.renews, renews)
    }
}
