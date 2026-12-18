import ClientCache
import GitDashBinding
import SwiftUI

/// What GitDash actually ran, newest first: every engine call this session made, each opening to
/// the Git commands behind it. The pane only reads the client's log; closing it answers nothing.
struct GitLogBody: View {
    let words: GitLogWords
    let cache: ClientCache
    let actions: WindowActions
    let close: () -> Void
    @State private var expanded: Set<String> = []

    /// The log scrolls past this; a short one takes only the room its rows need.
    private static let listHeight: CGFloat = 320

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(words.title).font(.headline)
            Text(words.message)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Toggle(words.tracing, isOn: Binding(
                    get: { cache.gitTracing },
                    set: { actions.send(.gitLog(.setGitTracing(on: $0))) }
                ))
                .toggleStyle(.checkbox)
                .accessibilityIdentifier("git-log.trace-toggle")
                Spacer()
                Button(words.clear) { actions.send(.gitLog(.clearGitLog)) }
                    .buttonStyle(.link)
                    .disabled(cache.engineLog.isEmpty)
                    .accessibilityIdentifier("git-log.clear")
            }
            log
            HStack {
                Spacer()
                Button(words.close, action: close)
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("git-log.close")
            }
        }
        .onExitCommand(perform: close)
    }

    @ViewBuilder private var log: some View {
        let calls = GitLogCalls.newestFirst(cache.engineLog)
        if calls.isEmpty {
            Text(words.empty)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, minHeight: 120)
                .accessibilityIdentifier("git-log.empty")
        } else {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(calls) { call in
                        GitLogLine(
                            call: call,
                            open: expanded.contains(call.id),
                            toggle: { if !expanded.insert(call.id).inserted { expanded.remove(call.id) } }
                        )
                        Divider()
                    }
                }
            }
            .frame(height: expanded.isEmpty ? min(Self.listHeight, CGFloat(calls.count) * 33 + 2) : Self.listHeight)
            .background(.quaternary.opacity(0.4), in: RoundedRectangle(cornerRadius: 6))
            .accessibilityLabel(words.title)
        }
    }
}

/// One engine call with a name that survives the log growing: two calls of one moment and one
/// command are told apart by how many came before them.
struct GitLogCall: Identifiable {
    let id: String
    let entry: EngineLogEntry
}

enum GitLogCalls {
    static func newestFirst(_ entries: [EngineLogEntry]) -> [GitLogCall] {
        var seen: [String: Int] = [:]
        var calls: [GitLogCall] = []
        calls.reserveCapacity(entries.count)
        for entry in entries {
            let base = "\(entry.at)|\(entry.arguments.joined(separator: " "))"
            let count = seen[base, default: 0]
            seen[base] = count + 1
            calls.append(GitLogCall(id: "\(base)|\(count)", entry: entry))
        }
        return calls.reversed()
    }
}

private struct GitLogLine: View {
    let call: GitLogCall
    let open: Bool
    let toggle: () -> Void

    var body: some View {
        let row = call.entry.row
        let detail = row.detail
        VStack(alignment: .leading, spacing: 4) {
            Button(action: toggle) {
                HStack(spacing: 8) {
                    Image(systemName: open ? "chevron.down" : "chevron.right")
                        .font(.caption2)
                        .opacity(detail == nil ? 0 : 1)
                        .frame(width: 10)
                    Text(row.time).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                    Text(row.command)
                        .font(.callout.monospaced())
                        .foregroundStyle(call.entry.ok ? Color.primary : Color.red)
                        .lineLimit(1)
                        .truncationMode(.tail)
                    Spacer(minLength: 8)
                    if let count = row.gitCount {
                        Text(count).font(.caption).foregroundStyle(.secondary)
                    }
                    Text(row.duration).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(detail == nil)
            .help(row.hint)
            .accessibilityValue(detail == nil ? "" : (open ? "expanded" : "collapsed"))
            .accessibilityIdentifier("git-log.entry")
            if open, let detail {
                Text(detail)
                    .font(.caption.monospaced())
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.leading, 18)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
    }
}
