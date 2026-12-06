import SongbirdCore
import SwiftUI

/// One help article (A13): its title, summary and paragraphs, from the core. Articles ship in
/// the app, so reading one asks no server.
struct HelpArticlePage: View {
    let id: String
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
                }
                .padding(.horizontal, 20)
                .padding(.top, 20)
            } else {
                EmptyState(icon: .helpCircle, title: "Article not found", message: "This help article isn't in this version of Songbird.")
                    .padding(.top, 48)
            }
        }
        .navigationTitle("Help")
        .navigationBarTitleDisplayMode(.inline)
    }
}
