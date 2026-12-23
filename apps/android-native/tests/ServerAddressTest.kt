package chat.songbird.app.core

/** Checks the exact endpoint declarations from core/Support.kt on the JVM. */
fun main() {
    val server = ServerSetting.Endpoints.at("example.invalid")
    check(server.problem == null)
    check(server.copy(api = "http://localhost:8000").problem == null)
    check(server.copy(billing = "https://example.invalid:65535/base/").problem == null)
    check(server.copy(contentRelay = null).problem == null)
    val invalid = listOf(
        "https://user:pass@example.invalid",
        "https://@example.invalid",
        "https://example.invalid?query",
        "https://example.invalid#fragment",
        "https://example.invalid:",
        "https://example.invalid:0",
        "https://example.invalid:65536",
        "http://example.invalid",
    )
    val failures = invalid.count { server.copy(api = it).problem == null } +
        invalid.count { server.copy(billing = it).problem == null }
    check(failures == 0) { "Accepted $failures malformed base addresses" }
    check(server.copy(wsName = "café.example.invalid").problem != null)
    check(server.copy(contentRelay = "relay.example.invalid\nextra").problem != null)
}
