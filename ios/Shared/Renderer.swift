import Metal

/// Draws a frame of quads with Metal, in a single pass.
///
/// The counterpart of `src/gl.rs`. Rust has already worked out where every
/// quad goes and rasterised its image, so this only uploads and draws.
@MainActor
final class Renderer {
    static let pixelFormat = MTLPixelFormat.bgra8Unorm
    /// Textures not drawn for this many frames are dropped, as in Rust.
    private static let keepFrames = 300

    enum Failure: Error {
        case noQueue
    }

    private struct Texture {
        let texture: any MTLTexture
        var lastUsed: Int
    }

    private let device: any MTLDevice
    private let queue: any MTLCommandQueue
    private let backdrop: any MTLRenderPipelineState
    private let panel: any MTLRenderPipelineState
    private let image: any MTLRenderPipelineState
    private var textures: [UInt64: Texture] = [:]
    private var frameCount = 0

    init(device: any MTLDevice) throws {
        guard let queue = device.makeCommandQueue() else { throw Failure.noQueue }
        let library = try device.makeDefaultLibrary(bundle: Bundle(for: Renderer.self))

        func pipeline(vertex: String, fragment: String, blends: Bool) throws -> any MTLRenderPipelineState {
            let descriptor = MTLRenderPipelineDescriptor()
            descriptor.vertexFunction = library.makeFunction(name: vertex)
            descriptor.fragmentFunction = library.makeFunction(name: fragment)
            if let target = descriptor.colorAttachments[0] {
                target.pixelFormat = Self.pixelFormat
                target.isBlendingEnabled = blends
                // Premultiplied alpha.
                target.sourceRGBBlendFactor = .one
                target.sourceAlphaBlendFactor = .one
                target.destinationRGBBlendFactor = .oneMinusSourceAlpha
                target.destinationAlphaBlendFactor = .oneMinusSourceAlpha
            }
            return try device.makeRenderPipelineState(descriptor: descriptor)
        }

        self.device = device
        self.queue = queue
        backdrop = try pipeline(vertex: "screen_vertex", fragment: "backdrop_fragment", blends: false)
        panel = try pipeline(vertex: "quad_vertex", fragment: "panel_fragment", blends: true)
        image = try pipeline(vertex: "quad_vertex", fragment: "image_fragment", blends: true)
    }

    /// Draws the last frame of `game` into `target`, which has the size the
    /// frame was laid out for, and returns the committed commands.
    /// `beforeCommit` can add to them, for example to present a drawable.
    @discardableResult
    func draw(
        _ frame: FgFrame,
        of game: Game,
        to target: any MTLTexture,
        beforeCommit: (any MTLCommandBuffer) -> Void = { _ in }
    ) -> (any MTLCommandBuffer)? {
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target
        // The backdrop covers every pixel, so there is nothing to clear.
        pass.colorAttachments[0].loadAction = .dontCare
        pass.colorAttachments[0].storeAction = .store
        guard let commands = queue.makeCommandBuffer(),
              let encoder = commands.makeRenderCommandEncoder(descriptor: pass)
        else { return nil }

        frameCount += 1
        var globals = frame.globals
        encoder.setVertexBytes(&globals, length: MemoryLayout<FgGlobals>.stride, index: 0)
        encoder.setFragmentBytes(&globals, length: MemoryLayout<FgGlobals>.stride, index: 0)
        encoder.setRenderPipelineState(backdrop)
        encoder.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4)
        draw(UnsafeBufferPointer(start: frame.quads, count: frame.quad_count), of: game, with: encoder)
        encoder.endEncoding()

        beforeCommit(commands)
        commands.commit()
        textures = textures.filter { frameCount - $0.value.lastUsed <= Self.keepFrames }
        return commands
    }

    private func draw(
        _ quads: UnsafeBufferPointer<FgQuad>,
        of game: Game,
        with encoder: any MTLRenderCommandEncoder
    ) {
        guard let start = quads.baseAddress, !quads.isEmpty,
              let buffer = device.makeBuffer(
                  bytes: start,
                  length: quads.count * MemoryLayout<FgQuad>.stride,
                  options: .storageModeShared
              )
        else { return }
        encoder.setVertexBuffer(buffer, offset: 0, index: 1)
        encoder.setFragmentBuffer(buffer, offset: 0, index: 1)

        for (index, quad) in quads.enumerated() {
            if quad.kind == FgKindPanel.rawValue {
                encoder.setRenderPipelineState(panel)
            } else {
                guard let texture = texture(quad.texture, of: game) else { continue }
                encoder.setRenderPipelineState(image)
                encoder.setFragmentTexture(texture, index: 0)
            }
            encoder.setScissorRect(MTLScissorRect(
                x: Int(quad.clip.0),
                y: Int(quad.clip.1),
                width: Int(quad.clip.2),
                height: Int(quad.clip.3)
            ))
            encoder.drawPrimitives(
                type: .triangleStrip,
                vertexStart: 0,
                vertexCount: 4,
                instanceCount: 1,
                baseInstance: index
            )
        }
    }

    /// The texture for an id, uploaded the first time it is needed.
    private func texture(_ id: UInt64, of game: Game) -> (any MTLTexture)? {
        if let texture = textures[id]?.texture {
            textures[id]?.lastUsed = frameCount
            return texture
        }
        guard let texture = game.withImage(id, upload) else { return nil }
        textures[id] = Texture(texture: texture, lastUsed: frameCount)
        return texture
    }

    private func upload(_ image: FgImage) -> (any MTLTexture)? {
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: image.bytes_per_pixel == 4 ? .rgba8Unorm : .r8Unorm,
            width: Int(image.width),
            height: Int(image.height),
            mipmapped: false
        )
        descriptor.usage = .shaderRead
        descriptor.storageMode = .shared
        let texture = device.makeTexture(descriptor: descriptor)
        texture?.replace(
            region: MTLRegionMake2D(0, 0, Int(image.width), Int(image.height)),
            mipmapLevel: 0,
            withBytes: image.data,
            bytesPerRow: Int(image.width * image.bytes_per_pixel)
        )
        return texture
    }
}
