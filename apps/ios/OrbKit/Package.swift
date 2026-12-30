// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "OrbKit",
    platforms: [.iOS(.v18), .macOS(.v15)],
    products: [.library(name: "OrbKit", targets: ["OrbKit"])],
    targets: [
        .target(name: "OrbKit"),
        .testTarget(name: "OrbKitTests", dependencies: ["OrbKit"], resources: [.copy("events.jsonl"), .copy("book.xlsx")]),
    ]
)
