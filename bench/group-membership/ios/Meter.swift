import SwiftUI

@main
struct GroupMeter: App {
    var body: some Scene {
        WindowGroup {
            if let i = ProcessInfo.processInfo.arguments.firstIndex(of: "--live"),
               let address = ProcessInfo.processInfo.arguments.dropFirst(i + 1).first {
                LiveView(address: address)
            } else if ProcessInfo.processInfo.arguments.contains("--handshakes") {
                ResultsView()
            } else {
                AdditionView()
            }
        }
    }
}

private enum MeterError: Error { case measurement(UInt32) }

private func measure(_ n: Int) throws -> String {
    let code = boltffi_function_20songbird_group_bench9bench_run(UInt32(n))
    guard code == 0 else { throw MeterError.measurement(code) }
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("group-bench-\(n).csv")
    return try String(contentsOf: file, encoding: .utf8)
}

private struct ResultsView: View {
    @State private var status = "Preparing groups"
    @State private var progress = 0
    @State private var timings: [String] = []
    @State private var running = false
    var body: some View {
        NavigationStack {
            List {
                Section("Encrypted membership changes") {
                    Label(status, systemImage: progress == 9 ? "checkmark.circle.fill" : "person.3")
                    ProgressView(value: Double(progress), total: 9)
                    Text("Three rounds with 8, 128 and 1,024 synthetic members. Everything runs on this iPhone.")
                        .font(.footnote).foregroundStyle(.secondary)
                }
                Section("Time to process a key update") {
                    ForEach(timings, id: \.self) { Text($0).monospacedDigit() }
                }
                if !running {
                    Button("Run again") { Task { await run() } }
                }
            }.navigationTitle("Songbird Group Bench")
        }.task { if progress == 0 { await run() } }
    }

    private func run() async {
        guard !running else { return }
        running = true
        progress = 0
        timings = []
        UIApplication.shared.isIdleTimerDisabled = true
        defer {
            running = false
            UIApplication.shared.isIdleTimerDisabled = false
        }
        var report = "round,members,step,bytes,receive_us\n"
        do {
            for round in 1...3 {
                for n in [8,128,1024] {
                    status = "Round \(round) · \(n) members"
                    let csv = try await Task.detached(priority: .userInitiated) { try measure(n) }.value
                    for row in csv.split(separator: "\n").dropFirst() {
                        report += "\(round),\(row)\n"
                        let parts = row.split(separator: ",")
                        if parts.count == 4, parts[1] == "update", let us = Double(parts[3]) {
                            let ms = (us / 1000).formatted(.number.precision(.fractionLength(2)))
                            timings.append("\(round) · \(n) members · \(ms) ms")
                        }
                    }
                    progress += 1
                }
            }
            let file = URL.documentsDirectory.appending(path: "results.csv")
            try report.write(to: file, atomically: true, encoding: .utf8)
            status = "All checks passed"
        } catch {
            status = "Run stopped · \(error.localizedDescription)"
        }
    }
}

private func addTrial(_ code: Int) throws -> String {
    let result = boltffi_function_20songbird_group_bench9bench_add(UInt32(code))
    guard result == 0 else { throw MeterError.measurement(result) }
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("group-bench-add-\(code).csv")
    return try String(contentsOf: file, encoding: .utf8)
}

private struct AdditionView: View {
    @State private var progress = 0
    @State private var status = "Preparing groups"
    @State private var rows: [String] = []
    @State private var running = false
    private let modes = ["Owner", "Intermittent", "Available"]

    var body: some View {
        NavigationStack {
            List {
                Section("Encrypted additions") {
                    Label(status, systemImage: progress == 18 ? "checkmark.circle.fill" : "person.3")
                    ProgressView(value: Double(progress), total: 18)
                    Text("Local test with synthetic devices. Only additions can move to another device. The owner handles all removals.")
                        .font(.footnote).foregroundStyle(.secondary)
                }
                Section("Final key update") {
                    ForEach(rows.indices, id: \.self) { i in
                        Text(rows[i]).font(.footnote).monospacedDigit()
                    }
                }
                if !running {
                    Button("Run again") { Task { await run() } }
                }
            }.navigationTitle("Songbird Group Bench")
        }.task { if progress == 0 { await run() } }
    }

    private func run() async {
        guard !running else { return }
        running = true
        progress = 0
        rows = []
        let idle = UIApplication.shared.isIdleTimerDisabled
        UIApplication.shared.isIdleTimerDisabled = true
        defer {
            running = false
            UIApplication.shared.isIdleTimerDisabled = idle
        }
        let file = URL.documentsDirectory.appending(path: "additions.csv")
        var csv = "size,setup,mode,steps,adds,helped,select_us,fresh_bytes,final_bytes,add_commit_bytes,modeled_bytes\n"
        do {
            try csv.write(to: file, atomically: true, encoding: .utf8)
            for (index, size) in [8, 128, 1024].enumerated() {
                for step in 0..<6 {
                    let setup = step < 3 ? "Single" : "Batches"
                    let mode = modes[step % 3]
                    let label = "\(size) · \(setup) · \(mode)"
                    status = "\(progress + 1)/18 · \(label)"
                    let code = index * 10 + step
                    let row = try await Task.detached(priority: .userInitiated) {
                        try addTrial(code)
                    }.value
                    let parts = row.split(separator: ",")
                    guard parts.count == 11, Int(parts[0]) == size, let bytes = Int(parts[8])
                    else { throw MeterError.measurement(4) }
                    csv += row + "\n"
                    try csv.write(to: file, atomically: true, encoding: .utf8)
                    rows.append("\(label) · \(bytes.formatted()) B")
                    progress += 1
                }
            }
            status = "All 18 checks passed"
        } catch {
            status = "Run stopped · \(error.localizedDescription)"
        }
    }
}

private struct LiveView: View {
    let address: String
    private var session: Bool { ProcessInfo.processInfo.arguments.contains("--private-groups") }
    private var metering: Bool { ProcessInfo.processInfo.arguments.contains("--meter") }
    @State private var status = "Preparing live test"
    @State private var started = false
    @State private var result: UInt32?
    var body: some View {
        NavigationStack {
            List {
                Section(metering ? "Anonymous log reads" : "iPhone and simulator") {
                    Label(status, systemImage: result == 0 ? "checkmark.circle.fill" : "iphone.and.arrow.right.inward")
                    if result == nil { ProgressView() }
                    Text(session ? "Testing private groups with temporary accounts. Keep this app in front and allow local network access." : metering ? "Measuring synthetic requests over Wi-Fi. Keep this app in front." : "Both devices take turns adding a synthetic member. Keep this app in front and allow local network access if requested.")
                    Text("No Songbird account or chat data is used.").foregroundStyle(.secondary)
                }
            }.navigationTitle("Songbird Group Bench")
        }.task {
            guard !started else { return }
            started = true
            let dir = FileManager.default.temporaryDirectory
            let idle = UIApplication.shared.isIdleTimerDisabled
            UIApplication.shared.isIdleTimerDisabled = true
            defer { UIApplication.shared.isIdleTimerDisabled = idle }
            do {
                try address.write(to: dir.appendingPathComponent("live-address"), atomically: true, encoding: .utf8)
                let mode: UInt32 = session ? 4 : metering ? 3 : (ProcessInfo.processInfo.arguments.contains("--study") ? 2 : 1)
                let code = await Task.detached(priority: .userInitiated) {
                    boltffi_function_20songbird_group_bench10bench_live(mode)
                }.value
                result = code
                status = code == 0 ? "All live checks passed" : "Test stopped · \(code)"
            } catch {
                result = 4
                status = "Test setup failed"
            }
        }.task {
            let path = FileManager.default.temporaryDirectory.appendingPathComponent("live-status")
            while result == nil && !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(500))
                if result == nil, let next = try? String(contentsOf: path, encoding: .utf8), !next.isEmpty {
                    status = next
                }
            }
        }
    }
}
