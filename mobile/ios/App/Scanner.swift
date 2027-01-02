import AVFoundation
import SwiftUI

/// The camera that looks for a QR code.
struct Camera: UIViewRepresentable {
    let onCode: (String) -> Void

    func makeCoordinator() -> Reader { Reader(onCode: onCode) }

    func makeUIView(context: Context) -> Preview {
        let view = Preview()
        view.layer.session = context.coordinator.session
        view.layer.videoGravity = .resizeAspectFill
        context.coordinator.start()
        return view
    }

    func updateUIView(_ view: Preview, context: Context) {}

    static func dismantleUIView(_ view: Preview, coordinator: Reader) { coordinator.stop() }

    final class Preview: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        override var layer: AVCaptureVideoPreviewLayer { super.layer as! AVCaptureVideoPreviewLayer }

        override func layoutSubviews() {
            super.layoutSubviews()
            let angle: CGFloat = switch window?.windowScene?.interfaceOrientation {
            case .landscapeLeft: 180
            case .landscapeRight: 0
            case .portraitUpsideDown: 270
            default: 90
            }
            if let picture = layer.connection, picture.isVideoRotationAngleSupported(angle) { picture.videoRotationAngle = angle }
        }
    }

    final class Reader: NSObject, AVCaptureMetadataOutputObjectsDelegate {
        let session = AVCaptureSession()
        private let onCode: (String) -> Void
        private let queue = DispatchQueue(label: "camera")

        init(onCode: @escaping (String) -> Void) { self.onCode = onCode }

        func start() {
            queue.async { [self] in
                guard let camera = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: camera),
                    session.canAddInput(input)
                else { return }
                session.addInput(input)
                let codes = AVCaptureMetadataOutput()
                guard session.canAddOutput(codes) else { return }
                session.addOutput(codes)
                codes.setMetadataObjectsDelegate(self, queue: .main)
                codes.metadataObjectTypes = [.qr]
                session.startRunning()
            }
        }

        func stop() {
            queue.async { [session] in session.stopRunning() }
        }

        func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput found: [AVMetadataObject], from: AVCaptureConnection) {
            if let text = (found.first as? AVMetadataMachineReadableCodeObject)?.stringValue { onCode(text) }
        }
    }
}

struct ScannerView: View {
    let model: Model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var allowed: Bool?
    @State private var wrong = false

    var body: some View {
        NavigationStack {
            Group {
                switch allowed {
                case true: camera
                case false: refused
                default: Color.black
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
        }
        .task { allowed = await AVCaptureDevice.requestAccess(for: .video) }
    }

    private var camera: some View {
        ZStack {
            Camera { code in
                if model.pair(code) { dismiss() } else { wrong = true }
            }
            .ignoresSafeArea()
            RoundedRectangle(cornerRadius: 28).strokeBorder(Color.brand, lineWidth: 5).frame(width: 250, height: 250)
            VStack {
                Spacer()
                Text(wrong ? "This is not a code of HeartDeck. On the computer press “Find my sensor” and then “Through a phone or a watch”." : "Point the camera at the code in HeartDeck on the computer")
                    .font(.deck(17, .semibold))
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.white)
                    .padding(18)
                    .background(.black.opacity(0.7), in: .rect(cornerRadius: 18))
                    .padding(24)
            }
        }
    }

    private var refused: some View {
        VStack(spacing: 18) {
            Text("HeartDeck needs the camera to scan the code. Allow it in the settings.").multilineTextAlignment(.center)
            Button("Open Settings") { openURL(URL(string: UIApplication.openSettingsURLString)!) }.buttonStyle(MainButton())
        }
        .font(.deck(17))
        .padding(28)
    }
}
