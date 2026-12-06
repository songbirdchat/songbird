import AuthenticationServices
import SongbirdCore
import UIKit

/// Signs a passkey challenge with the platform authenticator (DEV-2's second factor).
@MainActor
enum Passkeys {
    static func assert(_ challenge: PasskeyChallenge) async throws -> PasskeyAssertion {
        let provider = ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier: challenge.rpId)
        let request = provider.createCredentialAssertionRequest(challenge: challenge.challenge)
        let credential = try await Run(request).perform()
        guard let a = credential as? ASAuthorizationPlatformPublicKeyCredentialAssertion else {
            throw CancellationError()
        }
        return PasskeyAssertion(
            credentialId: a.credentialID,
            authenticatorData: a.rawAuthenticatorData,
            clientDataJson: a.rawClientDataJSON,
            signature: a.signature
        )
    }

    /// Makes a passkey for this account with the platform authenticator (SET-8): the system's
    /// sheet, then what the server registers. Needs the app to be associated with the relying
    /// party's domain (`webcredentials:`, GAP-12); without it the system refuses.
    static func create(_ r: PasskeyRegistration) async throws -> (clientDataJson: Data, attestationObject: Data) {
        let provider = ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier: r.rpId)
        let request = provider.createCredentialRegistrationRequest(challenge: r.challenge, name: r.userName, userID: r.userId)
        let credential = try await Run(request).perform()
        guard let c = credential as? ASAuthorizationPlatformPublicKeyCredentialRegistration, let attestation = c.rawAttestationObject else {
            throw CancellationError()
        }
        return (c.rawClientDataJSON, attestation)
    }

    /// In words, a failure of the system's passkey sheet (as the NSH app says it).
    static func explain(_ error: Error) -> String? {
        if error is CancellationError { return nil }
        let e = error as NSError
        guard e.domain == ASAuthorizationError.errorDomain else { return nil }
        switch ASAuthorizationError.Code(rawValue: e.code) {
        case .canceled: return nil
        case .notHandled, .failed, .invalidResponse:
            return "The system refused the passkey. This version of Songbird may not be set up for passkeys yet."
        default: return "This device can't make or use passkeys."
        }
    }

    /// One authorization request, answered once.
    private final class Run: NSObject, ASAuthorizationControllerDelegate, ASAuthorizationControllerPresentationContextProviding {
        let request: ASAuthorizationRequest
        var done: CheckedContinuation<ASAuthorizationCredential, Error>?

        init(_ request: ASAuthorizationRequest) { self.request = request }

        func perform() async throws -> ASAuthorizationCredential {
            try await withCheckedThrowingContinuation { c in
                done = c
                let controller = ASAuthorizationController(authorizationRequests: [request])
                controller.delegate = self
                controller.presentationContextProvider = self
                controller.performRequests()
                objc_setAssociatedObject(controller, "run", self, .OBJC_ASSOCIATION_RETAIN)
            }
        }

        nonisolated func authorizationController(controller: ASAuthorizationController, didCompleteWithAuthorization authorization: ASAuthorization) {
            MainActor.assumeIsolated {
                done?.resume(returning: authorization.credential)
                done = nil
            }
        }

        nonisolated func authorizationController(controller: ASAuthorizationController, didCompleteWithError error: Error) {
            MainActor.assumeIsolated {
                done?.resume(throwing: error)
                done = nil
            }
        }

        nonisolated func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
            MainActor.assumeIsolated { keyWindow() ?? ASPresentationAnchor() }
        }
    }
}

/// The window in front.
@MainActor func keyWindow() -> UIWindow? {
    UIApplication.shared.connectedScenes
        .compactMap { $0 as? UIWindowScene }
        .flatMap(\.windows)
        .first { $0.isKeyWindow }
}
