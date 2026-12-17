// swift-tools-version: 6.0
import PackageDescription

// Build the wgpu bridge first: cd bridge && cargo build --release
let package = Package(
    name: "HeadsetSpike",
    platforms: [.macOS("27.0")],
    targets: [
        .target(name: "CBridge", cSettings: [.unsafeFlags(["-fobjc-arc"])], linkerSettings: [.linkedFramework("ARKit")]),
        .executableTarget(
            name: "HeadsetSpike",
            dependencies: ["CBridge"],
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: [.unsafeFlags(["-L", "bridge/target/release", "-lheadset_bridge"])]
        ),
    ]
)
