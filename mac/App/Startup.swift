import GitDashBinding
import AppKit
import ClientCache
import Foundation

/// Where the app keeps its data and starts looking for repositories, and the connection to the
/// client built from them. The Rust adapters are named in `mac/bridge/src/start.rs`.
enum Startup {
    static func connect(effects: @escaping @MainActor @Sendable (PlatformEffect) -> Void) -> ClientConnection {
        let folders = folders()
        return ClientConnection(
            dataFolder: folders.data,
            startingFolder: folders.starting,
            adoptFrom: folders.adoptFrom,
            effects: effects
        )
    }

    private struct Folders {
        let data: String
        let starting: String
        /// The data folder of the app whose settings are copied on the first launch.
        let adoptFrom: String?
    }

    #if DEVELOPMENT_FOLDERS
    /// A development build never reads the user's own settings or repositories: both folders
    /// come from the environment, and no settings are copied from anywhere.
    private static func folders() -> Folders {
        let environment = ProcessInfo.processInfo.environment
        guard let data = environment["GITDASH_NATIVE_DATA"],
              let starting = environment["GITDASH_NATIVE_FOLDER"]
        else {
            fatalError("GITDASH_NATIVE_DATA, GITDASH_NATIVE_FOLDER unset")
        }
        return Folders(data: data, starting: starting, adoptFrom: nil)
    }

    /// For screenshots: GITDASH_NATIVE_WIDTH sets the window's width.
    static func prepare(_ window: NSWindow) {
        let environment = ProcessInfo.processInfo.environment
        if let width = environment["GITDASH_NATIVE_WIDTH"].flatMap(Double.init) {
            window.setContentSize(NSSize(width: width, height: 700))
        }
    }
    #else
    private static func folders() -> Folders {
        let files = FileManager.default
        let support = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let identifier = Bundle.main.bundleIdentifier ?? "io.github.alexbmaximum.GitDash"
        return Folders(
            data: support.appending(path: identifier).path(percentEncoded: false),
            starting: files.homeDirectoryForCurrentUser.appending(path: "Code").path(percentEncoded: false),
            adoptFrom: nil
        )
    }

    static func prepare(_ window: NSWindow) {}
    #endif
}
