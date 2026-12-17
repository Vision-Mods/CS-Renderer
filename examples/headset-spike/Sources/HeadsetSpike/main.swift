// M6/M11 spike (macOS 27+): opens a remote immersive space on a Vision Pro from a Mac app and draws CS3D Renderer’s headset renderer
// (a synthetic scene of cards in a window floating in front of the player) with the eyes' tracked poses, through
// wgpu's Metal HAL (create_texture_from_hal), foveation off, logging frame pacing.
import CBridge
import CompositorServices
import Network
import Metal
import SwiftUI

struct Configuration: CompositorLayerConfiguration {
    func makeConfiguration(capabilities: LayerRenderer.Capabilities, configuration: inout LayerRenderer.Configuration) {
        configuration.colorFormat = .bgra8Unorm_srgb
        configuration.depthFormat = .depth32Float
        configuration.isFoveationEnabled = false
        configuration.layout = capabilities.supportedLayouts(options: []).contains(.layered) ? .layered : .dedicated
    }
}

final class Pacing: @unchecked Sendable {
    var last = CFAbsoluteTimeGetCurrent()
    var frames = 0
    var worst = 0.0
    var tracked = 0
    var total = 0.0

    func tick() {
        let now = CFAbsoluteTimeGetCurrent()
        let dt = now - last
        last = now
        frames += 1
        total += dt
        worst = max(worst, dt)
        if frames % 240 == 0 {
            print(String(format: "frames %d: mean %.2f ms, worst %.2f ms, head tracked in %d of 240", frames, total / 240 * 1000, worst * 1000, tracked))
            tracked = 0
            total = 0
            worst = 0
        }
    }
}

/// The compositor's projection has reversed depth (near is 1); the renderer's is 0 near, 1 far: z' = w - z
func standardDepth(_ p: simd_float4x4) -> simd_float4x4 {
    var m = p
    for c in 0..<4 { m[c][2] = p[c][3] - p[c][2] }
    return m
}

func translation(_ v: SIMD3<Float>) -> simd_float4x4 {
    var m = matrix_identity_float4x4
    m.columns.3 = SIMD4(v, 1)
    return m
}

func render(_ layer: LayerRenderer, endpoint: NWEndpoint?) {
    let device = layer.device
    let queue = device.makeCommandQueue()!
    let pacing = Pacing()
    let srgb: UInt32 = layer.configuration.colorFormat == .bgra8Unorm_srgb ? 1 : 0
    let headset = cs_headset_create(srgb)
    // Head tracking: where the eyes are in the space
    var tracking = false
    if case .opaque(let opaque)? = endpoint {
        tracking = cs_tracking_start(Unmanaged.passUnretained(opaque as AnyObject).toOpaque()) != 0
    }
    print("tracking: \(tracking) (endpoint \(String(describing: endpoint)))")
    // The game's window floats 2.5 m in front of where the space starts, at eye height
    let window = SIMD3<Float>(0, 1.5, -2.5)
    layer.waitUntilRunning()
    print("running; layout \(layer.configuration.layout)")
    while true {
        switch layer.state {
        case .paused:
            layer.waitUntilRunning()
        case .running:
            guard let frame = layer.queryNextFrame() else { continue }
            frame.startUpdate()
            frame.endUpdate()
            guard let timing = frame.predictTiming() else { continue }
            LayerRenderer.Clock().wait(until: timing.optimalInputTime)
            frame.startSubmission()
            let drawables = frame.queryDrawables()
            guard !drawables.isEmpty, let commands = queue.makeCommandBuffer() else {
                frame.endSubmission()
                continue
            }
            for drawable in drawables {
                var head = [Float](repeating: 0, count: 16)
                let since = LayerRenderer.Clock.Instant.epoch.duration(to: drawable.frameTiming.presentationTime)
                let time = Double(since.components.seconds) + Double(since.components.attoseconds) * 1e-18
                let tracked = tracking && cs_tracking_head(time, &head) != 0
                if tracked { pacing.tracked += 1 }
                let origin = tracked ? head.withUnsafeBytes { $0.load(as: simd_float4x4.self) } : translation([0, 1.5, 0])
                var matrices: [simd_float4x4] = []
                for (index, view) in drawable.views.enumerated() {
                    let eye = origin * view.transform
                    matrices.append(standardDepth(drawable.computeProjection(viewIndex: index)) * eye.inverse * translation(window))
                }
                let texture = drawable.colorTextures[0]
                let ok = matrices.withUnsafeBytes { raw in
                    cs_headset_draw(headset, unsafeBitCast(device, to: UnsafeMutableRawPointer.self), unsafeBitCast(texture, to: UnsafeMutableRawPointer.self), UInt32(texture.width), UInt32(texture.height), UInt32(texture.arrayLength), texture.textureType == .type2DArray ? 1 : 0, raw.bindMemory(to: Float.self).baseAddress)
                }
                if ok == 0 { print("draw failed") }
                drawable.encodePresent(commandBuffer: commands)
            }
            commands.commit()
            frame.endSubmission()
            pacing.tick()
        case .invalidated:
            print("invalidated")
            cs_headset_destroy(headset)
            return
        @unknown default:
            return
        }
    }
}

struct SpikeApp: App {
    var body: some Scene {
        WindowGroup {
            OpenButton()
        }
        RemoteImmersiveSpace(id: "spike") {
            CompositorLayer(configuration: Configuration()) { layer, endpoint in
                Thread.detachNewThread { render(layer, endpoint: endpoint) }
            }
        }
    }
}

struct OpenButton: View {
    @Environment(\.openImmersiveSpace) private var open
    var body: some View {
        Button("Open the headset space") {
            Task { print("open:", await open(id: "spike")) }
        }
        .padding()
        .task { print("open:", await open(id: "spike")) }
    }
}

setvbuf(stdout, nil, _IOLBF, 0)
SpikeApp.main()
