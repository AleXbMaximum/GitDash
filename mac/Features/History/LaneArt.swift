import AppKit
import GitDashBinding

/// The lanes of one commit row, drawn with Core Graphics: the row's picture is its dot and the
/// lines the graph says touch it, so a row draws the same whatever rows are around it.
enum LaneArt {
    static let rowHeight: CGFloat = 26
    static let laneWidth: CGFloat = 12
    /// Lanes beyond this clip away rather than take the description's room.
    static let maxLanes = 8

    private static let palette: [NSColor] = [
        .systemBlue, .systemPurple, .systemGreen, .systemOrange,
        .systemTeal, .systemPink, .systemIndigo, .systemCyan,
    ]

    static func color(_ line: Line) -> NSColor {
        palette[Int(line.color) % palette.count]
    }

    static func width(lanes: Int) -> CGFloat {
        CGFloat(min(max(lanes, 1), maxLanes)) * laneWidth
    }

    /// `origin` is the lane column's left edge; the context is flipped, y runs down the row.
    static func draw(_ row: DrawnRow, in context: CGContext, origin: CGFloat, height: CGFloat = rowHeight) {
        let middle = height / 2
        func x(_ line: Line) -> CGFloat { origin + CGFloat(line.lane) * laneWidth + laneWidth / 2 }
        let dot = x(row.lane)

        context.saveGState()
        context.setLineWidth(1.5)
        context.setLineCap(.round)
        for line in row.through {
            stroke(context, line) {
                context.move(to: CGPoint(x: x(line), y: 0))
                context.addLine(to: CGPoint(x: x(line), y: height))
            }
        }
        for line in row.froms {
            stroke(context, line) { bend(context, from: CGPoint(x: x(line), y: 0), to: CGPoint(x: dot, y: middle)) }
        }
        for line in row.tos {
            stroke(context, line) { bend(context, from: CGPoint(x: dot, y: middle), to: CGPoint(x: x(line), y: height)) }
        }
        let center = CGPoint(x: dot, y: middle)
        if row.head {
            context.setStrokeColor(color(row.lane).cgColor)
            context.setLineWidth(1.5)
            context.strokeEllipse(in: CGRect(x: center.x - 5.5, y: center.y - 5.5, width: 11, height: 11))
        }
        context.setFillColor(color(row.lane).cgColor)
        context.fillEllipse(in: CGRect(x: center.x - 3, y: center.y - 3, width: 6, height: 6))
        context.restoreGState()
    }

    private static func stroke(_ context: CGContext, _ line: Line, _ path: () -> Void) {
        context.beginPath()
        path()
        context.setStrokeColor(color(line).cgColor)
        context.strokePath()
    }

    private static func bend(_ context: CGContext, from start: CGPoint, to end: CGPoint) {
        context.move(to: start)
        if start.x == end.x {
            context.addLine(to: end)
        } else {
            let middle = (start.y + end.y) / 2
            context.addCurve(
                to: end, control1: CGPoint(x: start.x, y: middle), control2: CGPoint(x: end.x, y: middle)
            )
        }
    }
}
