import GitDashBinding
import SwiftUI

extension PlanView {
    /// The plan as a confirmation, which is how its dialog is answered: the one action, when
    /// there is one, is choice 0, and it is never a danger action.
    var asked: GitDashBinding.Confirmation {
        GitDashBinding.Confirmation(
            title: title,
            message: "",
            actions: action.map { [Choice(label: $0, danger: false)] } ?? [],
            noDefault: false,
            dismiss: dismiss
        )
    }
}

/// What a fetched Push or Sync plan holds: its sections of repositories, written ones marked
/// apart from those left alone, with what is to be said beneath them.
struct PlanBody: View {
    let plan: PlanView

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let note = plan.note {
                Text(note).fixedSize(horizontal: false, vertical: true)
            }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    ForEach(Array(plan.sections.enumerated()), id: \.offset) { _, section in
                        PlanSectionView(section: section)
                    }
                }
                .padding(.leading, 2)
                .padding(.trailing, 8)
            }
            .frame(maxHeight: 320)
            .fixedSize(horizontal: false, vertical: true)
            Text(plan.footnote)
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("sync.plan-summary")
    }
}

private struct PlanSectionView: View {
    let section: PlanSection

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let heading = section.heading {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(heading).font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                    Text("\(section.entries.count)").font(.caption).foregroundStyle(.tertiary)
                }
                .accessibilityElement(children: .combine)
            }
            ForEach(section.entries, id: \.path) { entry in
                PlanRow(entry: entry, writes: section.writes)
            }
        }
    }
}

private struct PlanRow: View {
    let entry: PlanEntry
    let writes: Bool

    var body: some View {
        if entry.receipt == nil {
            content
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(entry.name), \(entry.fact), \(entry.detail)")
        } else {
            content
        }
    }

    private var content: some View {
        HStack(alignment: .top, spacing: 8) {
            RoundedRectangle(cornerRadius: 1.5)
                .fill(writes ? Color.accentColor : Color.orange)
                .frame(width: 3)
            VStack(alignment: .leading, spacing: 1) {
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                    Text(entry.name).font(.body.monospaced().weight(.semibold))
                        .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 8)
                    Text(entry.fact).monospacedDigit().lineLimit(1).fixedSize()
                }
                if let receipt = entry.receipt {
                    PlanReceipt(receipt: receipt)
                } else if !entry.detail.isEmpty {
                    Text(entry.detail)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .padding(.vertical, 1)
    }
}

/// An operation that is the reason a repository is in the plan, with what git said behind a
/// disclosure, so a long transcript never pushes the plan's own rows off the screen.
private struct PlanReceipt: View {
    let receipt: Receipt
    @State private var open = false

    var body: some View {
        let color = ReceiptMark(tone: receipt.tone).color
        if receipt.gitSays == nil && receipt.advice == nil {
            Text(receipt.message)
                .font(.caption.monospaced())
                .foregroundStyle(color)
                .fixedSize(horizontal: false, vertical: true)
                .help(receipt.help)
        } else {
            DisclosureGroup(isExpanded: $open) {
                VStack(alignment: .leading, spacing: 4) {
                    if let advice = receipt.advice {
                        Text(advice).font(.caption).fixedSize(horizontal: false, vertical: true)
                    }
                    if let said = receipt.gitSays {
                        Text(said)
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                .padding(.top, 2)
            } label: {
                Text(receipt.message)
                    .font(.caption.monospaced())
                    .foregroundStyle(color)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .help(receipt.help)
        }
    }
}
