import AVFoundation
import SongbirdCore
import SwiftUI

/// Where a sticker's sound comes from (D-0334).
enum SoundChoice: Hashable {
    case none, original, record, builtIn
}

/// A sticker's sound (D-0334): none, the clip's own audio, a recording (hold, at most 5 s) or
/// one of Songbird's sounds; then trimmed on its waveform. What's kept is checked by the core,
/// and only the checked bytes are ever played.
struct MakerSoundStep: View {
    /// The sticker, playing as it will.
    let art: Artwork?
    /// The clip's audio, when the sticker came from a clip that has some.
    let clipAudio: (url: URL, start: Double, length: Double)?
    /// Called with the checked sound, or nil for none.
    let done: (StickerSound?) -> Void
    let back: () -> Void
    var title = "Sound"
    var doneTitle = "Next"
    @State private var choice = SoundChoice.none
    @State private var sound: MonoSound?
    @State private var builtIn: BuiltInSound?
    @State private var window: ClosedRange<Double> = 0 ... 0
    @State private var recorder = SoundRecorder()
    @State private var working = false
    @State private var problem: String?
    @State private var replay = 0
    @State private var loadingOriginal = false
    /// Whether a finger is on the record button: recording starts only while it is.
    @State private var holding = false
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                ZStack {
                    Checkerboard(cell: 10).clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous)).opacity(0.5)
                    StickerArtView(key: nil, emoji: "", ready: art, sound: sound != nil, replay: replay).padding(12)
                }
                .frame(width: 168, height: 168)
                .padding(.top, 8)
                .onTapGesture { Task { await preview() } }
                .accessibilityLabel(sound == nil ? "Your sticker" : "Your sticker, with sound")
                .accessibilityHint(sound == nil ? "" : "Plays its sound")

                choices.padding(.top, 20)

                Group {
                    switch choice {
                    case .none:
                        Text("Stickers can carry a short sound. It plays once when someone taps the sticker, never by itself.")
                            .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                            .padding(.horizontal, 32).padding(.top, 24)
                    case .original:
                        if loadingOriginal {
                            ProgressView().padding(.top, 32)
                        } else if sound != nil {
                            trimmer
                        }
                    case .record:
                        if recorder.recording {
                            liveWave
                        } else if sound != nil {
                            trimmer
                        }
                        recordButton.padding(.top, 16)
                    case .builtIn:
                        builtInGrid
                        if sound != nil { trimmer }
                    }
                }
                .frame(maxWidth: .infinity)
                .animation(SBMotion.settle(reduce: reduce), value: choice)

                Spacer(minLength: 8)
                if let problem {
                    Banner(tone: .danger, icon: .alert, text: problem).padding(.horizontal, 16).padding(.bottom, 8)
                }
                Button { Task { await finish() } } label: {
                    HStack(spacing: 8) {
                        if working { ProgressView().tint(sb.onPrimary) }
                        Text(choice == .none || sound == nil ? "No sound" : doneTitle)
                    }
                }
                .buttonStyle(.sb(.primary))
                .disabled(working || recorder.recording)
                .padding(16)
            }
            .background(sb.bg.ignoresSafeArea())
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button { recorder.cancel(); back() } label: { Label("Back", image: Icon.back.rawValue) }
                }
            }
        }
        .onDisappear { recorder.cancel() }
        .onChange(of: recorder.capped) { _, capped in
            if capped { holding = false; Task { await stopRecording() } }
        }
    }

    // MARK: Choices

    private var choices: some View {
        HStack(spacing: 8) {
            chip("None", .none, icon: .close)
            if clipAudio != nil { chip("Original", .original, icon: .video) }
            chip("Record", .record, icon: .mic)
            chip("Sounds", .builtIn, icon: .sparkles)
        }
        .padding(.horizontal, 16)
    }

    private func chip(_ title: String, _ c: SoundChoice, icon: Icon) -> some View {
        Button {
            guard choice != c else { return }
            Haptic.selection()
            StickerSoundPlayer.shared.stop()
            choice = c
            sound = nil
            builtIn = nil
            problem = nil
            if c == .original { Task { await loadOriginal() } }
        } label: {
            VStack(spacing: 4) {
                Glyph(icon, size: 18)
                Text(title).font(.system(size: 12, weight: .medium))
            }
            .foregroundStyle(choice == c ? sb.onPrimary : sb.fg)
            .frame(maxWidth: .infinity, minHeight: 56)
            .background(choice == c ? sb.primary : sb.muted, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        }
        .buttonStyle(PressDim())
        .accessibilityAddTraits(choice == c ? .isSelected : [])
    }

    // MARK: Record

    private var recordButton: some View {
        let size: CGFloat = recorder.recording ? 84 : 72
        return VStack(spacing: 8) {
            Circle()
                .fill(recorder.recording ? sb.destructive : sb.primary)
                .frame(width: size, height: size)
                .overlay(Glyph(.mic, size: 28).foregroundStyle(.white))
                .overlay {
                    if recorder.recording {
                        Circle().trim(from: 0, to: recorder.elapsed / ClipLimits.soundSeconds)
                            .stroke(.white, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                            .rotationEffect(.degrees(-90))
                            .padding(4)
                    }
                }
                .scaleEffect(recorder.recording && !reduce ? 1 + CGFloat(recorder.level) * 0.08 : 1)
                .animation(reduce ? nil : .spring(response: 0.25, dampingFraction: 0.7), value: recorder.recording)
                .gesture(DragGesture(minimumDistance: 0)
                    .onChanged { _ in
                        guard !holding, !working else { return }
                        holding = true
                        Task { await startRecording() }
                    }
                    .onEnded { _ in
                        holding = false
                        Task { await stopRecording() }
                    })
                .accessibilityLabel(recorder.recording ? "Recording" : "Hold to record")
                .accessibilityAddTraits(.isButton)
                .accessibilityAction {
                    // VoiceOver: one activation starts, the next stops.
                    if recorder.recording {
                        holding = false
                        Task { await stopRecording() }
                    } else {
                        holding = true
                        Task { await startRecording() }
                    }
                }
            Text(recorder.recording ? String(format: "%.1f s of 5", recorder.elapsed) : sound == nil ? "Hold to record, up to 5 seconds" : "Hold to record again")
                .sbFont(.small).foregroundStyle(sb.mutedFg).monospacedDigit()
        }
    }

    private var liveWave: some View {
        HStack(alignment: .center, spacing: 2) {
            ForEach(Array(recorder.levels.suffix(60).enumerated()), id: \.offset) { _, l in
                Capsule().fill(sb.destructive).frame(width: 3, height: max(3, CGFloat(l) * 56))
            }
        }
        .frame(height: 64)
        .padding(.top, 16)
        .accessibilityHidden(true)
    }

    private func startRecording() async {
        guard await recorder.allowed() else {
            problem = "Songbird can't use the microphone. You can allow it in Settings."
            return
        }
        problem = nil
        // The finger may have lifted while the microphone was being asked for.
        guard holding, !recorder.recording else { return }
        if recorder.start() { Haptic.light() } else { problem = "Recording couldn't start." }
    }

    private func stopRecording() async {
        guard recorder.recording else { return }
        let got = await recorder.stop()
        Haptic.selection()
        if let got {
            set(got)
        } else {
            problem = "That was too short. Hold the button while you speak."
        }
    }

    // MARK: Built-in and original

    private var builtInGrid: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 4), spacing: 8) {
            ForEach(BuiltInSound.allCases) { b in
                Button {
                    Haptic.selection()
                    builtIn = b
                    set(b.make())
                    Task { await preview() }
                } label: {
                    VStack(spacing: 2) {
                        Text(b.emoji).font(.system(size: 24))
                        Text(b.title).font(.system(size: 11, weight: .medium)).lineLimit(1).minimumScaleFactor(0.8)
                    }
                    .foregroundStyle(sb.fg)
                    .frame(maxWidth: .infinity, minHeight: 60)
                    .background(builtIn == b ? sb.accent : sb.muted, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(builtIn == b ? sb.primary : .clear, lineWidth: 2))
                }
                .buttonStyle(PressDim())
                .accessibilityLabel(b.title)
                .accessibilityAddTraits(builtIn == b ? .isSelected : [])
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 16)
    }

    private func loadOriginal() async {
        guard let a = clipAudio else { return }
        loadingOriginal = true
        defer { loadingOriginal = false }
        guard let got = await MonoSound.read(a.url, start: a.start, length: a.length), choice == .original else {
            if choice == .original { problem = "The clip's sound couldn't be read." }
            return
        }
        set(got)
    }

    private func set(_ s: MonoSound) {
        sound = s
        window = 0 ... min(s.seconds, ClipLimits.soundSeconds)
        problem = nil
    }

    // MARK: Trim

    private var trimmer: some View {
        VStack(spacing: 8) {
            if let s = sound {
                SoundTrimmer(sound: s, window: $window)
                    .frame(height: 64)
                    .padding(.horizontal, 16)
                HStack {
                    Text(String(format: "%.1f s", window.upperBound - window.lowerBound)).font(.system(size: 13, weight: .semibold).monospacedDigit()).foregroundStyle(sb.mutedFg)
                    Spacer()
                    Button { Task { await preview() } } label: { Label("Play", image: Icon.play.rawValue) }
                        .buttonStyle(.sb(.secondary, .small, fill: false))
                }
                .padding(.horizontal, 16)
            }
        }
        .padding(.top, 16)
    }

    /// The trimmed sound, made into AAC and checked by the core.
    private func checked() async throws -> StickerSound? {
        guard let s = sound, let core = AppModel.shared.core else { return nil }
        let part = s.trimmed(window.lowerBound, window.upperBound)
        guard let aac = await Task.detached(priority: .userInitiated, operation: { part.aac() }).value else {
            throw SoundProblem.unwritable
        }
        return try await core.checkStickerSound(sound: aac)
    }

    private func preview() async {
        replay &+= 1
        guard sound != nil else { return }
        do {
            if let c = try await checked() { StickerSoundPlayer.shared.play(c.m4a) }
        } catch {
            problem = explain(error)
        }
    }

    private func finish() async {
        StickerSoundPlayer.shared.stop()
        guard choice != .none, sound != nil else { done(nil); return }
        working = true
        defer { working = false }
        do {
            done(try await checked())
        } catch {
            problem = explain(error)
        }
    }

    enum SoundProblem: LocalizedError {
        case unwritable
        var errorDescription: String? { "The sound couldn't be prepared. Try again." }
    }
}

/// A sound's waveform with the part kept between two handles (at most 5 s).
struct SoundTrimmer: View {
    let sound: MonoSound
    @Binding var window: ClosedRange<Double>
    @State private var bars: [Float] = []
    @State private var from: ClosedRange<Double>?
    @Environment(\.sb) private var sb

    var body: some View {
        GeometryReader { g in
            let w = g.size.width
            let perSecond = w / max(sound.seconds, 0.01)
            let x0 = window.lowerBound * perSecond, x1 = window.upperBound * perSecond
            ZStack(alignment: .leading) {
                HStack(alignment: .center, spacing: 2) {
                    ForEach(Array(bars.enumerated()), id: \.offset) { i, b in
                        let x = CGFloat(i) / CGFloat(max(bars.count, 1)) * w
                        Capsule().fill(x >= x0 && x <= x1 ? sb.primary : sb.mutedFg.opacity(0.35))
                            .frame(width: 2, height: max(3, CGFloat(b) * g.size.height * 0.9))
                    }
                }
                .frame(width: w, height: g.size.height)
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .strokeBorder(sb.primary, lineWidth: 2)
                    .frame(width: max(12, x1 - x0), height: g.size.height)
                    .offset(x: x0)
                    .contentShape(Rectangle())
                    .gesture(DragGesture(minimumDistance: 1).onChanged { v in
                        let f = from ?? window
                        if from == nil { from = f }
                        let len = f.upperBound - f.lowerBound
                        let s = min(max(0, f.lowerBound + v.translation.width / perSecond), sound.seconds - len)
                        window = s ... s + len
                    }.onEnded { _ in from = nil; Haptic.selection() })
                handle(x0, height: g.size.height) { dx in
                    let f = from ?? window
                    if from == nil { from = f }
                    let s = min(max(0, f.lowerBound + dx / perSecond), f.upperBound - 0.3)
                    window = max(s, f.upperBound - ClipLimits.soundSeconds) ... f.upperBound
                }
                handle(x1, height: g.size.height) { dx in
                    let f = from ?? window
                    if from == nil { from = f }
                    let e = max(min(sound.seconds, f.upperBound + dx / perSecond), f.lowerBound + 0.3)
                    window = f.lowerBound ... min(e, f.lowerBound + ClipLimits.soundSeconds)
                }
            }
            .onAppear { bars = sound.waveform(Int(w / 4)) }
            .onChange(of: sound) { _, s in bars = s.waveform(Int(w / 4)) }
        }
        .accessibilityElement()
        .accessibilityLabel("Part of the sound")
        .accessibilityValue(String(format: "From %.1f to %.1f seconds", window.lowerBound, window.upperBound))
    }

    private func handle(_ x: CGFloat, height: CGFloat, drag: @escaping (CGFloat) -> Void) -> some View {
        Capsule().fill(sb.primary).frame(width: 6, height: height + 8)
            .frame(width: 28, height: height + 8)
            .contentShape(Rectangle())
            .offset(x: x - 14)
            .gesture(DragGesture(minimumDistance: 1).onChanged { v in drag(v.translation.width) }.onEnded { _ in from = nil; Haptic.selection() })
    }
}
