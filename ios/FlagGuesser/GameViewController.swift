import MetalKit
import UIKit

/// The whole app: one Metal view that shows what the Rust core lays out,
/// sends it touches and carries out its effects.
///
/// The view is paused unless the core says it is animating; anything that
/// can change the picture calls `wake()`.
final class GameViewController: UIViewController {
    private let saveFile = SaveFile()
    private let game: Game
    private var renderer: Renderer?
    private let metalView = MTKView()

    /// The one finger being followed.
    private var finger: UITouch?
    private var darkIcons = true
    private var isInBackground = false

    private let impact = UIImpactFeedbackGenerator(style: .light)
    private let notification = UINotificationFeedbackGenerator()

    init() {
        game = Game(save: saveFile.read())
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("not used from a storyboard")
    }

    override func loadView() {
        view = metalView
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        guard let device = MTLCreateSystemDefaultDevice() else { fatalError("no Metal device") }
        do {
            renderer = try Renderer(device: device)
        } catch {
            fatalError("renderer: \(error)")
        }
        metalView.device = device
        metalView.colorPixelFormat = Renderer.pixelFormat
        // The colours are sRGB values; without this, wide-gamut screens
        // would show them too saturated.
        (metalView.layer as? CAMetalLayer)?.colorspace = CGColorSpace(name: CGColorSpace.sRGB)
        metalView.preferredFramesPerSecond = 120
        metalView.delegate = self

        let back = UIScreenEdgePanGestureRecognizer(target: self, action: #selector(swipedBack))
        back.edges = .left
        view.addGestureRecognizer(back)

        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: Self, _) in
            self.updateSystemDark()
        }
    }

    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        updateSystemDark()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        wake()
    }

    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        wake()
    }

    override var preferredStatusBarStyle: UIStatusBarStyle {
        darkIcons ? .darkContent : .lightContent
    }

    // MARK: Lifecycle

    func willEnterForeground() {
        isInBackground = false
        wake()
    }

    /// Metal can't draw in the background. Anything still to be saved is
    /// written now, since the app may not come back.
    func didEnterBackground() {
        isInBackground = true
        metalView.isPaused = true
        applyEffects()
    }

    private func wake() {
        if !isInBackground { metalView.isPaused = false }
    }

    private func updateSystemDark() {
        game.setSystemDark(traitCollection.userInterfaceStyle == .dark)
        wake()
    }

    // MARK: Input

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard finger == nil, let touch = touches.first else { return }
        finger = touch
        send(FgTouchDown, touch)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let finger, touches.contains(finger) else { return }
        send(FgTouchMove, finger)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let finger, touches.contains(finger) else { return }
        send(FgTouchUp, finger)
        self.finger = nil
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let finger, touches.contains(finger) else { return }
        send(FgTouchCancel, finger)
        self.finger = nil
    }

    private func send(_ phase: FgTouch, _ touch: UITouch) {
        let point = touch.location(in: view)
        game.touch(phase, x: point.x * pixelsPerPoint, y: point.y * pixelsPerPoint)
        wake()
    }

    /// A swipe from the left edge is Android's back button.
    @objc private func swipedBack(_ gesture: UIScreenEdgePanGestureRecognizer) {
        guard gesture.state == .ended else { return }
        // Where the swipe was heading decides, as in a navigation controller.
        let reach = gesture.translation(in: view).x + gesture.velocity(in: view).x * 0.2
        guard reach > view.bounds.width / 2 else { return }
        game.back()
        wake()
    }

    // MARK: Effects

    private func applyEffects() {
        for effect in game.takeEffects() {
            switch effect {
            case .save(let text): saveFile.write(text)
            case .tap: impact.impactOccurred()
            case .confirm: notification.notificationOccurred(.success)
            case .reject: notification.notificationOccurred(.error)
            case .statusBar(let darkIcons):
                self.darkIcons = darkIcons
                setNeedsStatusBarAppearanceUpdate()
            case .finish: break // iOS apps don't close themselves.
            }
        }
    }
}

extension GameViewController: MTKViewDelegate {
    func mtkView(_ view: MTKView, drawableSizeWillChange size: CGSize) {
        wake()
    }

    func draw(in view: MTKView) {
        guard !isInBackground, let drawable = view.currentDrawable else { return }
        let target = drawable.texture
        game.resize(
            width: target.width,
            height: target.height,
            scale: pixelsPerPoint,
            insetTop: view.safeAreaInsets.top * pixelsPerPoint,
            insetBottom: view.safeAreaInsets.bottom * pixelsPerPoint
        )
        let frame = game.frame(at: CACurrentMediaTime())
        renderer?.draw(frame, of: game, to: target) { $0.present(drawable) }
        applyEffects()
        view.isPaused = !game.isAnimating
    }

    /// From the drawable, since a zoomed display has another scale than
    /// the screen's nominal one.
    private var pixelsPerPoint: CGFloat {
        let width = metalView.bounds.width
        return width > 0 ? metalView.drawableSize.width / width : 1
    }
}
