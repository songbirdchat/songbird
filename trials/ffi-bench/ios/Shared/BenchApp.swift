import SwiftUI

@main
struct BenchApp: App {
    @StateObject private var runner = Runner(adapter: makeAdapter())

    var body: some Scene {
        WindowGroup {
            NavigationStack {
                List {
                    Section { Text(runner.status) }
                    ForEach(runner.results) { r in
                        VStack(alignment: .leading) {
                            Text(r.name).font(.headline)
                            Text(String(format: "%.3f %@ (min %.3f, max %.3f)", r.median, r.unit, r.min, r.max))
                                .font(.caption.monospacedDigit())
                        }
                    }
                }
                .navigationTitle(runner.adapter.binding)
            }
            .task {
                // Let launch settle so the first measurement isn't taken during it.
                try? await Task.sleep(for: .seconds(2))
                await runner.run()
            }
        }
    }
}
