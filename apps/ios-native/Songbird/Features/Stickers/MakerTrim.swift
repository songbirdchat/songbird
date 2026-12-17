import AVFoundation
import SwiftUI

/// Trimming a clip to a sticker (D-0345): the part chosen plays on a loop above a strip of its
/// frames; the window (3 s at first, 5 s at most) is dragged by its middle or stretched by its
/// ends. Next takes that part's frames.
struct MakerTrim: View {
    let clip: VideoClip
    let cancel: () -> Void
    let done: (_ start: Double, _ length: Double) -> Void
    @State private var start = 0.0
    @State private var length = ClipLimits.defaultLength
    @State private var strip: [UIImage] = []
    @State private var player = AVPlayer()
    @State private var observer: Any?
    @State private var working = false
    @State private var dragStart: (start: Double, length: Double)?
    @State private var muted = true
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    private var maxLength: Double { min(ClipLimits.maxLength, clip.duration) }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Button("Cancel", action: cancel).foregroundStyle(.white).padding(.horizontal, 12).frame(height: 44)
                Spacer()
                Text("Trim").font(.headline).foregroundStyle(.white)
                Spacer()
                Button {
                    working = true
                    player.pause()
                    done(start, length)
                } label: {
                    HStack(spacing: 6) {
                        if working { ProgressView().tint(sb.onPrimary) }
                        Text("Next")
                    }
                }
                .buttonStyle(.sb(.primary, .small, fill: false))
                .disabled(working)
                .padding(.trailing, 12)
            }
            .padding(.top, 4)

            PlayerLayer(player: player)
                .aspectRatio(clip.size.width > 0 ? clip.size.width / max(clip.size.height, 1) : 1, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                .padding(16)
                .frame(maxHeight: .infinity)
                .overlay(alignment: .bottomTrailing) {
                    if clip.hasAudio {
                        Button {
                            muted.toggle()
                            player.isMuted = muted
                            Haptic.selection()
                        } label: {
                            Group {
                                // Songbird has no muted speaker glyph; the system's stands in.
                                if muted { Image(systemName: "speaker.slash").font(.system(size: 16)) } else { Glyph(.volume, size: 18) }
                            }
                            .foregroundStyle(.white)
                            .frame(width: 40, height: 40)
                                .background(.black.opacity(0.45), in: Circle())
                        }
                        .buttonStyle(PressDim())
                        .padding(28)
                        .accessibilityLabel(muted ? "Sound off" : "Sound on")
                    }
                }
                .accessibilityLabel("The part of the clip you chose, playing")

            VStack(spacing: 10) {
                Text(String(format: "%.1f s", length)).font(.system(size: 15, weight: .semibold).monospacedDigit()).foregroundStyle(.white)
                    .accessibilityLabel(String(format: "%.1f seconds chosen", length))
                GeometryReader { g in stripView(g.size.width) }
                    .frame(height: 56)
                Text("Drag the frame to choose the moment; pull its ends to make it shorter or longer, up to 5 seconds.")
                    .sbFont(.small).foregroundStyle(.white.opacity(0.65)).multilineTextAlignment(.center)
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 20)
        }
        .background(Color(white: 0.08).ignoresSafeArea())
        .environment(\.colorScheme, .dark)
        .task {
            length = min(ClipLimits.defaultLength, clip.duration)
            player.replaceCurrentItem(with: AVPlayerItem(url: clip.url))
            player.isMuted = true
            player.actionAtItemEnd = .none
            // The chosen part plays round and round.
            observer = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 30), queue: .main) { t in
                MainActor.assumeIsolated {
                    if t.seconds >= start + length - 0.02 || t.seconds < start - 0.1 { seek(start) }
                }
            }
            player.play()
            strip = await clip.strip(count: 10, height: 56)
        }
        .onDisappear {
            player.pause()
            if let observer { player.removeTimeObserver(observer) }
        }
    }

    private func seek(_ t: Double) {
        player.seek(to: CMTime(seconds: t, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
    }

    private func stripView(_ width: CGFloat) -> some View {
        let perSecond = width / max(clip.duration, 0.01)
        let x = start * perSecond
        let w = max(24, length * perSecond)
        return ZStack(alignment: .leading) {
            HStack(spacing: 0) {
                ForEach(Array(strip.enumerated()), id: \.offset) { _, image in
                    Image(uiImage: image).resizable().scaledToFill()
                        .frame(width: width / CGFloat(max(strip.count, 1)), height: 56)
                        .clipped()
                }
            }
            .frame(width: width, height: 56, alignment: .leading)
            .background(Color.white.opacity(0.08))
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            // Outside the window, dimmed.
            Rectangle().fill(.black.opacity(0.55)).frame(width: max(0, x), height: 56)
            Rectangle().fill(.black.opacity(0.55)).frame(width: max(0, width - x - w), height: 56).offset(x: x + w)
            // The window: drag its middle to move it, its ends to stretch it.
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(sb.primary, lineWidth: 3)
                .frame(width: w, height: 56)
                .contentShape(Rectangle())
                .offset(x: x)
                .gesture(DragGesture(minimumDistance: 1).onChanged { v in
                    let from = dragStart ?? (start, length)
                    if dragStart == nil { dragStart = from }
                    start = min(max(0, from.start + v.translation.width / perSecond), clip.duration - length)
                    seek(start)
                }.onEnded { _ in end() })
            handle(at: x - 6) { dx in
                let from = dragStart ?? (start, length)
                if dragStart == nil { dragStart = from }
                let end = from.start + from.length
                let s = min(max(0, from.start + dx / perSecond), end - ClipLimits.minLength)
                start = max(s, end - maxLength)
                length = end - start
                seek(start)
            }
            handle(at: x + w - 6) { dx in
                let from = dragStart ?? (start, length)
                if dragStart == nil { dragStart = from }
                length = min(max(ClipLimits.minLength, from.length + dx / perSecond), maxLength, clip.duration - from.start)
                seek(max(start, start + length - 0.6))
            }
        }
        .frame(width: width, height: 56, alignment: .leading)
        .accessibilityElement()
        .accessibilityLabel("Part of the clip")
        .accessibilityValue(String(format: "From %.1f seconds, %.1f seconds long", start, length))
        .accessibilityAdjustableAction { direction in
            let step = 0.25
            switch direction {
            case .increment: start = min(start + step, clip.duration - length)
            case .decrement: start = max(0, start - step)
            @unknown default: break
            }
            seek(start)
        }
    }

    private func handle(at x: CGFloat, drag: @escaping (CGFloat) -> Void) -> some View {
        Capsule().fill(sb.primary)
            .frame(width: 12, height: 64)
            .overlay(Capsule().fill(.white).frame(width: 3, height: 22))
            .frame(width: 32, height: 64)
            .contentShape(Rectangle())
            .offset(x: x - 10)
            .gesture(DragGesture(minimumDistance: 1).onChanged { v in drag(v.translation.width) }.onEnded { _ in end() })
            .accessibilityHidden(true)
    }

    private func end() {
        dragStart = nil
        // A tick when the window meets a limit.
        if length >= maxLength - 0.01 || length <= ClipLimits.minLength + 0.01 { Haptic.light() } else { Haptic.selection() }
        seek(start)
        player.play()
    }
}

/// An AVPlayer's picture, with no controls.
struct PlayerLayer: UIViewRepresentable {
    let player: AVPlayer

    final class View: UIView {
        override static var layerClass: AnyClass { AVPlayerLayer.self }
        var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
    }

    func makeUIView(context: Context) -> View {
        let v = View()
        v.playerLayer.player = player
        v.playerLayer.videoGravity = .resizeAspect
        v.backgroundColor = .black
        return v
    }

    func updateUIView(_ v: View, context: Context) { v.playerLayer.player = player }
}
