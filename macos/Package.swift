// swift-tools-version: 6.2
// The macOS app. `macos/build-core.sh` first: it makes the binary target and
// Sources/Visionaire/Core.
import PackageDescription

let package = Package(
    name: "Visionaire",
    platforms: [.macOS(.v26)],
    targets: [
        .binaryTarget(name: "VisionaireFFI", path: "build/VisionaireFFI.xcframework"),
        // A copy of ~/dev/islands.
        .target(name: "Islands", path: "Sources/Islands"),
        .executableTarget(
            name: "Visionaire",
            dependencies: ["VisionaireFFI", "Islands"],
            path: "Sources/Visionaire",
            linkerSettings: [
                .linkedFramework("CoreFoundation"),
                .linkedFramework("CoreServices"),
                .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
                .linkedLibrary("iconv"),
            ]
        ),
    ],
    swiftLanguageModes: [.v6]
)
