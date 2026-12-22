import Foundation
import os

/// The game's save file, in Application Support.
struct SaveFile {
    private static let log = Logger(subsystem: "gr.flagguesser", category: "save")

    let url: URL

    init(directory: URL = .applicationSupportDirectory) {
        url = directory.appending(path: "flagguesser.txt")
    }

    /// The saved text, or nothing on the first start.
    func read() -> Data {
        (try? Data(contentsOf: url)) ?? Data()
    }

    /// Replaces the file in one step, so a crash mid-write never leaves a
    /// torn save behind.
    func write(_ text: Data) {
        do {
            try FileManager.default.createDirectory(
                at: url.deletingLastPathComponent(),
                withIntermediateDirectories: true
            )
            try text.write(to: url, options: .atomic)
        } catch {
            Self.log.error("save failed: \(error)")
        }
    }
}
