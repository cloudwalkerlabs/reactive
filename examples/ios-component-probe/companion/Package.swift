// swift-tools-version: 6.0

import PackageDescription

let package = Package(
    name: "KaleProbeCompanion",
    platforms: [.iOS(.v16)],
    products: [.library(name: "KaleProbeCompanion", targets: ["KaleProbeCompanion"])],
    targets: [.target(name: "KaleProbeCompanion", resources: [.process("Resources")])]
)
