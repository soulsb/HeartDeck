import SwiftUI

/// The colors of ui/main.css and the font of HeartDeck.
extension Color {
    static let brand = Color(red: 0xB6 / 255, green: 1, blue: 0x2E / 255)
    static let onBrand = Color(red: 0x11 / 255, green: 0x12 / 255, blue: 0x16 / 255)
}

extension Font {
    static func deck(_ size: CGFloat, _ weight: Font.Weight = .medium, relativeTo style: TextStyle = .body) -> Font {
        .custom("Exo 2", size: size, relativeTo: style).weight(weight)
    }
}

/// The logo: a heart with the buttons of a gamepad.
struct HeartShape: Shape {
    func path(in rect: CGRect) -> Path {
        let scale = min(rect.width / 400, rect.height / 362)
        let move = CGAffineTransform(translationX: rect.midX, y: rect.midY)
            .scaledBy(x: scale, y: scale)
            .translatedBy(x: -256, y: -269)
        var path = Path()
        path.addLines([
            (256, 152), (320, 88), (398, 88), (456, 146), (456, 250), (256, 450), (56, 250), (56, 146), (114, 88), (192, 88),
        ].map { CGPoint(x: $0.0, y: $0.1) })
        path.closeSubpath()
        return path.applying(move)
    }
}

struct ButtonsShape: Shape {
    func path(in rect: CGRect) -> Path {
        let scale = min(rect.width / 400, rect.height / 362)
        let move = CGAffineTransform(translationX: rect.midX, y: rect.midY)
            .scaledBy(x: scale, y: scale)
            .translatedBy(x: -256, y: -269)
        var path = Path()
        path.addRect(CGRect(x: 152, y: 150, width: 48, height: 128))
        path.addRect(CGRect(x: 112, y: 190, width: 128, height: 48))
        for (x, y) in [(340, 176), (340, 252), (302, 214), (378, 214)] {
            path.addLines([(x, y - 31), (x + 31, y), (x, y + 31), (x - 31, y)].map { CGPoint(x: $0.0, y: $0.1) })
            path.closeSubpath()
        }
        return path.applying(move)
    }
}

struct Logo: View {
    var heart = Color.brand
    var buttons = Color.onBrand

    var body: some View {
        ZStack {
            HeartShape().fill(heart)
            ButtonsShape().fill(buttons)
        }
        .accessibilityHidden(true)
    }
}
