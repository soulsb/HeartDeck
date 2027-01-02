import SwiftUI

@main
struct HeartDeckApp: App {
    @State private var model = Model()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup { MainView(model: model) }
            .onChange(of: phase) { if phase == .active { model.opened() } }
    }
}
