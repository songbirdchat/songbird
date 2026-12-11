// The binding trial's runner (PHX-plan.md, "Gates inside the plan"): times each shape through
// one binding and prints every result as a `PHXBENCH {json}` line for the device log.
import Foundation

/// What each binding's adapter does: every loop runs inside the adapter, calling the generated
/// functions directly, so the runner adds nothing to a call.
protocol Adapter {
    var binding: String { get }
    /// `n` empty calls.
    func noop(_ n: Int)
    /// `n` 64-byte strings there and back; returns the bytes received.
    func echo(_ n: Int, _ text: String) -> Int
    /// `n` lists of 1,000 chat summaries; returns the summaries received.
    func chatList(_ n: Int) -> Int
    /// `n` async calls awaited one after another; returns the ids received.
    func fetch(_ n: Int) async -> Int
    /// One stream of `count` states; returns how many arrived.
    func stream(_ count: UInt32) async -> Int
    /// The core calls the platform `n` times; returns the calls the platform saw.
    func events(_ n: UInt32) -> Int
    /// The core asks the platform for its 32-byte key `n` times; returns the good answers.
    func keys(_ n: UInt32) -> UInt32
    /// `n` 1280×720 RGBA frames out; returns the bytes received.
    func frameOut(_ n: Int) -> Int
    /// `n` 1280×720 RGBA frames in; returns the checksums' sum.
    func frameIn(_ n: Int, _ frame: Data) -> UInt32
}

struct BenchResult: Codable, Identifiable {
    var id: String { name }
    let binding: String
    let name: String
    /// What `median` measures.
    let unit: String
    let median: Double
    let min: Double
    let max: Double
    let runs: Int
    let opsPerRun: Int
}

struct DeviceInfo: Codable {
    let binding: String
    let machine: String
    let system: String
    let executableBytes: Int
    let appBytes: Int
}

@MainActor
final class Runner: ObservableObject {
    @Published var results: [BenchResult] = []
    @Published var status = "Waiting"
    let adapter: Adapter
    private let runs = 7
    private var sink: Int = 0

    init(adapter: Adapter) { self.adapter = adapter }

    static func emit<T: Encodable>(_ value: T) {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        if let data = try? encoder.encode(value), let line = String(data: data, encoding: .utf8) {
            print("PHXBENCH \(line)")
            fflush(stdout)
        }
    }

    static func device(binding: String) -> DeviceInfo {
        var info = utsname()
        uname(&info)
        let machine = withUnsafePointer(to: &info.machine) {
            $0.withMemoryRebound(to: CChar.self, capacity: 256) { String(cString: $0) }
        }
        let exe = Bundle.main.executablePath ?? ""
        let exeBytes = (try? FileManager.default.attributesOfItem(atPath: exe)[.size] as? Int) ?? 0
        var appBytes = 0
        if let e = FileManager.default.enumerator(atPath: Bundle.main.bundlePath) {
            for case let path as String in e {
                let full = (Bundle.main.bundlePath as NSString).appendingPathComponent(path)
                appBytes += (try? FileManager.default.attributesOfItem(atPath: full)[.size] as? Int) ?? 0
            }
        }
        return DeviceInfo(
            binding: binding, machine: machine,
            system: ProcessInfo.processInfo.operatingSystemVersionString,
            executableBytes: exeBytes, appBytes: appBytes)
    }

    /// Times `body` `runs` times after one warm-up; `perOp` turns a run's seconds into the unit.
    private func measure(
        _ name: String, unit: String, ops: Int, perOp: (Double) -> Double,
        _ body: () async -> Int
    ) async {
        status = "Running \(name)…"
        sink &+= await body()  // warm-up
        var samples: [Double] = []
        let clock = ContinuousClock()
        for _ in 0..<runs {
            let start = clock.now
            sink &+= await body()
            let d = clock.now - start
            let seconds = Double(d.components.seconds) + Double(d.components.attoseconds) / 1e18
            samples.append(perOp(seconds))
        }
        samples.sort()
        let r = BenchResult(
            binding: adapter.binding, name: name, unit: unit, median: samples[samples.count / 2],
            min: samples.first ?? 0, max: samples.last ?? 0, runs: runs, opsPerRun: ops)
        results.append(r)
        Runner.emit(r)
    }

    func run() async {
        let a = adapter
        Runner.emit(Runner.device(binding: a.binding))
        let text = String(repeating: "x", count: 64)
        let frameBytes = 1280 * 720 * 4
        let frame = Data(repeating: 7, count: frameBytes)

        let calls = 1_000_000
        await measure("noop", unit: "ns/call", ops: calls, perOp: { $0 / Double(calls) * 1e9 }) {
            a.noop(calls); return calls
        }
        let echoes = 100_000
        await measure("echo_string_64B", unit: "ns/call", ops: echoes, perOp: { $0 / Double(echoes) * 1e9 }) {
            a.echo(echoes, text)
        }
        let lists = 100
        await measure("chat_list_1000_records", unit: "µs/call", ops: lists, perOp: { $0 / Double(lists) * 1e6 }) {
            a.chatList(lists)
        }
        let fetches = 10_000
        await measure("async_call_on_core_runtime", unit: "µs/call", ops: fetches, perOp: { $0 / Double(fetches) * 1e6 }) {
            await a.fetch(fetches)
        }
        let states: UInt32 = 100_000
        await measure("state_stream_100k", unit: "states/s", ops: Int(states), perOp: { Double(states) / $0 }) {
            await a.stream(states)
        }
        let events: UInt32 = 100_000
        await measure("callback_platform_event", unit: "ns/call", ops: Int(events), perOp: { $0 / Double(events) * 1e9 }) {
            a.events(events)
        }
        let keys: UInt32 = 100_000
        await measure("callback_vault_key_32B", unit: "ns/call", ops: Int(keys), perOp: { $0 / Double(keys) * 1e9 }) {
            Int(a.keys(keys))
        }
        let frames = 60
        await measure("frame_out_1280x720_rgba", unit: "MB/s", ops: frames, perOp: { Double(frames * frameBytes) / $0 / 1e6 }) {
            a.frameOut(frames)
        }
        await measure("frame_in_1280x720_rgba", unit: "MB/s", ops: frames, perOp: { Double(frames * frameBytes) / $0 / 1e6 }) {
            Int(a.frameIn(frames, frame))
        }
        status = "Done (\(sink & 1))"
        print("PHXBENCH_DONE \(a.binding)")
        fflush(stdout)
    }
}
