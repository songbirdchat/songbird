import SongbirdCore
import SwiftUI

/// Storage and data (SET-15): what Songbird keeps on this device, what it moved over the
/// network, calls on less data, media auto-download and upload quality.
struct StorageDataPage: View {
    @State private var model = AppModel.shared
    @State private var used: UInt64?
    @State private var traffic: UInt64?
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            SBGroup {
                SBRow("Manage storage", icon: .hardDrive, subtitle: used.map { $0 == 0 ? "Nothing stored yet" : "\(Times.size($0)) used by Songbird" }, end: .chevron) {
                    SettingsIndex.push(.manageStorage)
                }
                SBRow("Network usage", icon: .wifi, subtitle: traffic.map { "\(Times.size($0)) sent and received" }, end: .chevron) {
                    SettingsIndex.push(.networkUsage)
                }
            }
            .padding(.top, 16)

            SectionTitle("Calls and connection")
            SBGroup {
                ToggleRow("Use less data for calls", subtitle: "Calls use less data, at a slightly lower quality.", icon: .phone, isOn: model.setting(\.lowDataCalls, false))
                SBRow("Proxy", icon: .globe, subtitle: ProxySetting.address.map { "Going through \($0)" } ?? "Connecting directly", end: .chevron) {
                    SettingsIndex.push(.proxy(""))
                }
            }

            SectionTitle("Media auto-download")
            AutoDownloadTable()
            Footnote("Turn off what you don't need on mobile data. Media that isn't downloaded waits in the chat until you tap it.")

            SectionTitle("Media upload quality")
            Picker("Media upload quality", selection: model.setting(\.hdUploads, false)) {
                Text("Standard").tag(false)
                Text("HD").tag(true)
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 16)
            Footnote("HD photos and videos look sharper, but they're larger and take longer to send.")
        }
        .navigationTitle("Storage and data")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            used = await model.ask { try await $0.storedFiles() }?.reduce(0) { $0 + $1.bytes }
            traffic = await model.ask { try await $0.networkUsage() }?.total
        }
    }
}

extension NetworkUsage {
    var total: UInt64 { messagesSent + messagesReceived + mediaSent + mediaReceived + callsSent + callsReceived }
}

/// One row per kind of media, a Wi-Fi and a mobile data column of switches.
struct AutoDownloadTable: View {
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    private struct Kind {
        let title: String
        let icon: Icon
        let wifi: WritableKeyPath<AppSettings, Bool>
        let mobile: WritableKeyPath<AppSettings, Bool>
    }

    private let kinds = [
        Kind(title: "Photos", icon: .image, wifi: \.autoPhotosWifi, mobile: \.autoPhotosCellular),
        Kind(title: "Audio", icon: .mic, wifi: \.autoAudioWifi, mobile: \.autoAudioCellular),
        Kind(title: "Videos", icon: .video, wifi: \.autoVideoWifi, mobile: \.autoVideoCellular),
        Kind(title: "Documents", icon: .file, wifi: \.autoDocsWifi, mobile: \.autoDocsCellular),
    ]

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Spacer()
                lane("Wi-Fi")
                lane("Mobile data")
            }
            .padding(.horizontal, 16)
            .padding(.top, 12)
            .padding(.bottom, 4)
            .accessibilityHidden(true)
            ForEach(kinds.indices, id: \.self) { i in
                let k = kinds[i]
                if i > 0 { Rectangle().fill(sb.border).frame(height: 1).padding(.leading, 60) }
                HStack(spacing: 12) {
                    IconTile(icon: k.icon)
                    Text(k.title).sbFont(.body).foregroundStyle(sb.fg).frame(maxWidth: .infinity, alignment: .leading)
                    cell(k.wifi, label: "\(k.title) on Wi-Fi")
                    cell(k.mobile, label: "\(k.title) on mobile data")
                }
                .padding(.horizontal, 16)
                .frame(minHeight: 56)
            }
        }
        .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .padding(.horizontal, 16)
    }

    private func lane(_ t: String) -> some View {
        Text(t).sbFont(.caption, .semibold).foregroundStyle(sb.mutedFg).frame(width: 84)
    }

    private func cell(_ key: WritableKeyPath<AppSettings, Bool>, label: String) -> some View {
        Toggle(label, isOn: model.setting(key, true))
            .labelsHidden()
            .tint(sb.primary)
            .frame(width: 84)
    }
}

// MARK: - Manage storage

private enum StorageKinds {
    static let order: [StoredKind] = [.video, .photo, .document, .voice]

    static func plural(_ k: StoredKind) -> String {
        switch k {
        case .photo: "Photos"
        case .video: "Videos"
        case .voice: "Voice messages"
        case .document: "Documents"
        }
    }

    static func icon(_ k: StoredKind) -> Icon {
        switch k {
        case .photo: .image
        case .video: .video
        case .voice: .mic
        case .document: .file
        }
    }

    /// Four clearly different hues: the brand violet, then avatar hues far from it and from
    /// each other. A legend names each, so colour is never the only cue.
    @MainActor static func color(_ k: StoredKind, _ sb: SBTheme) -> Color {
        switch k {
        case .video: sb.primary
        case .photo: sb.avatarHue(7)
        case .document: sb.avatarHue(4)
        case .voice: sb.avatarHue(0)
        }
    }
}

/// Manage storage: the total, what it's made of, and chats by size.
struct ManageStoragePage: View {
    @State private var model = AppModel.shared
    @State private var files: [StoredFile]?
    @Environment(\.sb) private var sb

    var body: some View {
        Group {
            if let files {
                if files.isEmpty {
                    EmptyState(icon: .hardDrive, title: "Nothing stored", message: "Photos, videos and files you get will show here.")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    overview(files)
                }
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle("Manage storage")
        .navigationBarTitleDisplayMode(.inline)
        .task { files = await model.ask { try await $0.storedFiles() } ?? [] }
    }

    private func overview(_ files: [StoredFile]) -> some View {
        let total = files.reduce(0) { $0 + $1.bytes }
        let byKind = StorageKinds.order.map { k in (k, files.filter { $0.kind == k }.reduce(0) { $0 + $1.bytes }) }
        let open = files.filter { !$0.locked }
        let chats = Dictionary(grouping: open, by: \.chat)
            .map { (chat: $0.key, bytes: $0.value.reduce(0) { $0 + $1.bytes }) }
            .sorted { $0.bytes > $1.bytes }
        let locked = files.filter(\.locked).reduce(0) { $0 + $1.bytes }
        return SBPage {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .lastTextBaseline, spacing: 8) {
                    Text(Times.size(total)).font(.system(size: 34, weight: .bold)).monospacedDigit().foregroundStyle(sb.fg)
                    Text("used by Songbird").sbFont(.body).foregroundStyle(sb.mutedFg)
                }
                bar(byKind, total: total)
                FlowRow(spacing: 16) {
                    ForEach(byKind, id: \.0) { k, b in
                        HStack(spacing: 6) {
                            RoundedRectangle(cornerRadius: 3).fill(StorageKinds.color(k, sb)).frame(width: 10, height: 10)
                            Text("\(StorageKinds.plural(k)) \(Times.size(b))").sbFont(.small).monospacedDigit().foregroundStyle(sb.mutedFg)
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
                Text("Deleting files frees space on this device. The messages stay, but a deleted file can't be downloaded again: the server keeps a file only until everyone it was sent to has it.")
                    .sbFont(.small).foregroundStyle(sb.mutedFg).fixedSize(horizontal: false, vertical: true)
            }
            .padding(16)
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
            .padding(.horizontal, 16)
            .padding(.top, 16)

            SectionTitle("Chats, largest first")
            SBGroup(inset: 64) {
                ForEach(chats, id: \.chat) { c in
                    let entry = model.chats.first { $0.id == c.chat }
                    let title = entry?.title ?? "A chat you left"
                    SBRow(title: title, end: .value(Times.size(c.bytes)), action: { SettingsIndex.push(.chatStorage(c.chat)) }) {
                        Avatar(name: title, id: c.chat, size: 36, photo: model.photo(of: c.chat))
                    } trailing: { EmptyView() }
                }
                if locked > 0 {
                    // A locked chat's name stays out of this list; its files are managed once
                    // it's open.
                    SBRow(title: "Locked chats", subtitle: "Open them from Locked chats to manage their files.", end: .value(Times.size(locked))) {
                        IconTile(icon: .lock).frame(width: 36)
                    } trailing: { EmptyView() }
                }
            }
        }
    }

    private func bar(_ byKind: [(StoredKind, UInt64)], total: UInt64) -> some View {
        GeometryReader { geo in
            let shown = byKind.filter { $0.1 > 0 }
            let free = geo.size.width - CGFloat(max(0, shown.count - 1)) * 2
            HStack(spacing: 2) {
                ForEach(shown, id: \.0) { k, b in
                    StorageKinds.color(k, sb)
                        .frame(width: max(4, free * CGFloat(Double(b) / Double(max(total, 1)))))
                }
            }
        }
        .frame(height: 10)
        .background(sb.muted)
        .clipShape(Capsule())
        .accessibilityHidden(true)
    }
}

/// One chat's files, largest first, to select and delete.
struct ChatStoragePage: View {
    let chat: Data
    @State private var model = AppModel.shared
    @State private var files: [StoredFile]?
    @State private var selected: Set<String> = []
    @State private var confirming = false
    @Environment(\.sb) private var sb

    private func key(_ f: StoredFile) -> String { "\(f.author.hex)\(f.id.hex)\(f.idx)" }
    private var chosen: [StoredFile] { (files ?? []).filter { selected.contains(key($0)) } }
    private var chosenBytes: UInt64 { chosen.reduce(0) { $0 + $1.bytes } }
    private var all: Bool { !(files ?? []).isEmpty && selected.count == files?.count }
    private var title: String { model.chats.first { $0.id == chat }?.title ?? "A chat you left" }

    var body: some View {
        VStack(spacing: 0) {
            if let files {
                if files.isEmpty {
                    EmptyState(icon: .hardDrive, title: "Nothing stored", message: "This chat has no files on this device.")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    List(files, id: \.self) { f in row(f) }
                        .listStyle(.plain)
                        .scrollContentBackground(.hidden)
                }
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            deleteBar
        }
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if !(files ?? []).isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(all ? "Deselect all" : "Select all") {
                        selected = all ? [] : Set((files ?? []).map(key))
                    }
                }
            }
        }
        .confirmationDialog(chosen.count == 1 ? "Delete 1 file?" : "Delete \(chosen.count) files?", isPresented: $confirming, titleVisibility: .visible) {
            Button("Delete", role: .destructive) { delete() }
        } message: {
            Text("This frees \(Times.size(chosenBytes)) on this device. The messages stay in the chat, but these files can't be downloaded again.")
        }
        .task { await load() }
    }

    private func load() async {
        files = await model.ask { try await $0.storedFiles() }?.filter { $0.chat == chat && !$0.locked } ?? []
    }

    private func row(_ f: StoredFile) -> some View {
        let on = selected.contains(key(f))
        return Button {
            if on { selected.remove(key(f)) } else { selected.insert(key(f)) }
        } label: {
            HStack(spacing: 12) {
                ZStack {
                    Circle().strokeBorder(on ? sb.primary : sb.input, lineWidth: 2)
                    if on {
                        Circle().fill(sb.primary)
                        Glyph(.check, size: 13).foregroundStyle(sb.onPrimary)
                    }
                }
                .frame(width: 22, height: 22)
                Glyph(StorageKinds.icon(f.kind), size: 18)
                    .foregroundStyle(sb.primary)
                    .frame(width: 40, height: 40)
                    .background(sb.accent, in: RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
                VStack(alignment: .leading, spacing: 2) {
                    Text(f.name).sbFont(.body).foregroundStyle(sb.fg).lineLimit(1)
                    Text("\(StorageKinds.plural(f.kind).dropLast()) · \(Times.day(f.storedMs))")
                        .sbFont(.small).foregroundStyle(sb.mutedFg)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Text(Times.size(f.bytes)).sbFont(.small).monospacedDigit().foregroundStyle(sb.mutedFg)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .listRowBackground(on ? sb.accent : sb.card)
        .accessibilityLabel("\(f.name), \(Times.size(f.bytes))")
        .accessibilityAddTraits(on ? [.isSelected, .isButton] : .isButton)
    }

    private var deleteBar: some View {
        let n = chosen.count
        return Button(n == 0 ? "Select files to delete" : "Delete \(n == 1 ? "1 file" : "\(n) files") · \(Times.size(chosenBytes))") {
            confirming = true
        }
        .buttonStyle(.sb(.destructive))
        .disabled(n == 0)
        .padding(16)
        .background(sb.bg)
    }

    private func delete() {
        let doomed = chosen
        Task {
            let refs = doomed.map { StoredFileRef(author: $0.author, id: $0.id, idx: $0.idx) }
            guard let freed = await model.ask({ try await $0.deleteStoredFiles(files: refs) }) else { return }
            MediaCache.shared.forget(doomed.map { FileRef(author: $0.author, id: $0.id, idx: $0.idx) })
            selected = []
            await load()
            toast("Freed \(Times.size(freed))")
        }
    }
}

// MARK: - Network usage

/// Network usage since the last reset, counted on this device only.
struct NetworkUsagePage: View {
    @State private var model = AppModel.shared
    @State private var usage: NetworkUsage?
    @State private var confirming = false
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            if let u = usage {
                VStack(alignment: .leading, spacing: 4) {
                    Text(Times.size(u.total)).font(.system(size: 34, weight: .bold)).monospacedDigit().foregroundStyle(sb.fg)
                    Text("Sent and received since \(Times.date(u.sinceMs).formatted(date: .long, time: .omitted))")
                        .sbFont(.small).foregroundStyle(sb.mutedFg)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(16)
                .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                .padding(.horizontal, 16)
                .padding(.top, 16)
                .accessibilityElement(children: .combine)

                SBGroup {
                    line("Messages", .chats, u.messagesSent, u.messagesReceived)
                    line("Media", .image, u.mediaSent, u.mediaReceived)
                    line("Calls", .phone, u.callsSent, u.callsReceived)
                }
                .padding(.top, 16)

                Button("Reset statistics") { confirming = true }
                    .buttonStyle(.sb(.secondary, .medium))
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
                Footnote("Counted on this device only. Songbird doesn't collect usage statistics.")
            } else {
                ProgressView().frame(maxWidth: .infinity).padding(.top, 48)
            }
        }
        .navigationTitle("Network usage")
        .navigationBarTitleDisplayMode(.inline)
        .confirmationDialog("Reset network usage?", isPresented: $confirming, titleVisibility: .visible) {
            Button("Reset", role: .destructive) { reset() }
        } message: {
            Text("The counts start again from zero. Nothing else changes.")
        }
        .task { usage = await model.ask { try await $0.networkUsage() } }
    }

    private func line(_ title: String, _ icon: Icon, _ sent: UInt64, _ received: UInt64) -> some View {
        SBRow(title, icon: icon, subtitle: "Sent \(Times.size(sent)) · Received \(Times.size(received))")
    }

    private func reset() {
        Task {
            guard await model.run({ try await $0.resetNetworkUsage() }) else { return }
            usage = await model.ask { try await $0.networkUsage() }
        }
    }
}
