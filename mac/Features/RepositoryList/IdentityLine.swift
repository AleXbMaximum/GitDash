import SwiftUI

/// What gives way first when the first line of a row is too narrow, in this order:
/// the marks, then the account and the repository's name, then the branch.
nonisolated enum IdentityRole: Sendable {
    case fixed
    case branch
    case name
    case marks
}

private nonisolated struct RoleKey: LayoutValueKey {
    static let defaultValue = IdentityRole.fixed
}

extension View {
    func identityRole(_ role: IdentityRole) -> some View { layoutValue(key: RoleKey.self, value: role) }
}

/// The first line of a row. The branch name owns it: it keeps up to half the line, the name keeps
/// at least 80 points and takes up to 60% of it, and the badges give way before either. The
/// signed-out mark is never shortened or dropped, because it says why the row cannot reach its remote.
struct IdentityLine: SwiftUI.Layout {
    var spacing: CGFloat = 5
    static let nameFloor: CGFloat = 80
    static let branchFloor: CGFloat = 36

    private struct Slot {
        var ideal: CGFloat
        var floor: CGFloat
        var role: IdentityRole
    }

    private func slots(_ subviews: Subviews, width: CGFloat) -> [Slot] {
        subviews.map { subview in
            let ideal = subview.sizeThatFits(.unspecified).width
            switch subview[RoleKey.self] {
            case .fixed: return Slot(ideal: ideal, floor: ideal, role: .fixed)
            case .branch:
                return Slot(ideal: min(ideal, width * 0.5), floor: min(ideal, Self.branchFloor), role: .branch)
            case .name:
                return Slot(ideal: min(ideal, width * 0.6), floor: min(ideal, Self.nameFloor), role: .name)
            case .marks: return Slot(ideal: ideal, floor: 0, role: .marks)
            }
        }
    }

    private func widths(_ subviews: Subviews, within width: CGFloat) -> [CGFloat] {
        var slots = slots(subviews, width: width)
        let gaps = spacing * CGFloat(max(0, slots.count - 1))
        var over = slots.reduce(0) { $0 + $1.ideal } + gaps - width
        for role in [IdentityRole.marks, .name, .branch] where over > 0 {
            let group = slots.indices.filter { slots[$0].role == role }
            let room = group.reduce(0) { $0 + slots[$1].ideal - slots[$1].floor }
            guard room > 0 else { continue }
            let cut = min(over, room)
            for index in group {
                let share = (slots[index].ideal - slots[index].floor) / room
                slots[index].ideal -= cut * share
            }
            over -= cut
        }
        return slots.map { max(0, $0.ideal) }
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let height = subviews.map { $0.sizeThatFits(.unspecified).height }.max() ?? 0
        guard let limit = proposal.width, limit.isFinite else {
            let full = subviews.reduce(0) { $0 + $1.sizeThatFits(.unspecified).width }
            return CGSize(width: full + spacing * CGFloat(max(0, subviews.count - 1)), height: height)
        }
        let used = widths(subviews, within: limit).reduce(0, +) + spacing * CGFloat(max(0, subviews.count - 1))
        return CGSize(width: min(limit, used), height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX
        for (subview, width) in zip(subviews, widths(subviews, within: bounds.width)) {
            subview.place(
                at: CGPoint(x: x, y: bounds.midY),
                anchor: .leading,
                proposal: ProposedViewSize(width: width, height: bounds.height)
            )
            x += width + spacing
        }
    }
}
