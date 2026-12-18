import CoreGraphics
import Foundation

let args = CommandLine.arguments
guard CGPreflightScreenCaptureAccess(), let pid = Int(args[1]),
      let windows = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]]
else {
    FileHandle.standardError.write(Data("Window capture requires Screen Recording permission.\n".utf8))
    exit(1)
}

let candidates = windows.filter {
    ($0[kCGWindowOwnerPID as String] as? Int) == pid &&
    ($0[kCGWindowOwnerName as String] as? String) == "GitDash" &&
    ($0[kCGWindowLayer as String] as? Int) == 0
}
guard candidates.count == (args[2] == "changes" ? 2 : 1),
      let id = candidates.first?[kCGWindowNumber as String] as? UInt32 else { exit(1) }
print(id)
