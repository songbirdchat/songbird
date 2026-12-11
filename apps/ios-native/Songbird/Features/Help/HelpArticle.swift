import SongbirdCore
import SwiftUI

/// One help article (A13, PL-9): its title, summary and paragraphs, from the core, then "Was
/// this helpful?", with No offering Contact us. Articles ship in the app, so reading one asks no
/// server, and the answer stays on this iPhone.
struct HelpArticlePage: View {
    let id: String
    @State private var helpful: Bool?
    @Environment(\.sb) private var sb

    private var article: HelpArticle? { AppModel.shared.core?.helpArticle(id: id) }

    var body: some View {
        SBPage {
            if let a = article {
                VStack(alignment: .leading, spacing: 16) {
                    Text(a.title)
                        .sbFont(.heading, .bold)
                        .foregroundStyle(sb.fg)
                        .accessibilityAddTraits(.isHeader)
                    Text(a.summary).sbFont(.body).foregroundStyle(sb.mutedFg)
                    ForEach(Array(a.paragraphs.enumerated()), id: \.offset) { _, p in
                        Text(p)
                            .sbFont(.body)
                            .foregroundStyle(sb.fg)
                            .fixedSize(horizontal: false, vertical: true)
                            .textSelection(.enabled)
                    }
                    Divider().padding(.vertical, 4)
                    feedback
                }
                .padding(.horizontal, 20)
                .padding(.top, 20)
            } else {
                EmptyState(icon: .helpCircle, title: "Article not found", message: "This help article isn't in this version of Songbird.")
                    .padding(.top, 48)
            }
        }
        .navigationTitle(article?.title ?? "Help")
        .navigationBarTitleDisplayMode(.inline)
    }

    @ViewBuilder private var feedback: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Was this helpful?").sbFont(.body, .semibold).foregroundStyle(sb.fg)
            switch helpful {
            case nil:
                HStack(spacing: 8) {
                    Chip(title: "Yes", selected: false) { helpful = true }
                    Chip(title: "No", selected: false) { helpful = false }
                }
            case true?:
                Text("Glad it helped.").sbFont(.small).foregroundStyle(sb.mutedFg)
            case false?:
                Text("Sorry about that. A person can help.").sbFont(.small).foregroundStyle(sb.mutedFg)
                Button("Contact us…") { SettingsIndex.push(.contactUs) }
                    .buttonStyle(.sb(.secondary, .medium))
            }
        }
    }
}
