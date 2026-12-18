import AppKit
import GitDashBinding
import ClientCache
import SwiftUI

struct FilterBarView: View {
    let listing: ListingView
    let idle: Bool
    let actions: WindowActions

    @State private var showingMore = false

    var body: some View {
        GlassEffectContainer(spacing: 6) {
            HStack(spacing: 8) {
                // Collapse the display controls first. The four statuses have a fixed priority.
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) { controls }.fixedSize()
                    compactControls
                }
                Spacer(minLength: 0)
                HStack(spacing: 6) {
                    if listing.filter.filtered {
                        Button { actions.send(.filter(.clearStatuses)) } label: {
                            Icon(.circleX, 14)
                        }
                        .buttonStyle(IconButtonStyle(side: 22))
                        .help("Clear status filters")
                        .accessibilityLabel("Clear status filters")
                        .accessibilityIdentifier("list.filter.status-clear")
                    } else {
                        Color.clear.frame(width: 22, height: 22)
                    }
                    pinnedToggle
                    ForEach(listing.filter.statuses, id: \.id) { status in
                        chip(status)
                    }
                    more
                }
                .fixedSize()
            }
        }
        .frame(maxWidth: .infinity, minHeight: 30, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.vertical, 3)
        .band(.bottom)
    }

    @ViewBuilder private var controls: some View {
        let filter = listing.filter
        Segmented(
            choices: filter.views.map { .init(id: $0.id, title: $0.title, chosen: $0.chosen) },
            choose: { actions.send(.filter(.setView(view: $0))) }
        )
        .disabled(!idle)
        .accessibilityIdentifier("list.filter.view-mode")

        Menu {
            ForEach(filter.sorts, id: \.id) { sort in
                Toggle(sort.title, isOn: Binding(
                    get: { sort.chosen },
                    set: { _ in actions.send(.filter(.setSort(sort: sort.id))) }
                ))
            }
        } label: {
            Text("\(filter.sortTitle) ▾")
        }
        .menuStyle(.button)
        .buttonStyle(CommandButtonStyle(height: 26, radius: Look.radiusCompact))
        .menuIndicator(.hidden)
        .fixedSize()
        .disabled(!idle)
        .help(filter.sortTitle)
        .accessibilityIdentifier("list.filter.sort")

        Segmented(
            choices: filter.layouts.map { .init(id: $0.id, title: $0.title, chosen: $0.chosen) },
            choose: { actions.send(.filter(.setLayout(layout: $0))) }
        )
        .accessibilityIdentifier("list.filter.layout")

        if let hidden = filter.hidden {
            Button {
                actions.send(.filter(.showHidden(on: !hidden.showing)))
            } label: {
                HStack(spacing: 4) {
                    Icon(hidden.showing ? .eye : .eyeOff, 12)
                    Text(hidden.label)
                }
                .frame(maxWidth: 96, alignment: .leading)
            }
            .buttonStyle(LinkButtonStyle())
            .help(hidden.help)
            .accessibilityIdentifier("list.filter.show-hidden")
        }
    }

    private var compactControls: some View {
        let filter = listing.filter
        return Menu {
            ForEach(filter.views, id: \.id) { view in
                Toggle(view.title, isOn: Binding(
                    get: { view.chosen },
                    set: { _ in actions.send(.filter(.setView(view: view.id))) }
                ))
                .disabled(!idle)
            }
            Divider()
            ForEach(filter.sorts, id: \.id) { sort in
                Toggle(sort.title, isOn: Binding(
                    get: { sort.chosen },
                    set: { _ in actions.send(.filter(.setSort(sort: sort.id))) }
                ))
                .disabled(!idle)
            }
            Divider()
            ForEach(filter.layouts, id: \.id) { layout in
                Toggle(layout.title, isOn: Binding(
                    get: { layout.chosen },
                    set: { _ in actions.send(.filter(.setLayout(layout: layout.id))) }
                ))
            }
            if let hidden = filter.hidden {
                Divider()
                Toggle(hidden.label, isOn: Binding(
                    get: { hidden.showing },
                    set: { actions.send(.filter(.showHidden(on: $0))) }
                ))
            }
        } label: {
            Text("View ▾")
        }
        .menuStyle(.button)
        .buttonStyle(CommandButtonStyle(height: 26))
        .menuIndicator(.hidden)
        .fixedSize()
        .accessibilityIdentifier("list.filter.display")
    }

    private func select(_ status: StatusChoice) {
        let flags = NSApp.currentEvent?.modifierFlags ?? NSEvent.modifierFlags
        let additive = flags.contains(.command) || flags.contains(.control)
        actions.send(.filter(.toggleStatus(status: status.id, additive: additive)))
        if !additive { showingMore = false }
    }

    private func countColor(_ status: StatusChoice) -> Color {
        guard status.count > 0 else { return Look.text3 }
        switch status.id {
        case .behind: return Look.blue
        case .ahead: return Look.green
        case .dirty: return Look.orange
        case .problem: return Look.red
        case .otherBranches, .stash, .diverged: return Look.text2
        }
    }

    private var pinnedToggle: some View {
        let filter = listing.filter
        return chip(chosen: filter.keepPinned, count: filter.pinnedCount, color: Look.text2) {
            actions.send(.filter(.keepPinned(on: !filter.keepPinned)))
        } label: {
            Icon(.pin, 12)
                .foregroundStyle(filter.keepPinned ? Look.orange : Look.text2)
        }
        .help(filter.pinnedHelp)
        .accessibilityLabel("Keep pinned visible")
        .accessibilityValue(Text(filter.pinnedCount, format: .number))
        .accessibilityIdentifier("list.filter.keep-pinned")
    }

    private func chip(_ status: StatusChoice) -> some View {
        chip(chosen: status.chosen, count: status.count, color: countColor(status)) {
            select(status)
        } label: {
            Text(status.title).font(Look.font(12, .medium))
        }
        .help(status.help)
        .accessibilityIdentifier("list.filter.status-chip")
    }

    private func chip(
        chosen: Bool, count: UInt32, color: Color, action: @escaping () -> Void,
        @ViewBuilder label: () -> some View
    ) -> some View {
        let shape = Capsule(style: .circular)
        return Button(action: action) {
            HStack(spacing: 4) {
                label()
                Text(count, format: .number)
                    .font(Look.font(11, .semibold))
                    .monospacedDigit()
                    .foregroundStyle(color)
            }
        }
        .buttonStyle(FilterChipStyle(on: chosen))
        .background(shape.fill(chosen ? Look.accentSoft : Look.segmentTrack))
        .overlay {
            shape.strokeBorder(chosen ? Look.accentText : Look.borderSoft, lineWidth: 1)
        }
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private var more: some View {
        let statuses = listing.filter.moreStatuses
        let selected = statuses.filter(\.chosen)
        return Button { showingMore.toggle() } label: {
            Icon(.listFilter, 14)
        }
        .buttonStyle(IconButtonStyle(side: 26, radius: Look.radiusCompact, on: !selected.isEmpty))
        .background(Capsule().fill(selected.isEmpty ? Color.clear : Look.accentSoft))
        .help(selected.isEmpty ? "More status filters" : selected.map(\.title).joined(separator: ", "))
        .accessibilityLabel("More status filters")
        .accessibilityValue(selected.map(\.title).joined(separator: ", "))
        .accessibilityIdentifier("list.filter.status-more")
        .popover(isPresented: $showingMore, arrowEdge: .bottom) {
            VStack(spacing: 2) {
                ForEach(statuses, id: \.id) { status in
                    Button { select(status) } label: {
                        HStack(spacing: 6) {
                            Icon(.check, 12).opacity(status.chosen ? 1 : 0)
                            Text(status.title)
                            Spacer()
                            Text(status.count, format: .number).monospacedDigit()
                        }
                        .font(Look.font(12))
                        .padding(.horizontal, 8)
                        .frame(width: 186, height: 26)
                        .foregroundStyle(status.chosen ? Look.accentText : Look.text1)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(QuietButtonStyle())
                    .help(status.help)
                    .accessibilityAddTraits(status.chosen ? .isSelected : [])
                }
            }
            .padding(6)
            .zoomed()
        }
    }
}
