import Foundation

// swiftc -parse-as-library Songbird/Features/Onboarding/OnboardingRules.swift tests/OnboardingRulesTest.swift -o /tmp/invite-test
@main struct OnboardingRulesTest {
    static func main() {
        let code = "k7p2-qx9m-1234-5678-abcd-eFGH"
        let pasted = "https://songbird.chat/i#ßﬃ🎵\(code)"
        let rules = OnboardingRules.self
        precondition(rules.formatInvite(rules.inviteFrom(pasted)) == code.uppercased())
        precondition(rules.normalizeInvite("iLo-U 19") == "11019")
        precondition(rules.normalizeInvite("ıſαßﬃ\u{0661}") == "")
        precondition(!rules.inviteComplete("ß" + String(repeating: "a", count: 23)))
        precondition(rules.normalizeInvite(String(repeating: "z", count: 100_000)) == String(repeating: "Z", count: 24))
        let key = String(repeating: "A", count: 60) + "011B"
        precondition(rules.keyTailMatches(key, "oIlb"))
        precondition(!rules.keyTailMatches(key, "0!11B"))
        precondition(rules.keyWellFormed(rules.formatKeyInput(key)))
        precondition(!rules.keyWellFormed(rules.formatKeyInput(key + "X")))
        precondition(!rules.keyWellFormed(rules.formatKeyInput(String(repeating: "U", count: 64))))
        precondition(!rules.keyWellFormed(rules.formatKeyInput(String(repeating: "ß", count: 32))))
    }
}
