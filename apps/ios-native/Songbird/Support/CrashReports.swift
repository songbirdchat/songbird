import Foundation
import MetricKit

/// Crashes iOS saw in the app's own code (SET-2, SET-9), handed to the core, which keeps the
/// core's own panics. Only the crash's kind, signal and the names of the binaries on the
/// crashed thread cross: never an exception's message (it can carry what someone wrote), never
/// an address. The core scrubs it again, and sends it only while "Send crash reports" is on.
final class CrashReports: NSObject, MXMetricManagerSubscriber, @unchecked Sendable {
    @MainActor static let shared = CrashReports()

    /// The end of the newest diagnostic handed over, so the past ones aren't handed twice.
    private static let seenKey = "crashReports.seenUntil"

    @MainActor func start() {
        MXMetricManager.shared.add(self)
        // What arrived while the app wasn't listening (MetricKit delivers once a day).
        handle(Self.reduce(MXMetricManager.shared.pastDiagnosticPayloads))
    }

    nonisolated func didReceive(_ payloads: [MXDiagnosticPayload]) {
        let found = Self.reduce(payloads)
        Task { @MainActor in self.handle(found) }
    }

    /// The newest payload's end, and the most recent crash in words (one report at a time:
    /// the most recent says the most about this version).
    private struct Found: Sendable {
        let newest: Double
        let crash: String?
    }

    private static func reduce(_ payloads: [MXDiagnosticPayload]) -> Found? {
        let seen = UserDefaults.standard.double(forKey: seenKey)
        let fresh = payloads.filter { $0.timeStampEnd.timeIntervalSince1970 > seen }
            .sorted { $0.timeStampEnd > $1.timeStampEnd }
        guard let newest = fresh.first?.timeStampEnd.timeIntervalSince1970 else { return nil }
        let crash = fresh.lazy.compactMap { $0.crashDiagnostics?.last }.first.map(describe)
        return Found(newest: newest, crash: crash)
    }

    @MainActor private func handle(_ found: Found?) {
        guard let found else { return }
        UserDefaults.standard.set(found.newest, forKey: Self.seenKey)
        if let crash = found.crash { AppModel.shared.core?.recordPlatformCrash(text: crash) }
    }

    /// The crash in words: its kind, its signal, why iOS ended the app, and the binaries on
    /// the crashed thread from the top.
    static func describe(_ crash: MXCrashDiagnostic) -> String {
        var parts: [String] = []
        if let t = crash.exceptionType { parts.append("exception type \(t)") }
        if let c = crash.exceptionCode { parts.append("code \(c)") }
        if let s = crash.signal { parts.append("signal \(s)") }
        if let r = crash.terminationReason { parts.append("termination: \(r)") }
        let stack = binaries(crash.callStackTree.jsonRepresentation())
        if !stack.isEmpty { parts.append("stack: " + stack.joined(separator: " > ")) }
        return parts.joined(separator: "; ")
    }

    /// The binaries on the crashed thread, top first, each once in a row (no offsets).
    static func binaries(_ json: Data) -> [String] {
        guard let tree = try? JSONSerialization.jsonObject(with: json) as? [String: Any],
              let stacks = tree["callStacks"] as? [[String: Any]] else { return [] }
        let thread = stacks.first { $0["threadAttributed"] as? Bool == true } ?? stacks.first
        var names: [String] = []
        var frame = (thread?["callStackRootFrames"] as? [[String: Any]])?.first
        while let f = frame, names.count < 40 {
            if let name = f["binaryName"] as? String, names.last != name { names.append(name) }
            frame = (f["subFrames"] as? [[String: Any]])?.first
        }
        return names
    }
}
