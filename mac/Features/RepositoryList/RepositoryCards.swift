import GitDashBinding
import ClientCache
import SwiftUI

/// The same repositories as cards, group by group.
struct RepositoryCards: View {
    let cache: ClientCache
    let actions: WindowActions

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0, pinnedViews: .sectionHeaders) {
                ForEach(Array((cache.listing?.groups ?? []).enumerated()), id: \.element.id) { index, group in
                    Section {
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 296), spacing: 6)], spacing: 6) {
                            ForEach(group.paths, id: \.self) { path in
                                RepositoryCard(model: cache.repository(path), actions: actions)
                                    .onTapGesture(count: 2) {
                                        actions.send(.details(.openDetails(path: path)))
                                    }
                            }
                        }
                        .padding(6)
                    } header: {
                        GroupHeader(group: group, actions: actions)
                            .frame(height: 28)
                            .background(.thinMaterial)
                            .overlay(alignment: .bottom) { Rectangle().fill(Look.borderSoft).frame(height: 1) }
                            .overlay(alignment: .top) {
                                if index > 0 { Rectangle().fill(Look.borderStrong).frame(height: 1) }
                            }
                    }
                }
            }
        }
        .scrollEdgeEffectStyle(.soft, for: [.top, .bottom])
    }
}

/// A repository in two bands: what it is, where it is and when it last moved; then what it has
/// changed and what can be done. Its height never changes, so a receipt cannot move the cards after it.
private struct RepositoryCard: View {
    let model: RepositoryModel
    let actions: WindowActions
    @State private var hovered = false

    var body: some View {
        if let row = model.row, let place = model.place {
            content(row, place)
                .contextMenu { RowMenu(row: row, place: place, actions: actions) }
                .accessibilityElement(children: .contain)
                .accessibilityLabel(row.rel)
                .accessibilityIdentifier("list.menu.row-context")
        }
    }

    private func content(_ row: Row, _ place: Place) -> some View {
        let faint = Faint.of(row, place, hovered: hovered)
        let shape = RoundedRectangle(cornerRadius: Look.radiusControl, style: .continuous)
        return VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .top, spacing: 6) {
                SelectionMark(row: row, place: place, actions: actions)
                    .padding(.top, 2)
                VStack(alignment: .leading, spacing: 2) {
                    Identity(row: row, place: place, faint: faint, actions: actions, pinAtEnd: true)
                        .frame(height: 18)
                    location(row, faint: faint)
                        .frame(height: 18)
                }
            }
            .frame(height: 40, alignment: .top)
            HStack(spacing: 6) {
                ChangesColumn(path: row.path, changes: row.changes, actions: actions)
                    .frame(maxWidth: 110, alignment: .leading)
                Spacer(minLength: 0)
                RowActions(path: row.path, generation: row.transferGeneration, actions: row.actions, window: actions, rowHovered: hovered, card: true)
                    .frame(width: 166, alignment: .trailing)
            }
            .frame(height: 30)
        }
        .padding(6)
        .padding(.leading, place.child ? 6 : 0)
        .frame(height: 88)
        .background(shape.fill(hovered ? Look.glassHover : Look.glassRaised))
        .overlay(alignment: .leading) {
            // A linked work tree is marked inside its own card.
            if place.child { Rectangle().fill(Look.borderStrong).frame(width: 3) }
        }
        .clipShape(shape)
        .overlay(shape.strokeBorder(hovered ? Look.borderStrong : Look.border, lineWidth: 1))
        .contentShape(shape)
        .onHover { hovered = $0 }
    }

    @ViewBuilder
    private func location(_ row: Row, faint: Color?) -> some View {
        if let receipt = model.receipt {
            HStack(spacing: 4) {
                ReceiptMark(tone: receipt.tone).frame(width: 12)
                ReceiptLine(receipt: receipt, signIn: row.signIn.map { account in
                    { actions.send(.credentials(.signIn(account: account))) }
                })
                .lineLimit(1)
            }
        } else {
            Location(row: row, faint: faint, spacing: 4) {
                Text(row.lastCommit.text)
                    .font(Look.font(11))
                    .monospacedDigit()
                    .foregroundStyle(row.lastCommit.stale ? Look.text3 : faint ?? Look.text2)
                    .lineLimit(1)
                    .frame(width: 64, alignment: .leading)
                    .help(row.lastCommit.help)
                    .accessibilityIdentifier("list.row.last-commit")
            }
        }
    }
}
