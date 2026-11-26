// swift-tools-version: 6.0

import PackageDescription

let package = Package(
    name: "skank",
    products: [
        .library(name: "skank", targets: ["skank"])
    ],
    targets: [
        .target(name: "skank"),
        .testTarget(name: "skankTests", dependencies: ["skank"]),
    ]
)
