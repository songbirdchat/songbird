import LocalAuthentication

/// The device's own check (Face ID, Touch ID or the passcode): the app lock and locked chats.
@MainActor
enum DeviceAuth {
    /// Answers whether the person confirmed. With no passcode set, there's nothing to check
    /// against, so it answers yes (the same as the system's own apps).
    static func confirm(_ reason: String, biometricsOnly: Bool = false) async -> Bool {
        let context = LAContext()
        var error: NSError?
        let policy: LAPolicy = biometricsOnly ? .deviceOwnerAuthenticationWithBiometrics : .deviceOwnerAuthentication
        guard context.canEvaluatePolicy(policy, error: &error) else {
            return error?.code == LAError.passcodeNotSet.rawValue
        }
        return (try? await context.evaluatePolicy(policy, localizedReason: reason)) ?? false
    }

    /// The app lock's biometric check: a face or finger only, with no fallback to the device's
    /// passcode (the fallback is Songbird's own). Anything that keeps the check from running
    /// (no biometrics, no device passcode) answers no. With `remember`, the enrolled faces or
    /// fingers are noted, so adding one later stops it opening Songbird.
    static func biometricMatch(_ reason: String, remember: Bool = false) async -> Bool {
        let context = LAContext()
        context.localizedFallbackTitle = ""
        guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil) else { return false }
        let ok = (try? await context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason)) ?? false
        if ok, remember, let state = context.evaluatedPolicyDomainState {
            UserDefaults.standard.set(state, forKey: enrolledKey)
        }
        return ok
    }

    /// The faces or fingers enrolled are the ones noted when biometric unlock was turned on.
    static func biometricsUnchanged() -> Bool {
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil),
              let now = context.evaluatedPolicyDomainState,
              let noted = UserDefaults.standard.data(forKey: enrolledKey) else { return false }
        return now == noted
    }

    /// Biometric unlock is off: forget what was enrolled.
    static func forgetBiometrics() {
        UserDefaults.standard.removeObject(forKey: enrolledKey)
    }

    private static let enrolledKey = "appLockEnrolled"

    /// What the device unlocks with, in words ("Face ID").
    static var biometryName: String? {
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil) else { return nil }
        return switch context.biometryType {
        case .faceID: "Face ID"
        case .touchID: "Touch ID"
        case .opticID: "Optic ID"
        default: nil
        }
    }
}
