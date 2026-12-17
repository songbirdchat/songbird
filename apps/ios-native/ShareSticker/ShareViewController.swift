import UIKit
import UniformTypeIdentifiers

/// "Make a sticker" in the share sheet (D-0345): a picture, GIF or video shared from another
/// app is copied, as it is, into the app group's private folder, and Songbird opens on its
/// sticker maker with it. Nothing is read, decoded or sent here; the app takes the file and
/// removes it.
final class ShareViewController: UIViewController {
    private static let group = "group.chat.songbird.app"
    /// Pictures and GIFs up to 20 MiB, as the maker takes; a video up to 200 MiB (only its best
    /// 5 seconds are used).
    private static let pictureBytes = 20 * 1024 * 1024
    private static let videoBytes = 200 * 1024 * 1024

    private let label = UILabel()
    private var started = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        let spinner = UIActivityIndicatorView(style: .medium)
        spinner.startAnimating()
        label.text = "Opening Songbird…"
        label.font = .preferredFont(forTextStyle: .body)
        label.adjustsFontForContentSizeCategory = true
        label.textColor = .secondaryLabel
        label.numberOfLines = 0
        label.textAlignment = .center
        let stack = UIStackView(arrangedSubviews: [spinner, label])
        stack.axis = .vertical
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            stack.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            stack.leadingAnchor.constraint(greaterThanOrEqualTo: view.leadingAnchor, constant: 24),
        ])
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !started else { return }
        started = true
        Task { await take() }
    }

    private func take() async {
        let providers = (extensionContext?.inputItems as? [NSExtensionItem] ?? []).flatMap { $0.attachments ?? [] }
        // A GIF before a picture (a GIF is a picture too), a picture before a video.
        let order: [(UTType, Int)] = [(.gif, Self.pictureBytes), (.image, Self.pictureBytes), (.movie, Self.videoBytes)]
        for (type, limit) in order {
            guard let p = providers.first(where: { $0.hasItemConformingToTypeIdentifier(type.identifier) }) else { continue }
            if let name = await copy(p, type: type, limit: limit) {
                open(URL(string: "songbird://make-sticker?file=\(name)")!)
                extensionContext?.completeRequest(returningItems: nil)
                return
            }
            fail("That file couldn't be read, or is too big for a sticker.")
            return
        }
        fail("Songbird makes stickers from pictures, GIFs and videos.")
    }

    /// The shared file, copied into the app group as `<uuid>.<ext>`; its name, or nil.
    private func copy(_ p: NSItemProvider, type: UTType, limit: Int) async -> String? {
        guard let folder = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: Self.group)?
            .appendingPathComponent("SharedStickers", isDirectory: true) else { return nil }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return await withCheckedContinuation { (done: CheckedContinuation<String?, Never>) in
            _ = p.loadFileRepresentation(for: type) { url, _, _ in
                guard let url else { done.resume(returning: nil); return }
                let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? Int.max
                guard size <= limit else { done.resume(returning: nil); return }
                let ext = url.pathExtension.isEmpty ? (type.preferredFilenameExtension ?? "bin") : url.pathExtension.lowercased()
                let name = UUID().uuidString + "." + ext.filter { $0.isLetter || $0.isNumber }.prefix(5)
                do {
                    try FileManager.default.copyItem(at: url, to: folder.appendingPathComponent(name))
                    done.resume(returning: name)
                } catch {
                    done.resume(returning: nil)
                }
            }
        }
    }

    private func fail(_ text: String) {
        label.text = text
        Task {
            try? await Task.sleep(for: .seconds(2))
            extensionContext?.cancelRequest(withError: CocoaError(.fileReadUnknown))
        }
    }

    /// Opens Songbird: a share extension has no `open`, so the app object found along the
    /// responder chain is asked to, by its public method.
    private func open(_ url: URL) {
        let selector = NSSelectorFromString("openURL:options:completionHandler:")
        var responder: UIResponder? = self
        while let r = responder {
            if r.responds(to: selector), r.isKind(of: NSClassFromString("UIApplication")!) {
                typealias Open = @convention(c) (AnyObject, Selector, NSURL, NSDictionary, AnyObject?) -> Void
                let call = unsafeBitCast(r.method(for: selector), to: Open.self)
                call(r, selector, url as NSURL, NSDictionary(), nil)
                return
            }
            responder = r.next
        }
    }
}
