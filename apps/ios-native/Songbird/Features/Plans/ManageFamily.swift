import SongbirdCore
import StoreKit
import SwiftUI

/// Manage subscription: what the account pays and until when. An App Store subscription
/// is changed or cancelled in Apple's own sheet; one bought on a computer through the EU
/// provider is cancelled or kept here.
struct ManageSubscriptionPage: View {
    @State private var model = AppModel.shared
    @State private var store = Store.shared
    @State private var eu: ProviderSubscription?
    @State private var loaded = false
    @State private var seat = false
    @State private var managing = false
    @State private var cancelling = false
    @State private var busy = false
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            if !loaded {
                ProgressView().frame(maxWidth: .infinity).padding(.vertical, 40)
            } else if let item = store.current {
                apple(item)
            } else if let eu, !eu.revoked {
                provider(eu)
            } else if seat, model.plan?.tier == .plus {
                EmptyState(icon: .users, title: "Your Plus comes from a family", message: "The person who manages the family pays for it. You can leave the family at any time.") {
                    Button("Family") { SettingsIndex.push(.family) }.buttonStyle(.sb(.secondary, .medium))
                }
                .padding(.top, 24)
            } else {
                EmptyState(icon: .feather, title: "You're on Free", message: "There's nothing to manage. If you ever subscribe, you can change or cancel it here.")
                    .padding(.top, 24)
            }
        }
        .navigationTitle("Manage subscription")
        .navigationBarTitleDisplayMode(.inline)
        .manageSubscriptionsSheet(isPresented: $managing)
        .onChange(of: managing) { _, open in if !open { Task { await store.load() } } }
        .task { await load() }
    }

    private func apple(_ item: Store.Item) -> some View {
        let end = store.expires.map(PlanCatalog.date) ?? "–"
        return VStack(alignment: .leading, spacing: 0) {
            SectionTitle("Your plan")
            SBGroup {
                SBRow(title: "Plan", end: .value(PlanCatalog.entry(item.plan).name)) { EmptyView() } trailing: { EmptyView() }
                SBRow(title: "Billing", end: .value(store.priceLine(item) ?? (item.every == .month ? "Monthly" : "Yearly"))) { EmptyView() } trailing: { EmptyView() }
                SBRow(title: "Renewal", end: .value(store.renews.map { $0 ? "Renews \(end)" : "Ends \(end)" } ?? "Check App Store")) { EmptyView() } trailing: { EmptyView() }
            }
            Footnote("Your subscription is managed in your Apple account settings.")
            Button("Change or cancel in the App Store") { managing = true }
                .buttonStyle(.sb(.secondary, .medium))
                .padding(.horizontal, 16)
                .padding(.top, 16)
        }
    }

    private func provider(_ s: ProviderSubscription) -> some View {
        let name = s.plan == "family" ? PlanCatalog.family.name : PlanCatalog.plus.name
        let end = PlanCatalog.date(day: s.paidThrough)
        return VStack(alignment: .leading, spacing: 0) {
            SectionTitle("Your plan")
            SBGroup {
                SBRow(title: "Plan", end: .value(name)) { EmptyView() } trailing: { EmptyView() }
                SBRow(title: "Billing", end: .value(s.interval == "year" ? "Yearly" : "Monthly")) { EmptyView() } trailing: { EmptyView() }
                SBRow(title: "Renewal", end: .value(s.renews ? "Renews \(end)" : "Ends \(end)")) { EmptyView() } trailing: { EmptyView() }
            }
            Footnote("You subscribed on a computer, through our EU payment provider. You can cancel here at any time.")
            Group {
                if s.renews {
                    Button("Cancel subscription") { cancelling = true }
                        .buttonStyle(.sb(.secondary, .medium))
                } else {
                    Button("Keep my subscription") { setRenewal(true, name: name, end: end) }
                        .buttonStyle(.sb(.primary, .medium))
                }
            }
            .disabled(busy)
            .padding(.horizontal, 16)
            .padding(.top, 16)
            .confirmationDialog("Cancel \(name)?", isPresented: $cancelling, titleVisibility: .visible) {
                Button("Cancel subscription", role: .destructive) { setRenewal(false, name: name, end: end) }
            } message: {
                Text("\(name) stays on until \(end). After that you're on Free, with every security feature.")
            }
        }
    }

    /// The App Store's answer is on this device; the EU provider's and the seat's need the
    /// network, so they fill in when they come rather than holding the page.
    private func load() async {
        await store.load()
        loaded = true
        guard store.current == nil, let core = model.core else { return }
        async let sub = try? core.subscription()
        async let held = try? core.hasSeat()
        eu = await sub ?? nil
        seat = await held ?? false
    }

    private func setRenewal(_ on: Bool, name: String, end: String) {
        busy = true
        Task {
            defer { busy = false }
            guard await model.run({ try await $0.setRenewal(renew: on) }) else { return }
            eu = try? await model.core?.subscription()
            toast(on ? "Your subscription will renew" : "\(name) stays on until \(end)")
        }
    }
}

// MARK: - Family

/// Family: the manager's seats (one link each, shared by hand), inviting and removing;
/// for anyone else, joining someone's family with the link they were sent, or leaving it.
/// Members never see each other's chats, contacts or activity.
struct FamilyPage: View {
    @State private var model = AppModel.shared
    @State private var store = Store.shared
    @State private var seats: [FamilySeatInfo]?
    @State private var member = false
    @State private var loadFailed = false
    @State private var inviting = false
    @State private var removing: FamilySeatInfo?
    @State private var leaving = false
    @State private var link = ""
    @State private var busy = false
    @Environment(\.sb) private var sb

    /// This account pays for a family, through the App Store or the EU provider.
    private var manager: Bool { store.current?.plan == .family || !(seats ?? []).isEmpty }

    var body: some View {
        SBPage {
            if manager {
                managerView
            } else if TestingFloor.on {
                SBCard { TestingFloorNote() }.padding(.top, 16)
                memberView
            } else {
                EmptyState(icon: .users, title: "Share Plus with your family", message: "With the Family plan, up to 6 people get Plus. Everyone keeps their own private account, and nobody can read anyone else's messages.") {
                    Button("See the Family plan", action: seePlans).buttonStyle(.sb(.primary, .medium))
                }
                .padding(.top, 16)
                if loadFailed {
                    Banner(tone: .warning, icon: .wifiOff, text: "Couldn't check whether you manage a family. Pull to try again.")
                        .padding(.horizontal, 16)
                }
                memberView
            }
        }
        .navigationTitle("Family")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .refreshable { await load() }
        .sheet(isPresented: $inviting) {
            FamilyInviteSheet { seat in seats = (seats ?? []) + [seat] }
        }
        .confirmationDialog("Remove \(removing?.name ?? "")?", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }), titleVisibility: .visible) {
            Button("Remove", role: .destructive) { if let r = removing { remove(r) } }
        } message: {
            Text("Their seat ends at the end of this period. Their account and chats stay theirs.")
        }
        .confirmationDialog("Leave the family?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Leave", role: .destructive, action: leave)
        } message: {
            Text("You keep Plus until the end of this month, then you're on Free.")
        }
    }

    private var managerView: some View {
        let list = seats ?? []
        return VStack(alignment: .leading, spacing: 0) {
            SectionTitle("\(list.count + 1) of 6 people")
            SBGroup(inset: 64) {
                SBRow(title: "\(model.profile.name) (you)", subtitle: "Manager", end: .none) {
                    Avatar(name: model.profile.name, id: model.me ?? Data(), size: 36, photo: model.myPhoto)
                } trailing: { EmptyView() }
                ForEach(list, id: \.link) { s in
                    SBRow(title: s.name, subtitle: "Their seat link is ready to send", end: .none) {
                        Avatar(name: s.name, id: Data(s.link.utf8), size: 36)
                    } trailing: {
                        HStack(spacing: 4) {
                            Button { copySecret(s.link, done: "Link copied. Send it to \(s.name) yourself.") } label: { Glyph(.copy, size: 18) }
                                .accessibilityLabel("Copy \(s.name)'s link")
                            Button { removing = s } label: { Glyph(.close, size: 18) }
                                .accessibilityLabel("Remove \(s.name)")
                        }
                        .buttonStyle(PressDim())
                        .foregroundStyle(sb.mutedFg)
                    }
                }
            }
            Footnote("Each link is a seat: whoever has it gets Plus. Send it only to the person it's for. Family members can't see each other's chats, contacts or activity.")
            Button { inviting = true } label: {
                Label { Text("Invite someone…") } icon: { Glyph(.userPlus, size: 16) }
            }
            .buttonStyle(.sb(.primary, .medium))
            .disabled(list.count + 1 >= 6)
            .padding(.horizontal, 16)
            .padding(.top, 16)
        }
    }

    @ViewBuilder private var memberView: some View {
        SectionTitle("In someone's family?")
        if member {
            Text("You're in a family. Your Plus comes from its manager.")
                .sbFont(.small).foregroundStyle(sb.mutedFg).padding(.horizontal, 16)
            Button("Leave the family") { leaving = true }
                .buttonStyle(.sb(.secondary, .medium))
                .disabled(busy)
                .padding(.horizontal, 16)
                .padding(.top, 12)
        } else {
            SBField(placeholder: "https://songbird.chat/family#…", text: $link, keyboard: .URL, autocap: .never, autocorrect: false, limit: 1024, submit: join)
                .padding(.horizontal, 16)
            Footnote("Paste the link the family's manager sent you. Nobody else learns you joined.")
            Button("Join", action: join)
                .buttonStyle(.sb(.primary, .medium))
                .disabled(link.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || busy)
                .padding(.horizontal, 16)
                .padding(.top, 8)
        }
    }

    private func load() async {
        await store.load()
        guard let core = model.core else { loadFailed = true; return }
        async let held = try? core.hasSeat()
        do {
            seats = try await core.familySeats()
            loadFailed = false
        } catch {
            if seats == nil { loadFailed = true }
        }
        member = await held ?? member
    }

    /// Back to Subscription when that's where this page was opened from; there otherwise.
    private func seePlans() {
        let path = Nav.shared.paths[.you] ?? []
        if path.count >= 2, path[path.count - 2] == .settings(.subscription) {
            Nav.shared.pop()
        } else {
            SettingsIndex.push(.subscription)
        }
    }

    private func remove(_ s: FamilySeatInfo) {
        Task {
            guard await model.run({ try await $0.familyRemove(link: s.link) }) else { return }
            seats?.removeAll { $0.link == s.link }
            toast("\(s.name) removed from your family")
        }
    }

    private func join() {
        let text = link.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, let core = model.core else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                try await core.joinFamily(link: text)
                member = true
                link = ""
                let now = (try? await core.claimSeat()) ?? false
                _ = try? await core.refreshPlan()
                toast(now ? "You're in the family. Plus is on." : "You're in the family. Plus starts when this month's seat is ready.")
            } catch {
                toast(explain(error))
            }
        }
    }

    private func leave() {
        busy = true
        Task {
            defer { busy = false }
            guard await model.run({ try await $0.leaveFamily() }) else { return }
            member = false
            toast("You left the family")
        }
    }
}

/// Naming a new seat, then its link to copy or share.
private struct FamilyInviteSheet: View {
    let added: (FamilySeatInfo) -> Void
    @State private var model = AppModel.shared
    @State private var name = ""
    @State private var made: FamilySeatInfo?
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var trimmed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            SBPage {
                if let made {
                    VStack(alignment: .leading, spacing: 12) {
                        Text("\(made.name)'s seat is ready").sbFont(.title, .semibold).foregroundStyle(sb.fg)
                        Text("Send them this link yourself, in a chat or in person. Whoever opens it gets the seat, so send it only to them.")
                            .sbFont(.body).foregroundStyle(sb.mutedFg)
                        Text(made.link)
                            .font(.system(.footnote, design: .monospaced))
                            .foregroundStyle(sb.fg)
                            .lineLimit(3)
                            .truncationMode(.middle)
                            .padding(12)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
                            .privacySensitive()
                        HStack(spacing: 12) {
                            Button("Copy link") { copySecret(made.link, done: "Link copied") }
                                .buttonStyle(.sb(.secondary, .medium, fill: true))
                            ShareLink(item: made.link) { Text("Share…").frame(maxWidth: .infinity) }
                                .buttonStyle(.sb(.primary, .medium, fill: true))
                        }
                    }
                    .padding(16)
                } else {
                    SectionTitle("Name")
                    SBField(placeholder: "Their name", text: $name, autocap: .words, limit: 40, submit: invite)
                        .padding(.horizontal, 16)
                    Footnote("Only you see this name. You can remove them at any time.")
                    Button("Make their seat", action: invite)
                        .buttonStyle(.sb(.primary, .large))
                        .disabled(trimmed.isEmpty || busy)
                        .padding(.horizontal, 16)
                        .padding(.top, 8)
                }
            }
            .navigationTitle("Invite to Family")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button(made == nil ? "Cancel" : "Done") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
    }

    private func invite() {
        guard !trimmed.isEmpty, let core = model.core else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                let seat = try await core.familyInvite(name: trimmed)
                made = seat
                added(seat)
            } catch {
                toast(explain(error))
            }
        }
    }
}
