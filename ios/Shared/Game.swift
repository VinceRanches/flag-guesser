import Foundation

/// The Rust core behind its C API (`include/flagguesser.h`).
@MainActor
final class Game {
    enum Effect {
        case save(Data)
        case tap, confirm, reject
        case statusBar(darkIcons: Bool)
        case finish
    }

    // Only the main actor uses the pointer; the last reference frees it.
    nonisolated(unsafe) private let app: OpaquePointer

    /// Starts from the contents of the save file, empty if there is none.
    init(save: Data) {
        app = save.withUnsafeBytes { bytes in
            fg_new(bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
        }
    }

    deinit {
        fg_free(app)
    }

    /// Screen size and safe area in pixels, and pixels per point.
    func resize(width: Int, height: Int, scale: CGFloat, insetTop: CGFloat, insetBottom: CGFloat) {
        fg_resize(app, Float(width), Float(height), Float(scale), Float(insetTop), Float(insetBottom))
    }

    /// A touch at a position in pixels.
    func touch(_ phase: FgTouch, x: CGFloat, y: CGFloat) {
        fg_touch(app, phase, Float(x), Float(y))
    }

    func back() {
        fg_back(app)
    }

    func setSystemDark(_ dark: Bool) {
        fg_set_system_dark(app, dark)
    }

    /// Whether another frame is needed.
    var isAnimating: Bool {
        fg_is_animating(app)
    }

    /// Lays out the screen. The quads are valid until the next call.
    func frame(at time: TimeInterval) -> FgFrame {
        fg_frame(app, time).pointee
    }

    /// Calls `body` with the pixels of a texture named by the last frame.
    func withImage<T>(_ id: UInt64, _ body: (FgImage) -> T?) -> T? {
        var image = FgImage()
        return fg_texture(app, id, &image) ? body(image) : nil
    }

    /// Takes the effects that are waiting to be carried out.
    func takeEffects() -> [Effect] {
        var effects: [Effect] = []
        var next = FgEffect()
        while fg_next_effect(app, &next) {
            switch next.kind {
            case FgEffectSave: effects.append(.save(Data(bytes: next.text, count: next.text_len)))
            case FgEffectHapticTap: effects.append(.tap)
            case FgEffectHapticConfirm: effects.append(.confirm)
            case FgEffectHapticReject: effects.append(.reject)
            case FgEffectDarkStatusBar: effects.append(.statusBar(darkIcons: true))
            case FgEffectLightStatusBar: effects.append(.statusBar(darkIcons: false))
            case FgEffectFinish: effects.append(.finish)
            default: assertionFailure("unknown effect \(next.kind)")
            }
        }
        return effects
    }

    #if SCENES
    /// A screen shown in `docs/`, or nil past the last one.
    func scene(_ index: Int) -> (name: String, frame: FgFrame)? {
        var name: UnsafePointer<CChar>?
        guard let frame = fg_scene(app, index, &name), let name else { return nil }
        return (String(cString: name), frame.pointee)
    }
    #endif
}
