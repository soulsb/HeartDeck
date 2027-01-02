import SwiftUI

@main
struct HeartDeckApp: App {
    @State private var model = Model()

    var body: some Scene {
        WindowGroup { MainView(model: model) }
    }
}
