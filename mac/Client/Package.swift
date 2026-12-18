// swift-tools-version: 6.2

import PackageDescription

// `Sources/Binding` and `Generated/include` are written by `npm run bindings`; `.ffi/` holds the
// library they call, which `mac/scripts/build.sh` builds.
let strict: [SwiftSetting] = [
    .treatAllWarnings(as: .error),
    .enableUpcomingFeature("ExistentialAny"),
]

let package = Package(
    name: "Client",
    platforms: [.macOS("27.0")],
    products: [
        .library(name: "GitDashBinding", targets: ["GitDashBinding"]),
        .library(name: "ClientCache", targets: ["ClientCache"]),
    ],
    targets: [
        .binaryTarget(name: "GitDashFFI", path: ".ffi/GitDashFFI.xcframework"),
        // UniFFI's output, as generated. Only the cache and the app are held to `strict`. Not called
        // `Binding`, which SwiftUI's type of that name would hide.
        .target(name: "GitDashBinding", dependencies: ["GitDashFFI"], path: "Sources/Binding"),
        .target(name: "ClientCache", dependencies: ["GitDashBinding"], swiftSettings: strict),
        .testTarget(
            name: "ClientCacheTests",
            dependencies: ["ClientCache", "GitDashBinding"],
            resources: [.copy("Fixtures")],
            swiftSettings: strict
        ),
    ],
    swiftLanguageModes: [.v6]
)
