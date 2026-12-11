import SongbirdCore
import SwiftUI

/// The privacy centre, "What Songbird can see" (SET-11): what the servers can see and what they
/// never see, in plain words from `docs/THREAT_MODEL.md` §1, then backups, the phone's own
/// backups, notifications, no tracking and where the data lives. One sentence per item; the
/// details are one tap away.
struct PrivacyCentrePage: View {
    @Environment(\.sb) private var sb

    private typealias Item = (icon: Icon, line: String)

    private static let canSee: [Item] = [
        (.user, "Your account ID and username, so people can find you."),
        (.smartphone, "Your linked devices and their public keys."),
        (.wifi, "When your devices connect, and from which IP address."),
        (.clock, "The size and timing of messages waiting for your devices."),
        (.users, "Which groups your devices are in, and who runs them."),
        (.phone, "Who is in a call with whom, only while it rings or lasts."),
        (.settings, "How many settings records you have, and when they change."),
        (.eye, "Which devices a presence update goes to, and when."),
        (.zap, "That a nudge happened between two accounts."),
        (.users, "For a supervised child: a key, the rules we enforce and an end date."),
    ]

    private static let neverSees: [Item] = [
        (.chats, "Your messages."),
        (.image, "Your photos, videos and files."),
        (.video, "Your voice and video calls."),
        (.user, "Your name, photo and about."),
        (.communities, "Group names, photos and descriptions."),
        (.contact, "Your contacts."),
        (.settings, "Your settings."),
        (.eye, "Whether you're online, and your last seen."),
        (.smile, "Your status and its emoji."),
        (.cloud, "What's in your backups."),
    ]

    var body: some View {
        SBPage {
            hero
            list("Songbird's servers can see", icon: .eye, tone: .info, items: Self.canSee)
                .padding(.top, 24)
            list("Songbird never sees", icon: .eyeOff, tone: .secure, items: Self.neverSees)
                .padding(.top, 16)
            // "Backup settings" and "Notification settings" join their topics with those pages.
            topic(.key, "How your backups are protected",
                  "Backups are locked on your device with a recovery key only you have. Songbird stores the locked copy and can't open it.",
                  "Lose the recovery key and nobody can restore the backup, us included. Anyone who has it can restore your chats and, without a PIN, take over your account. Keep it somewhere safe, like a password manager.")
            SBGroup {
                SBRow("Backup settings", icon: .cloud, end: .chevron) { SettingsIndex.push(.backups) }
            }
            .padding(.top, 8)
            topic(.hardDrive, "Your phone's own backups",
                  "Songbird's chats are left out of iCloud backups of your phone, so they can't be read from there.",
                  "Use Songbird's encrypted backup instead: it keeps your chats with a key only you hold.")
            topic(.bell, "Notifications",
                  "Apple only learns that something arrived for your phone. The message is fetched and opened on your device.",
                  "The wake-up Apple delivers carries no name, no text and no chat. Your phone fetches the locked message from Songbird and opens it itself.")
            SBGroup {
                SBRow("Notification settings", icon: .bell, end: .chevron) { SettingsIndex.push(.notifications) }
            }
            .padding(.top, 8)
            topic(.ban, "No ads, no trackers, no analytics",
                  "Songbird has no advertising, no tracking code and no usage analytics.",
                  "We're paid by subscriptions, not by your attention.")
            topic(.globe, "Where your data lives",
                  "On servers in the European Union, under European privacy law (GDPR).",
                  "Our servers and their backups are in Germany and Finland. The little our servers hold is listed above.")
            Footnote("This page is written from Songbird's threat model, the document our engineers build against.")
                .padding(.top, 16)
        }
        .navigationTitle("What Songbird can see")
        .navigationBarTitleDisplayMode(.inline)
    }

    private var hero: some View {
        VStack(spacing: 12) {
            Glyph(.shieldCheck, size: 30)
                .foregroundStyle(sb.primary)
                .frame(width: 64, height: 64)
                .background(sb.accent, in: Circle())
            Text("What Songbird can see")
                .sbFont(.heading, .bold)
                .foregroundStyle(sb.fg)
                .multilineTextAlignment(.center)
                .accessibilityAddTraits(.isHeader)
            Text("We built Songbird so we can run it without reading your life. Here is exactly what our servers can and can't see.")
                .sbFont(.body)
                .foregroundStyle(sb.mutedFg)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 24)
        .padding(.top, 24)
    }

    private func list(_ title: String, icon: Icon, tone: Tone, items: [Item]) -> some View {
        SBCard {
            HStack(spacing: 8) {
                Glyph(icon, size: 16)
                    .foregroundStyle(tone == .secure ? sb.primary : sb.link)
                    .frame(width: 28, height: 28)
                    .background(tone == .secure ? sb.accent : sb.p.infoBg.color, in: Circle())
                Text(title)
                    .sbFont(.title, .semibold)
                    .foregroundStyle(sb.fg)
                    .accessibilityAddTraits(.isHeader)
            }
            ForEach(items.indices, id: \.self) { i in
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                    Glyph(items[i].icon, size: 18).foregroundStyle(sb.mutedFg)
                    Text(items[i].line)
                        .sbFont(.body)
                        .foregroundStyle(sb.fg)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .accessibilityElement(children: .combine)
            }
            // The details once per card, not a "Learn more" under every line.
            Button("Read the details") { SettingsIndex.push(.helpArticle("can-see")) }
                .buttonStyle(.sb(.ghost, .small, fill: false))
                .padding(.leading, -12)
        }
    }

    private func topic(_ icon: Icon, _ title: String, _ line: String, _ more: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            IconTile(icon: icon)
            VStack(alignment: .leading, spacing: 4) {
                Text(title)
                    .sbFont(.body, .semibold)
                    .foregroundStyle(sb.fg)
                    .accessibilityAddTraits(.isHeader)
                Text(line)
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .fixedSize(horizontal: false, vertical: true)
                Expander(trigger: "Learn more", text: more)
                    .padding(.top, 2)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(16)
        .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .padding(.horizontal, 16)
        .padding(.top, 16)
    }
}
