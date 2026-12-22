import Metal
import Testing
import UIKit

/// Draws every screen in `docs/` with Metal and compares it with the
/// screenshot that OpenGL ES made of the same frame.
@MainActor
struct ScenesTests {
    /// Limits for the difference of one channel and for the mean over the
    /// picture, out of 255. The two round and filter a little differently.
    private let maxDifference = 3
    private let maxMean = 0.1

    @Test func metalMatchesTheOpenGLScreenshots() throws {
        let docs = try #require(Bundle(for: Renderer.self).url(forResource: "docs", withExtension: nil))
        let device = try #require(MTLCreateSystemDefaultDevice())
        let renderer = try Renderer(device: device)
        let game = Game(save: Data())
        var names: [String] = []

        while let scene = game.scene(names.count) {
            names.append(scene.name)
            let target = try makeTarget(device, scene.frame.globals)
            let commands = try #require(renderer.draw(scene.frame, of: game, to: target))
            commands.waitUntilCompleted()
            #expect(commands.error == nil)
            let drawn = Picture(halving: target)
            if let png = drawn.png { Attachment.record(png, named: "\(scene.name).png") }

            let expected = try Picture(contentsOf: docs.appending(path: "\(scene.name).png"))
            try #require(drawn.width == expected.width && drawn.height == expected.height)
            let differences = zip(drawn.rgba, expected.rgba).map { abs(Int($0) - Int($1)) }
            let largest = differences.max() ?? 255
            let mean = Double(differences.reduce(0, +)) / Double(differences.count)
            #expect(largest <= maxDifference, "\(scene.name)")
            #expect(mean <= maxMean, "\(scene.name)")
        }

        // Every picture was compared, and none was left out of the scenes.
        let files = try FileManager.default.contentsOfDirectory(atPath: docs.path)
        let pictures = files.filter { $0.hasSuffix(".png") }.map { String($0.dropLast(4)) }
        #expect(names.sorted() == pictures.sorted())
    }

    /// The list of missed flags scrolls under its clip. No screen in `docs/`
    /// has a list that long.
    @Test func drawsOnlyInsideTheClip() throws {
        let device = try #require(MTLCreateSystemDefaultDevice())
        var globals = FgGlobals()
        (globals.width, globals.height, globals.dp) = (8, 8, 1)
        var panel = FgQuad()
        panel.quad = FgRect(x: 0, y: 0, w: 8, h: 8)
        panel.rect = panel.quad
        panel.tint = (1, 0, 0, 1)
        panel.alpha = 1
        panel.clip = (2, 3, 4, 1)
        let target = try makeTarget(device, globals)

        let commands = try withUnsafePointer(to: panel) { quads in
            let frame = FgFrame(globals: globals, quads: quads, quad_count: 1)
            return try Renderer(device: device).draw(frame, of: Game(save: Data()), to: target)
        }
        try #require(commands).waitUntilCompleted()

        let pixels = bgra(of: target)
        let red = (0..<64).filter { pixels[$0 * 4 + 2] == 255 && pixels[$0 * 4] == 0 }
        #expect(red == [26, 27, 28, 29])
    }

    private func makeTarget(_ device: any MTLDevice, _ globals: FgGlobals) throws -> any MTLTexture {
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: Renderer.pixelFormat,
            width: Int(globals.width),
            height: Int(globals.height),
            mipmapped: false
        )
        descriptor.usage = .renderTarget
        descriptor.storageMode = .shared
        return try #require(device.makeTexture(descriptor: descriptor))
    }
}

private func bgra(of texture: any MTLTexture) -> [UInt8] {
    let stride = texture.width * 4
    var bytes = [UInt8](repeating: 0, count: stride * texture.height)
    texture.getBytes(
        &bytes,
        bytesPerRow: stride,
        from: MTLRegionMake2D(0, 0, texture.width, texture.height),
        mipmapLevel: 0
    )
    return bytes
}

private struct Picture {
    let width: Int
    let height: Int
    let rgba: [UInt8]

    /// Half the size of a BGRA texture, with the same 2×2 box filter as
    /// examples/screenshots.rs.
    init(halving texture: any MTLTexture) {
        let stride = texture.width * 4
        let bgra = bgra(of: texture)
        width = texture.width / 2
        height = texture.height / 2
        var out = [UInt8](repeating: 0, count: width * height * 4)
        for y in 0..<height {
            for x in 0..<width {
                for (channel, source) in [2, 1, 0, 3].enumerated() {
                    let i = 2 * y * stride + 8 * x + source
                    let sum = Int(bgra[i]) + Int(bgra[i + 4]) + Int(bgra[i + stride]) + Int(bgra[i + stride + 4])
                    out[(y * width + x) * 4 + channel] = UInt8((sum + 2) / 4)
                }
            }
        }
        rgba = out
    }

    /// The stored bytes of a PNG, with no colour conversion.
    init(contentsOf file: URL) throws {
        let image = try #require(UIImage(contentsOfFile: file.path)?.cgImage, "\(file.path)")
        let data = try #require(image.dataProvider?.data as Data?)
        try #require(image.bitsPerPixel == 32)
        width = image.width
        height = image.height
        rgba = (0..<image.height).flatMap { y in
            data[(y * image.bytesPerRow)..<(y * image.bytesPerRow + image.width * 4)]
        }
    }

    var png: Data? {
        guard let provider = CGDataProvider(data: Data(rgba) as CFData),
              let space = CGColorSpace(name: CGColorSpace.sRGB),
              let image = CGImage(
                  width: width,
                  height: height,
                  bitsPerComponent: 8,
                  bitsPerPixel: 32,
                  bytesPerRow: width * 4,
                  space: space,
                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                  provider: provider,
                  decode: nil,
                  shouldInterpolate: false,
                  intent: .defaultIntent
              )
        else { return nil }
        return UIImage(cgImage: image).pngData()
    }
}
