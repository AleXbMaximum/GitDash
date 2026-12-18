import GitDashBinding
import ClientCache
import SwiftUI

/// One repository: what it is on the left, when it last moved and how its last operation went
/// in the middle, and what it has changed on the right. The branch keeps its place on the first
/// line before any badge does.
struct RepositoryRow: View {
    let model: RepositoryModel
    let actions: WindowActions
    @State private var hovered = false

    var body: some View {
        if let row = model.row, let place = model.place {
            content(row, place)
                .contextMenu { RowMenu(row: row, place: place, actions: actions) }
                .accessibilityElement(children: .contain)
                // Two checkouts can share a title; the folder tells them apart.
                .accessibilityLabel(row.rel)
                .accessibilityIdentifier("list.menu.row-context")
        }
    }

    @ViewBuilder
    private func content(_ row: Row, _ place: Place) -> some View {
        let compact = actions.cache.listing?.density == .compact
        let receipt = model.receipt
        // An empty checkbox leaves the repository out of the footer's batch; its name and path
        // step down a text tier, and back up under the pointer.
        let faint = Faint.of(row, place, hovered: hovered)
        HStack(alignment: .center, spacing: 8) {
            SelectionMark(row: row, place: place, actions: actions)
                .offset(x: place.child ? 20 : 0)
            let identity = Group {
                Identity(row: row, place: place, faint: faint, actions: actions)
                Location(row: row, faint: compact ? Look.text3 : faint)
            }
            Group {
                if compact {
                    HStack(spacing: 6) { identity }
                } else {
                    VStack(alignment: .leading, spacing: 2) { identity }
                }
            }
            .padding(.leading, place.child ? 20 : 0)
            .frame(minWidth: receipt == nil ? 320 : 200, maxWidth: receipt == nil ? 1000 : 500, alignment: .leading)
            Activity(row: row, receipt: receipt, compact: compact, faint: faint, actions: actions)
                .frame(minWidth: receipt == nil ? 64 : 240, maxWidth: receipt == nil ? 64 : 564, alignment: .leading)
            RowActions(path: row.path, generation: row.transferGeneration, actions: row.actions, window: actions, compact: compact, rowHovered: hovered)
                .frame(width: 190, alignment: .trailing)
            ChangesColumn(path: row.path, changes: row.changes, actions: actions)
                .frame(width: 124, alignment: .leading)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, compact ? 2 : 4)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .background(alignment: .leading) {
            // A linked work tree hangs under the repository it belongs to.
            if place.child {
                Rectangle().fill(Look.borderSoft).frame(width: 1).padding(.leading, 18)
            }
        }
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
    }
}

/// An empty checkbox leaves the repository out of the footer's batch; its name, path and time
/// step down a text tier, and back up under the pointer.
enum Faint {
    static func of(_ row: Row, _ place: Place, hovered: Bool) -> Color? {
        row.canUpdate && !place.selected ? (hovered ? Look.text2 : Look.text3) : nil
    }
}

struct SelectionMark: View {
    let row: Row
    let place: Place
    let actions: WindowActions

    var body: some View {
        if row.canUpdate {
            BatchCheck(state: place.selected ? .on : .off, label: row.rel) {
                actions.send(.filter(.select(path: row.path, on: $0)))
            }
            .disabled(place.outsideStatusHelp != nil)
            .help(place.outsideStatusHelp ?? row.rel)
            .accessibilityIdentifier("list.batch.row-check")
        } else {
            Icon(.circleMinus, 14)
                .foregroundStyle(Look.text3)
                .help(row.skip)
                .accessibilityLabel(row.skip)
                .accessibilityIdentifier("list.batch.skipped-mark")
        }
    }
}

struct Identity: View {
    let row: Row
    let place: Place
    let faint: Color?
    let actions: WindowActions
    /// A card keeps Pin at the end of its heading.
    var pinAtEnd = false

    var body: some View {
        if pinAtEnd {
            HStack(spacing: 4) {
                line
                Spacer(minLength: 0)
                pin
            }
        } else {
            line
        }
    }

    private var pin: some View {
        Button {
            actions.send(.filter(.pin(path: row.path, on: !place.pinned)))
        } label: {
            Icon(.pin, 11)
        }
        .buttonStyle(IconButtonStyle(side: 18, radius: Look.radiusXS, tint: place.pinned ? Look.orange : nil))
        .help(place.pinHelp)
        .accessibilityLabel(place.pinHelp)
        .accessibilityAddTraits(place.pinned ? .isSelected : [])
        .accessibilityIdentifier("list.row.pin")
    }

    private var line: some View {
        IdentityLine(spacing: pinAtEnd ? 4 : 6) {
            if let account = row.account, place.showsAccount {
                let tint = row.canUpdate ? Look.owner(account.palette) : Look.text2
                Text(account.label)
                    .font(Look.font(11, .medium))
                    .lineLimit(1)
                    .foregroundStyle(tint)
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1)
                    .frame(minHeight: 18)
                    .background(Capsule().fill(row.canUpdate ? tint.opacity(0.18) : Look.sunken))
                    .help(account.help)
                    .identityRole(.name)
                    .accessibilityIdentifier("list.row.owner")
            }
            if !pinAtEnd { pin }
            if place.hidden {
                Icon(.eyeOff, 11)
                    .foregroundStyle(Look.text2)
                    .accessibilityIdentifier("list.row.hidden-mark")
            }
            Text(row.title)
                .font(Look.font(13, .semibold))
                .foregroundStyle(row.canUpdate ? faint ?? Look.text1 : Look.text2)
                .lineLimit(1)
                .truncationMode(.tail)
                .help(row.title)
                .identityRole(.name)
                .accessibilityIdentifier("list.row.title")
            BranchMenu(row: row, actions: actions)
                .identityRole(.branch)
            if let signedOut = row.signedOut {
                Pill(tint: Look.orange) { Text(signedOut.text) }
                    .help(signedOut.help)
                    .fixedSize()
                    .accessibilityIdentifier("list.row.signed-out-badge")
            }
            FittingStrip(spacing: 6) {
                ForEach(row.badges.filter { $0.kind != .unpushedBranches || place.leads }, id: \.kind) { badge in
                    BadgeView(badge: badge, underParent: place.child)
                }
                if let mark = actions.cache.agentMarks[row.path] {
                    Pill(tint: mark.activity == .running ? Look.purple : Look.red) { Text(mark.text) }
                        .help(mark.title)
                        .accessibilityIdentifier("list.row.agent-badge")
                }
                if !row.canUpdate {
                    Chip(text: row.skip, help: row.skip)
                        .accessibilityIdentifier("list.row.skip-reason")
                }
            }
            .identityRole(.marks)
        }
    }
}

struct Location<Accessory: View>: View {
    let row: Row
    let faint: Color?
    var spacing: CGFloat = 6
    @ViewBuilder var accessory: () -> Accessory

    var body: some View {
        HStack(spacing: spacing) {
            Button {
                Effects.reveal(row.path)
            } label: {
                Icon(.folder, 12)
            }
            .buttonStyle(IconButtonStyle(side: 18, radius: Look.radiusXS))
            .help(ClientConnection.revealTitle)
            .accessibilityLabel(ClientConnection.revealTitle)
            .accessibilityIdentifier("list.row.reveal")
            Text(row.rel)
                .font(Look.mono(11))
                .foregroundStyle(faint ?? Look.text2)
                .lineLimit(1)
                .truncationMode(.tail)
                .help(row.path)
                .accessibilityIdentifier("list.row.path")
                .frame(maxWidth: .infinity, alignment: .leading)
                .layoutPriority(-1)
            accessory()
        }
    }
}

extension Location where Accessory == EmptyView {
    init(row: Row, faint: Color?) {
        self.init(row: row, faint: faint, accessory: { EmptyView() })
    }
}

private struct Activity: View {
    let row: Row
    let receipt: Receipt?
    let compact: Bool
    let faint: Color?
    let actions: WindowActions

    // Two equal lines, the time always on the first, so it reads level with the repository's name.
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 4) {
                if let receipt { ReceiptMark(tone: receipt.tone).frame(width: 12) }
                Text(row.lastCommit.text)
                    .font(Look.font(11))
                    .monospacedDigit()
                    .foregroundStyle(row.lastCommit.stale ? Look.text3 : faint ?? Look.text2)
                    .frame(width: 64, alignment: .leading)
                    .help(row.lastCommit.help)
                    .accessibilityIdentifier("list.row.last-commit")
            }
            .frame(maxHeight: .infinity)
            if let receipt {
                ReceiptLine(receipt: receipt, signIn: row.signIn.map { account in
                    { actions.send(.credentials(.signIn(account: account))) }
                })
                .frame(maxHeight: .infinity)
            } else if let age = row.remoteAge, !compact {
                HStack(spacing: 3) {
                    Icon(.cloud, 10)
                    Text(age.text)
                }
                .font(Look.font(11))
                .monospacedDigit()
                .foregroundStyle(Look.text2)
                .help(age.help)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(age.help)
                .accessibilityIdentifier("list.row.remote-age")
                .frame(maxHeight: .infinity)
            } else if !compact {
                Color.clear.frame(maxHeight: .infinity)
            }
        }
        .lineLimit(1)
    }
}

/// File counts by category, and lines added and removed; each opens its card.
struct ChangesColumn: View {
    let path: String
    let changes: ChangeSummary?
    let actions: WindowActions

    // Always a view, even an empty one, so that its column keeps its width in every row.
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if let changes { summary(changes) }
        }
        .font(Look.mono(10, .medium))
        .monospacedDigit()
        .lineLimit(1)
    }

    @ViewBuilder
    private func summary(_ changes: ChangeSummary) -> some View {
        HoverCard(help: changes.filesHelp) {
            band {
                Icon(changes.renamesIncomplete ? .triangleAlert : .file, 11)
                    .foregroundStyle(changes.renamesIncomplete ? Look.orange : Look.diffBlue)
                    .frame(width: 12)
                ForEach(changes.categories, id: \.category) { count in
                    Text(count.text).foregroundStyle(CategoryColor.of(count.category))
                }
            }
        } card: {
            ChangeCardView(card: changes.card)
        }
        .accessibilityIdentifier("list.row.change-files")
        HoverCard(help: changes.linesHelp, onShow: {
            actions.send(.diffPreview(.loadDiffPreview(path: path)))
        }) {
            band {
                Icon(.textAlignStart, 11).foregroundStyle(Look.diffBlue).frame(width: 12)
                if let added = changes.added { Text(added).foregroundStyle(Look.diffGreen) }
                if let removed = changes.removed { Text(removed).foregroundStyle(Look.diffRed) }
                if changes.linesUnknown { Text("—").foregroundStyle(Look.text3) }
            }
        } card: {
            DiffPreviewCard(preview: actions.cache.previews[path])
        }
        .accessibilityIdentifier("list.row.change-lines")
    }

    private func band<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing: 4) { content() }
            .frame(maxWidth: .infinity, minHeight: 12, maxHeight: 12, alignment: .leading)
    }
}

/// The card behind a row's file counts: each category's files, a few at most, and what stands for
/// the rest.
struct ChangeCardView: View {
    let card: ChangeCard

    var body: some View {
        PreviewShell(glyph: .file, title: "Changes", count: card.count, width: 480) {
            ForEach(Array(card.groups.enumerated()), id: \.element.category) { index, group in
                VStack(alignment: .leading, spacing: 0) {
                    HStack {
                        Text(group.title)
                        Spacer(minLength: 8)
                        Text(String(group.total)).monospacedDigit()
                    }
                    .font(Look.font(11))
                    .foregroundStyle(Look.text2)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .background(Look.sunken)
                    ForEach(group.files, id: \.path) { file in
                        FileRow(category: group.category, file: file)
                    }
                    if let more = group.more { PreviewNote(text: more, indent: 48) }
                }
                .overlay(alignment: .top) {
                    if index > 0 { Rectangle().fill(Look.borderSoft).frame(height: 1) }
                }
            }
            if let warning = card.warning { PreviewNote(text: warning, tint: Look.red, sunken: true) }
            if let note = card.note { PreviewNote(text: note, sunken: true) }
        }
        .accessibilityIdentifier("list.row.change-preview-files")
    }

    /// One file (`.change`): its letter in a small bordered box, its path, and what happened to it.
    private struct FileRow: View {
        let category: ChangeCategory
        let file: ChangedFile
        @State private var hovered = false

        var body: some View {
            HStack(spacing: 8) {
                Text(file.letter)
                    .font(Look.mono(11))
                    .foregroundStyle(CategoryColor.letter(category))
                    .frame(width: 22)
                    .padding(.vertical, 1)
                    .background(RoundedRectangle(cornerRadius: 3).fill(Look.content))
                    .overlay(RoundedRectangle(cornerRadius: 3).strokeBorder(Look.borderSoft, lineWidth: 1))
                VStack(alignment: .leading, spacing: 0) {
                    Text(file.path)
                        .font(Look.mono(12))
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .help(file.path)
                    Text(file.label).font(Look.font(11)).foregroundStyle(Look.text2)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 3)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(hovered ? Look.controlHover : .clear)
            .onHover { hovered = $0 }
            .accessibilityElement(children: .combine)
            .accessibilityLabel(file.label)
        }
    }
}

enum CategoryColor {
    /// A count in a row's change summary.
    static func of(_ category: ChangeCategory) -> Color {
        switch category {
        case .new, .added: Look.diffGreen
        case .modified: Look.diffOrange
        case .renamed: Look.diffBlue
        case .deleted: Look.diffRed
        }
    }

    /// A file's letter in a list of changes.
    static func letter(_ category: ChangeCategory) -> Color {
        switch category {
        case .new, .added: Look.green
        case .modified: Look.orange
        case .renamed: Look.blue
        case .deleted: Look.red
        }
    }
}

/// A plain word on the sunken ground (`.chip`).
struct Chip: View {
    let text: String
    let help: String

    var body: some View {
        Text(text)
            .font(Look.font(11, .medium))
            .lineLimit(1)
            .foregroundStyle(Look.text2)
            .padding(.horizontal, 5)
            .padding(.vertical, 1)
            .frame(minHeight: 18)
            .background(Capsule().fill(Look.sunken))
            .help(help)
    }
}

/// A mark the scan found, with its count card where it counts something. A count is an icon and
/// a number, never a sentence.
struct BadgeView: View {
    let badge: Badge
    let underParent: Bool

    var body: some View {
        Group {
            if let card = badge.card {
                HoverCard(help: badge.help) {
                    Pill(tint: tint) {
                        if let glyph { Icon(glyph, 11) }
                        Text(badge.text).monospacedDigit()
                    }
                } card: {
                    CountCardView(card: card, glyph: glyph)
                }
            } else {
                Pill(tint: tint) { Text(underParent ? badge.shortText ?? badge.text : badge.text) }
                    .help(badge.help)
                    .accessibilityLabel(badge.help)
            }
        }
        .fixedSize()
        .accessibilityIdentifier(surface)
    }

    private var glyph: Glyph? {
        switch badge.kind {
        case .workTrees: .folders
        case .unpushedBranches: .gitBranch
        case .stashes: .layers
        case .linkedWorkTree, .sequencer, .unusualUpstream, .readOnly: nil
        }
    }

    private var tint: Color {
        switch badge.kind {
        case .linkedWorkTree, .workTrees: Look.teal
        case .unpushedBranches, .sequencer: Look.orange
        case .stashes: Look.purple
        case .unusualUpstream: Look.indigo
        case .readOnly: Look.text2
        }
    }

    private var surface: String {
        switch badge.kind {
        case .linkedWorkTree, .workTrees: "list.row.worktree-badge"
        case .unpushedBranches: "list.row.unpushed-branches-badge"
        case .sequencer: "list.row.sequencer-badge"
        case .stashes: "list.row.stash-badge"
        case .unusualUpstream: "list.row.upstream-badge"
        case .readOnly: "list.row.read-only-badge"
        }
    }
}

/// Work trees, unpushed branches and stashes share a bounded list with a persistent heading and note.
struct CountCardView: View {
    let card: CountCard
    let glyph: Glyph?

    var body: some View {
        PreviewShell(glyph: glyph, title: card.title, width: 420) {
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    // Two stash entries can have the same summary.
                    ForEach(card.lines.indices, id: \.self) { index in
                        let line = card.lines[index]
                        HStack(alignment: .firstTextBaseline, spacing: 12) {
                            if !line.name.isEmpty {
                                Text(line.name)
                                    .font(Look.mono(11))
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            if !line.state.isEmpty {
                                Text(line.state)
                                    .font(Look.font(11))
                                    .foregroundStyle(Look.text2)
                                    .multilineTextAlignment(line.name.isEmpty ? .leading : .trailing)
                            }
                        }
                        .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: 280)
            if let note = card.note {
                PreviewNote(text: note, sunken: true)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .lineLimit(nil)
        .background(Look.raised.opacity(0.9))
    }
}
