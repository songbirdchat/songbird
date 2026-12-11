import Foundation

func makeAdapter() -> Adapter { BoltAdapter() }

final class BoltPlatform: Platform {
    var seen = 0
    let key = Data(repeating: 1, count: 32)
    func logEvent(code: UInt32) { seen &+= 1 }
    func vaultKey() -> Data { key }
}

struct BoltAdapter: Adapter {
    let binding = "BoltFFI 0.32.1"
    func noop(_ n: Int) { for _ in 0..<n { BenchBolt.noop() } }
    func echo(_ n: Int, _ text: String) -> Int {
        var bytes = 0
        for _ in 0..<n { bytes &+= BenchBolt.echo(text: text).utf8.count }
        return bytes
    }
    func chatList(_ n: Int) -> Int {
        var count = 0
        for _ in 0..<n { count &+= BenchBolt.chatList(n: 1000).count }
        return count
    }
    func fetch(_ n: Int) async -> Int {
        var sum = 0
        for i in 0..<n { sum &+= Int((try? await BenchBolt.fetch(id: UInt64(i)))?.id ?? 0) }
        return sum
    }
    func stream(_ count: UInt32) async -> Int {
        let feed = Feed()
        let states = feed.states()
        feed.start(count: count)
        var got = 0
        for await _ in states {
            got += 1
            if got == Int(count) { break }
        }
        return got
    }
    func events(_ n: UInt32) -> Int {
        let p = BoltPlatform()
        _ = drivePlatform(platform: p, n: n)
        return p.seen
    }
    func keys(_ n: UInt32) -> UInt32 { fetchKeys(platform: BoltPlatform(), n: n) }
    func frameOut(_ n: Int) -> Int {
        var bytes = 0
        for i in 0..<n { bytes &+= frame(width: 1280, height: 720, seq: UInt32(i)).count }
        return bytes
    }
    func frameIn(_ n: Int, _ frame: Data) -> UInt32 {
        var sum: UInt32 = 0
        for _ in 0..<n { sum &+= submitFrame(data: frame) }
        return sum
    }
}

