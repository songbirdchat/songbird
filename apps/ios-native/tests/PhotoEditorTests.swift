import XCTest
import SwiftUI
import SongbirdCore
@testable import Songbird

@MainActor final class PhotoEditorTests: XCTestCase {
    func testPixelPreviewDependsOnlyOnLookAndFirstFrame() {
        var edit = PhotoRecipe()
        let original = PhotoPreviewRequest(edit)
        edit.crop.turns = 1
        edit.strokes.append(.init(brush: .pen, color: 2, width: 0.1, points: [.zero]))
        edit.labels.append(.init(text: "Hello", position: .zero, color: 1, size: 0.05))
        edit.exportHD = true
        edit.selection = 0..<4
        XCTAssertEqual(PhotoPreviewRequest(edit), original)
        edit.selection = 1..<4
        let trimmed = PhotoPreviewRequest(edit)
        XCTAssertNotEqual(trimmed, original)
        edit.selection = 1..<3
        XCTAssertEqual(PhotoPreviewRequest(edit), trimmed)
        edit.brightness = 0.2
        let adjusted = PhotoPreviewRequest(edit)
        XCTAssertNotEqual(adjusted, trimmed)
        edit.filter = .cool
        XCTAssertNotEqual(PhotoPreviewRequest(edit), adjusted)
    }

    func testQualitySwitchUsesOriginalPixels() async throws {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let large = UIGraphicsImageRenderer(size: .init(width: 2000, height: 200), format: format).image { context in
            UIColor.blue.setFill()
            context.fill(.init(x: 0, y: 0, width: 2000, height: 200))
        }
        let bytes = try XCTUnwrap(large.pngData())
        var inputs = PhotoInputs()
        inputs.keep(bytes, at: 1)
        XCTAssertNil(inputs[0])
        let source = try XCTUnwrap(inputs[1])
        let standard = await PhotoRecipe().export(source, hd: false)
        let high = await PhotoRecipe().export(source, hd: true)
        XCTAssertEqual(standard?.width, 1600)
        XCTAssertEqual(high?.width, 2000)
    }

    func testPickerPreparationRespectsQualityAndCancellation() async throws {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let image = UIGraphicsImageRenderer(size: .init(width: 720, height: 2400), format: format)
            .jpegData(withCompressionQuality: 0.9) { context in
                UIColor.systemTeal.setFill()
                context.fill(.init(x: 0, y: 0, width: 720, height: 2400))
            }
        let standard = await Outgoing.preparePhoto(image, hd: false)
        XCTAssertEqual(standard?.width, 480)
        XCTAssertEqual(standard?.height, 1600)
        XCTAssertEqual(standard?.mime, "image/jpeg")
        let high = await Outgoing.preparePhoto(image, hd: true)
        XCTAssertEqual(high?.height, 2400)
        let bad = await Outgoing.preparePhoto(Data([0, 1, 2]), hd: false)
        XCTAssertNil(bad)
        let task = Task { await Outgoing.preparePhoto(image, hd: true) }
        task.cancel()
        let cancelled = await task.value
        XCTAssertNil(cancelled)
    }

    func testTrimmedExportAndReimportPreserveAnimation() async throws {
        let input = NSMutableData()
        let dest = try XCTUnwrap(CGImageDestinationCreateWithData(input, "com.compuserve.gif" as CFString, 4, nil))
        for i in 0..<4 {
            let frame = try XCTUnwrap(artwork().cgImage)
            CGImageDestinationAddImage(dest, frame, [
                kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFDelayTime: Double(i + 1) / 10]
            ] as CFDictionary)
        }
        XCTAssertTrue(CGImageDestinationFinalize(dest))
        var edits = PhotoRecipe(filter: .mono)
        edits.selection = 1..<3
        let output = await edits.export(input as Data, hd: false)
        let file = try XCTUnwrap(output)
        XCTAssertTrue(file.gif)
        let strip = await PhotoGIF.strip(file.bytes)
        let delays = try XCTUnwrap(strip?.delays)
        XCTAssertEqual(delays.count, 2)
        XCTAssertEqual(delays.reduce(0, +), 0.5, accuracy: 0.01)
        let reimport = await Outgoing.preparePhoto(file.bytes, hd: false)
        XCTAssertEqual(reimport?.bytes, file.bytes)
        XCTAssertEqual(reimport?.gif, true)
        let stop = Task { await edits.export(input as Data, hd: true) }
        stop.cancel()
        let cancelled = await stop.value
        XCTAssertNil(cancelled)
    }

    func testUndoAndRedo() {
        var edits = PhotoHistory()
        edits.begin()
        edits.current.crop.zoom = 2
        edits.current.crop.zoom = 4
        edits.finish()
        edits.undo()
        XCTAssertEqual(edits.current, PhotoRecipe())
        XCTAssertFalse(edits.canUndo)
        edits.redo()
        XCTAssertEqual(edits.current.crop.zoom, 4)
        edits.undo()
        edits.change { $0.filter = .chrome }
        XCTAssertFalse(edits.canRedo)
    }

    func testRotatedCropAndMarkCoordinates() throws {
        let photo = artwork()
        var recipe = PhotoRecipe()
        recipe.crop.turns = 1
        let rotated = try XCTUnwrap(recipe.render(photo, maxSide: 480))
        XCTAssertEqual(rotated.size, CGSize(width: 480, height: 384))
        recipe.crop.flipped = true
        recipe.crop.zoom = 2.4
        recipe.crop.degrees = 25
        recipe.crop.offset = .init(width: 0.1, height: -0.3)
        for i in StoryCrop.ratios.indices {
            recipe.crop.preset = i
            let area = recipe.crop.fit(photo.size, in: CGSize(width: 340, height: 390))
            let t = recipe.transform(photo.size, area)
            for x in [0, area.width] {
                for y in [0, area.height] {
                    let source = CGPoint(x: x, y: y).applying(t.inverted())
                    XCTAssertTrue((-0.001...1.001).contains(source.x))
                    XCTAssertTrue((-0.001...1.001).contains(source.y))
                    XCTAssertEqual(source.applying(t).x, x, accuracy: 0.0001)
                    XCTAssertEqual(source.applying(t).y, y, accuracy: 0.0001)
                }
            }
        }
    }

    func testFiltersAndBurnedInMarks() throws {
        let source = artwork()
        let outputs = try PhotoRecipe.Filter.allCases.map { filter in
            try XCTUnwrap(PhotoRecipe(filter: filter).render(source, maxSide: 128)?.pngData())
        }
        XCTAssertEqual(Set(outputs).count, outputs.count)
        var recipe = PhotoRecipe()
        recipe.crop.flipped = true
        recipe.strokes = [.init(brush: .blackout, color: 2, width: 0.12,
                                points: [.init(x: 0.25, y: 0.3), .init(x: 0.25, y: 0.7)])]
        let image = try XCTUnwrap(recipe.render(source, maxSide: 100)?.cgImage)
        func pixel(_ x: Int) throws -> [UInt8] {
            var rgba = [UInt8](repeating: 0, count: 4)
            let one = try XCTUnwrap(image.cropping(to: CGRect(x: x, y: 50, width: 1, height: 1)))
            let ctx = try XCTUnwrap(CGContext(data: &rgba, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                                              space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
            ctx.draw(one, in: CGRect(x: 0, y: 0, width: 1, height: 1))
            return rgba
        }
        XCTAssertEqual(try pixel(60), [0, 0, 0, 255])
        XCTAssertNotEqual(try pixel(20), [0, 0, 0, 255])
    }

    func testCleanExportAndAlbumRevert() async throws {
        let bytes = NSMutableData()
        let writer = try XCTUnwrap(CGImageDestinationCreateWithData(bytes, "public.jpeg" as CFString, 1, nil))
        let original = try XCTUnwrap(artwork().cgImage)
        CGImageDestinationAddImage(writer, original, [
            kCGImagePropertyOrientation: 6,
            kCGImagePropertyTIFFDictionary: [kCGImagePropertyTIFFArtist: "Private camera"],
            kCGImagePropertyGPSDictionary: [kCGImagePropertyGPSLatitude: 30, kCGImagePropertyGPSLatitudeRef: "N"]
        ] as CFDictionary)
        XCTAssertTrue(CGImageDestinationFinalize(writer))
        let data = bytes as Data
        XCTAssertEqual(PhotoRecipe.decode(data)?.size, CGSize(width: 600, height: 480))
        var recipe = PhotoRecipe()
        recipe.crop.preset = 3
        recipe.labels = [.init(text: "🌊", position: .init(x: 0.5, y: 0.5), color: 0, size: 0.2)]
        let result = await recipe.export(data, hd: false)
        let file = try XCTUnwrap(result)
        XCTAssertEqual(file.width, 480)
        XCTAssertEqual(file.height, 480)
        let src = try XCTUnwrap(CGImageSourceCreateWithData(file.bytes as CFData, nil))
        let props = try XCTUnwrap(CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any])
        XCTAssertNil(props[kCGImagePropertyGPSDictionary])
        XCTAssertNil((props[kCGImagePropertyTIFFDictionary] as? [CFString: Any])?[kCGImagePropertyTIFFArtist])
        let first = try XCTUnwrap(Outgoing.photo(data, hd: false))
        var album = [PhotoDraft(original: first), PhotoDraft(original: first)]
        album[1].apply(recipe, file)
        XCTAssertEqual(album[1].file.bytes, file.bytes)
        XCTAssertEqual(album[1].original.bytes, first.bytes)
        XCTAssertEqual(album[0].file.bytes, first.bytes)
        album[1].revert()
        XCTAssertEqual(album[1].file.bytes, first.bytes)
        XCTAssertEqual(album[1].recipe, PhotoRecipe())
        let bad = await recipe.export(Data([0, 1, 2]), hd: false)
        XCTAssertNil(bad)
    }

    func testCloseTargetsOnlyItsOwnerAndPreservesChangesUntilConfirmed() {
        var preview = PhotoCloseState()
        var editor = PhotoCloseState()
        var showingPreview = true
        var showingEditor = true
        editor.request(changed: false, busy: false) { showingEditor = false }
        XCTAssertFalse(showingEditor)
        XCTAssertTrue(showingPreview)
        XCTAssertFalse(editor.confirming)
        preview.request(changed: true, busy: false) { showingPreview = false }
        XCTAssertTrue(showingPreview)
        XCTAssertTrue(preview.confirming)
        preview.confirming = false // Keep editing
        preview.request(changed: true, busy: true) { showingPreview = false }
        XCTAssertTrue(showingPreview)
        XCTAssertFalse(preview.confirming)
        preview.request(changed: true, busy: false) { showingPreview = false }
        preview.request(changed: true, busy: false, confirmed: true) { showingPreview = false }
        XCTAssertFalse(showingPreview)
        XCTAssertFalse(preview.confirming)
    }

    /// The whole sheet can pass a "not blank" check with Cancel and Send off screen.
    /// Use a small, keyboard-height viewport and inspect the rendered controls.
    func testCompactEditorKeepsActionsAndPhotoInBounds() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let previous = scene.keyWindow
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true; window.rootViewController = nil; previous?.makeKeyAndVisible() }
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let image = UIGraphicsImageRenderer(size: CGSize(width: 128, height: 900), format: format).image { context in
            UIColor.red.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 128, height: 900))
        }
        let bytes = try XCTUnwrap(image.pngData())
        let file = try XCTUnwrap(Outgoing.photo(bytes, hd: false))
        func check(_ view: some View, theme: SBTheme, full: Bool = false,
                   file: StaticString = #filePath, line: UInt = #line) async throws {
            let size = CGSize(width: 320, height: full ? 680 : 290)
            let content = view.environment(\.scenePhase, .active)
                .environment(\.sb, theme)
                .environment(\.colorScheme, theme.dark ? .dark : .light)
                .environment(\.dynamicTypeSize, full ? .large : .accessibility3)
                .frame(width: size.width, height: size.height).clipped()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            let host = UIHostingController(rootView: content)
            host.safeAreaRegions = []
            window.rootViewController = host
            window.makeKeyAndVisible()
            host.view.layoutIfNeeded()
            try await Task.sleep(for: .milliseconds(500))
            let rect = CGRect(origin: CGPoint(x: host.view.bounds.midX - size.width / 2,
                                              y: host.view.bounds.midY - size.height / 2), size: size)
            let snapshot = UIGraphicsImageRenderer(size: size, format: format).image { _ in
                XCTAssertTrue(host.view.drawHierarchy(in: host.view.bounds.offsetBy(dx: -rect.minX, dy: -rect.minY),
                                                        afterScreenUpdates: true))
            }
            let pixels = try XCTUnwrap(snapshot.cgImage)
            let context = try XCTUnwrap(CGContext(data: nil, width: pixels.width, height: pixels.height,
                bitsPerComponent: 8, bytesPerRow: pixels.width * 4, space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue))
            context.draw(pixels, in: CGRect(origin: .zero, size: size))
            let data = try XCTUnwrap(context.data).assumingMemoryBound(to: UInt8.self)
            func rgb(_ color: Color) -> (Int, Int, Int) {
                var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
                XCTAssertTrue(UIColor(color).getRed(&r, green: &g, blue: &b, alpha: &a))
                return (Int(r * 255), Int(g * 255), Int(b * 255))
            }
            let ink = rgb(theme.onSecondary), fill = rgb(theme.primary), page = rgb(theme.bg)
            var close = 0, primary = 0, photo = 0, background = 0
            for y in 0..<pixels.height {
                for x in 0..<pixels.width {
                    let i = (y * pixels.width + x) * 4
                    let (r, g, b) = (data[i], data[i + 1], data[i + 2])
                    func matches(_ expected: (Int, Int, Int)) -> Bool {
                        abs(Int(r) - expected.0) < 14 && abs(Int(g) - expected.1) < 14 && abs(Int(b) - expected.2) < 14
                    }
                    if x < 8 && matches(page) { background += 1 }
                    if x < 60 && y < 54 && matches(ink) { close += 1 }
                    if x > 248 && y > pixels.height - 62 && matches(fill) { primary += 1 }
                    if y > 48 && y < pixels.height - 52 && r > 210 && g < 50 && b < 50 { photo += 1 }
                }
            }
            XCTAssertGreaterThan(background, 300, "Sheet ignores theme", file: file, line: line)
            XCTAssertGreaterThan(close, 10, "Cancel is missing", file: file, line: line)
            XCTAssertGreaterThan(primary, 300, "Send or Done is missing", file: file, line: line)
            let minimumPhotoPixels = full ? 14_000 : 100
            XCTAssertGreaterThan(photo, minimumPhotoPixels, "Photo has no usable canvas", file: file, line: line)
            if close <= 10 || primary <= 300 || photo <= minimumPhotoPixels {
                let attachment = XCTAttachment(image: snapshot)
                attachment.lifetime = .keepAlways
                add(attachment)
            }
        }
        let crop = ChatPhotoEditor(data: bytes, hd: false, initial: PhotoRecipe(), tool: .crop) { _, _ in }
        for dark in [false, true] {
            for contrast in [false, true] {
                var theme = SBTheme.make(dark: dark, highContrast: contrast)
                theme.tint = dark ? 5 : 1
                try await check(PhotoSendPreview(files: [file, file], cancel: {}, send: { _, _ in }), theme: theme)
                try await check(crop, theme: theme)
            }
        }
        try await check(crop, theme: .make(dark: false, highContrast: false), full: true)
    }

    /// Render each tool in a real host window with synthetic, account-free content.
    func testPhotoEditorViews() async throws {
        let bytes = try XCTUnwrap(artwork().pngData())
        let file = try XCTUnwrap(Outgoing.photo(bytes, hd: false))
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let previous = scene.keyWindow
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true; window.rootViewController = nil; previous?.makeKeyAndVisible() }
        func capture(_ title: String, _ view: some View) async throws {
            let host = UIHostingController(rootView: view.environment(\.scenePhase, .active))
            window.rootViewController = host
            window.makeKeyAndVisible()
            host.view.layoutIfNeeded()
            try await Task.sleep(for: .milliseconds(500))
            let bounds = host.view.bounds
            XCTAssertGreaterThan(bounds.width, 0)
            let snapshot = UIGraphicsImageRenderer(bounds: bounds).image { _ in
                XCTAssertTrue(host.view.drawHierarchy(in: bounds, afterScreenUpdates: true))
            }
            let pixels = try XCTUnwrap(snapshot.cgImage)
            let sample = try XCTUnwrap(CGContext(data: nil, width: 16, height: 16, bitsPerComponent: 8,
                                                  bytesPerRow: 16, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0))
            sample.draw(pixels, in: CGRect(x: 0, y: 0, width: 16, height: 16))
            let brightness = try XCTUnwrap(sample.data).assumingMemoryBound(to: UInt8.self)
            XCTAssertTrue((0..<256).contains { brightness[$0] > 80 }, "Blank editor preview")
            let attachment = XCTAttachment(image: snapshot)
            attachment.name = title
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        try await capture("preview", PhotoSendPreview(files: [file], cancel: {}, send: { _, _ in }))
        var custom = SBTheme.make(dark: true, highContrast: false)
        custom.tint = 5
        try await capture("preview-dark", PhotoSendPreview(files: [file, file], cancel: {}, send: { _, _ in })
            .environment(\.sb, custom).environment(\.colorScheme, .dark))
        try await capture("crop-contrast", ChatPhotoEditor(data: bytes, hd: true, initial: .init(), tool: .crop) { _, _ in }
            .environment(\.sb, SBTheme.make(dark: true, highContrast: true)).environment(\.colorScheme, .dark))
        let entry = MessageEntry(
            chat: Data(repeating: 1, count: 16), author: Data(repeating: 2, count: 16), id: Data(repeating: 3, count: 16),
            mine: true, sentMs: 100, storedMs: 100, status: .sent,
            body: .image(caption: "Golden hour ✨", name: "test.jpg", width: 480, height: 600, gif: false, blurhash: ""),
            replyAuthor: nil, replyId: nil, replyStory: nil, replyText: "", reactions: [], reacted: [], starred: false, pinned: false,
            forwarded: false, downloaded: true, removed: false, edited: false, album: nil, albumIndex: 0, albumCount: 0, files: 1)
        try await capture("caption", MediaRevisionSheet(request: .init(message: entry, mode: .caption)) { _ in })
        let animation = NSMutableData()
        let writer = try XCTUnwrap(CGImageDestinationCreateWithData(animation, "com.compuserve.gif" as CFString, 3, nil))
        for filter in [PhotoRecipe.Filter.none, .film, .chrome] {
            let frame = try XCTUnwrap(PhotoRecipe(filter: filter).render(artwork(), maxSide: 480)?.cgImage)
            CGImageDestinationAddImage(writer, frame, [
                kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFDelayTime: 0.3]
            ] as CFDictionary)
        }
        XCTAssertTrue(CGImageDestinationFinalize(writer))
        try await capture("trim", ChatPhotoEditor(data: animation as Data, hd: false, initial: PhotoRecipe(), tool: .trim) { _, _ in })
        var recipe = PhotoRecipe()
        for tool in [ChatPhotoEditor.Tool.filters, .crop, .adjust, .draw, .text] {
            if tool == .text {
                recipe.labels = [.init(text: "Golden hour ✨", position: .init(x: 0.5, y: 0.16), color: 0, size: 0.084)]
                recipe.strokes = [.init(brush: .pen, color: 0, width: 0.009,
                                        points: [.init(x: 0.27, y: 0.23), .init(x: 0.43, y: 0.215), .init(x: 0.63, y: 0.21)])]
            }
            try await capture(tool.rawValue, ChatPhotoEditor(data: bytes, hd: true, initial: recipe, tool: tool) { _, _ in })
        }
    }

    private func artwork() -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: .init(width: 480, height: 600), format: format).image { renderer in
            let ctx = renderer.cgContext
            let colors = [0x273b85, 0xb879b6, 0xff9f73, 0xffd88f, 0x51abb5, 0x12315d]
            func color(_ rgb: Int) -> CGColor {
                UIColor(red: CGFloat(rgb >> 16) / 255, green: CGFloat((rgb >> 8) & 255) / 255,
                        blue: CGFloat(rgb & 255) / 255, alpha: 1).cgColor
            }
            let sky = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors.map(color) as CFArray,
                                 locations: [0, 0.23, 0.42, 0.56, 0.76, 1])!
            ctx.drawLinearGradient(sky, start: .zero, end: CGPoint(x: 0, y: 600), options: [])
            ctx.setFillColor(color(0xffedb5))
            ctx.fillEllipse(in: CGRect(x: 246, y: 187, width: 112, height: 112))
            func shape(_ rgb: Int, _ points: [(Int, Int)]) {
                ctx.setFillColor(color(rgb))
                ctx.beginPath()
                for (i, p) in points.enumerated() {
                    let point = CGPoint(x: p.0, y: p.1)
                    if i == 0 { ctx.move(to: point) } else { ctx.addLine(to: point) }
                }
                ctx.fillPath()
            }
            shape(0xb36283, [(0, 335), (0, 248), (66, 223), (196, 303), (284, 269), (321, 289), (480, 208), (480, 335)])
            shape(0x71447a, [(0, 342), (0, 182), (46, 210), (73, 249), (111, 255), (252, 342)])
            shape(0x493969, [(480, 359), (480, 244), (435, 264), (398, 306), (240, 359)])
            shape(0x313462, [(0, 391), (0, 270), (55, 295), (126, 374), (179, 391)])
            ctx.setFillColor(color(0xffecc8))
            for i in 0..<38 {
                let x = 299 + (i*37 % 80) - 40
                ctx.fill(CGRect(x: x, y: 344 + i * 6, width: 4 + i * 43 % 44, height: 2))
            }
            shape(0xffebce, [(221, 404), (221, 308), (181, 404)])
            shape(0xff986d, [(225, 404), (225, 338), (251, 404)])
            shape(0x112440, [(165, 409), (263, 409), (246, 422), (181, 422)])
            shape(0x172046, [(0, 600), (0, 538), (164, 565), (228, 600)])
            shape(0x172046, [(197, 600), (318, 562), (366, 514), (480, 480), (480, 600)])
        }
    }
}
