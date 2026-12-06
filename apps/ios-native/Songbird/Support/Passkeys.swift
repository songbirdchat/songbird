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
