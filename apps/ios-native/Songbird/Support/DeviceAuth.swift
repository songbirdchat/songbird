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
