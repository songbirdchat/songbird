import Foundation

func makeAdapter() -> Adapter { UniAdapter() }

final class UniPlatform: Platform, @unchecked Sendable {
    var seen = 0
    let key = Data(repeating: 1, count: 32)
    func logEvent(code: UInt32) { seen &+= 1 }
    func vaultKey() -> Data { key }
}

struct UniAdapter: Adapter {
    let binding = "UniFFI 0.33.0"
    func noop(_ n: Int) { for _ in 0..<n { BenchUni.noop() } }
    func echo(_ n: Int, _ text: String) -> Int {
        var bytes = 0
        for _ in 0..<n { bytes &+= BenchUni.echo(text: text).utf8.count }
        return bytes
    }
    func chatList(_ n: Int) -> Int {
        var count = 0
        for _ in 0..<n { count &+= BenchUni.chatList(n: 1000).count }
        return count
    }
    func fetch(_ n: Int) async -> Int {
        var sum = 0
        for i in 0..<n { sum &+= Int(await BenchUni.fetch(id: UInt64(i)).id) }
        return sum
    }
    func stream(_ count: UInt32) async -> Int {
        // UniFFI has no stream type: the listener feeds an AsyncStream, as an app would.
        let (states, continuation) = AsyncStream<Summary>.makeStream(bufferingPolicy: .unbounded)
        Feed().start(listener: StreamListener(continuation), count: count)
        var got = 0
        for await _ in states {
            got += 1
            if got == Int(count) { break }
        }
        return got
    }
    func events(_ n: UInt32) -> Int {
        let p = UniPlatform()
        _ = drivePlatform(platform: p, n: n)
        return p.seen
    }
    func keys(_ n: UInt32) -> UInt32 { fetchKeys(platform: UniPlatform(), n: n) }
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


final class StreamListener: StateListener, @unchecked Sendable {
    let continuation: AsyncStream<Summary>.Continuation
    init(_ c: AsyncStream<Summary>.Continuation) { continuation = c }
    func onState(state: Summary) { continuation.yield(state) }
}
