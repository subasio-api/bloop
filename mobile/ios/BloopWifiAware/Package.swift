// swift-tools-version:5.9
import PackageDescription

// Wi-Fi Aware Nearby link for iPhone (C12, item 58). Needs a Mac to build and test:
// `swift test` in this folder. The logic is plain Swift; only `SystemRadio.swift` touches Apple's WiFiAware framework.
let package = Package(
    name: "BloopWifiAware",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [.library(name: "BloopWifiAware", targets: ["BloopWifiAware"])],
    targets: [
        .target(name: "BloopWifiAware"),
        .testTarget(name: "BloopWifiAwareTests", dependencies: ["BloopWifiAware"]),
    ]
)
