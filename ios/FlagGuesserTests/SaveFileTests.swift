import Foundation
import Testing

/// Application Support does not exist until an app creates it, so the first
/// save of a fresh install is the one that can get lost.
@Test func savesIntoAFolderThatDoesNotExistYet() {
    let folder = URL.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: folder) }
    let file = SaveFile(directory: folder)
    #expect(file.read().isEmpty)

    file.write(Data("first".utf8))
    file.write(Data("second".utf8))

    #expect(SaveFile(directory: folder).read() == Data("second".utf8))
}
